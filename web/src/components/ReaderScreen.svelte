<script lang="ts">
  // The reader screen: it opens one document and hands it to the continuous page view.
  //
  // The division of labour is deliberate. `ReaderPages` owns the reading surface and never opens
  // anything; `../lib/reader-source` owns the bytes and never draws. This file is the small piece
  // between them: it holds the loading state, the failure state, and the way out.
  //
  // It takes the window (S3), and it also takes the window's bar (S7–S9): the work's cover, title and
  // author, the page field, the zoom and the way into concentration are drawn by `WindowBar`, which is
  // the window's ONE strip. This screen PUBLISHES that bar state up (through `onBar`) instead of owning
  // a strip of its own, because the state behind every control on it is the reader's: the zoom belongs to
  // the page view, the page typed in the field is clamped by this document, and concentration changes what
  // this screen draws. The bar draws it; nothing about it is duplicated here.
  //
  // The chrome is the margin (design/pdf-reader/03-margins.html): the page number and the progress rail
  // live in a gutter beside the paper, so nothing ever covers the document — the one thing a reader is
  // looking at. The percentage stays in the bottom strip, outside the page's own width, and concentration
  // puts even that away.
  import { onMount, untrack } from "svelte";
  import ReaderPages from "./ReaderPages.svelte";
  import { openReaderDocument, type ReaderSource } from "../lib/reader-source";
  import { invoke } from "../lib/tauri";
  import { createPageRecorder } from "../lib/reader-progress";
  import { createReadingSession } from "../lib/reader-session";
  import { setWindowFullscreen, type ReaderBar, type ReaderFit } from "../lib/window";
  import type { LibraryEntry } from "../lib/library";
  import type { Translate } from "../lib/i18n";

  let {
    entry,
    t,
    onClose,
    onFallback,
    onBar,
  }: {
    entry: LibraryEntry;
    /** The interface's word catalogue. */
    t: Translate;
    /** Leaves the reader, back to the screen it was opened from. */
    onClose: () => void;
    /** Opens the document with the system's own application, when the reader cannot lay it out. */
    onFallback: () => void;
    /** Publishes what the window's bar draws while this document is open (S7–S9). */
    onBar?: (bar: ReaderBar) => void;
  } = $props();

  /** The loaded document, or `null` while it is still being opened. */
  let source = $state<ReaderSource | null>(null);
  /** Why the document could not be opened at all, if it could not. */
  let failure = $state<string | null>(null);
  /** The page the store remembers for this document, zero-based; `null` when it has never heard of one. */
  let position = $state<number | null>(null);

  /** The first page on screen, zero-based, bound from the page view. The gutter's number is this plus one. */
  let currentPage = $state(0);
  /** The document's own cover, as a URL the webview can load, or `null` while it is unknown. */
  let cover = $state<string | null>(null);
  /** The page the reader asked to jump to, zero-based; the page view scrolls to it and it is cleared. */
  let jumpToPage = $state<number | null>(null);
  /** The fit rule in force, and the percentage when the reader named one instead. */
  let fitMode = $state<ReaderFit>("auto");
  let pinned = $state<number | null>(null);
  /** The ladder the menu offers, the same one the design has. */
  const ladder = [50, 70, 85, 100, 125, 150, 175, 200, 300, 400];
  /** What the button says: the rule in force, or the percentage the reader chose. */
  const zoomLabel = $derived(
    pinned !== null ? `${pinned}%` : t(`reader.fit.${fitMode}`),
  );

  /**
   * S8: concentration. No chrome at all — no bar, no footer, no gutter — and the window in real
   * fullscreen, which is a different state from the stored `auto` layout.
   */
  let concentrating = $state(false);
  /** Whether the way out is showing; it fades after two still seconds and comes back with the pointer. */
  let pillVisible = $state(true);
  let pillTimer: ReturnType<typeof setTimeout> | null = null;

  /** Shows the way out, and starts the stillness that hides it again. */
  function revealPill(): void {
    if (!concentrating) return;
    pillVisible = true;
    if (pillTimer !== null) clearTimeout(pillTimer);
    pillTimer = setTimeout(() => {
      pillTimer = null;
      pillVisible = false;
    }, 2000);
  }

  /** Enters concentration: the chrome leaves and the way out shows itself first. */
  function concentrate(): void {
    concentrating = true;
    pillVisible = true;
    revealPill();
  }

  /** How wide the paper is actually drawn, reported by the page view; `null` until it knows. */
  let pageWidth = $state<number | null>(null);

  /** The page view's imperative handle, for the controls that live in the window's bar. */
  let pages = $state<{
    zoomBy: (direction: "in" | "out") => void;
    setScale: (value: number) => void;
    fitTo: (mode: ReaderFit) => void;
  } | null>(null);

  /** Applies a fit rule. The menu that named it closes itself; this is the rule, not the menu. */
  function chooseFit(mode: ReaderFit): void {
    fitMode = mode;
    pinned = null;
    pages?.fitTo(mode);
  }

  /** Applies a named percentage; a percentage is an instruction, not a hint. */
  function choosePercent(value: number): void {
    pinned = value;
    pages?.setScale(value / 100);
  }
  /** The document's page count, when the library knows it. */
  const total = $derived(entry.pages ?? null);
  /**
   * How far through the document the reader is, as a whole number.
   *
   * `null` when the page count is unknown: a rail with no total would be a rail invented from nothing,
   * and a percentage nobody can compute is worse than no percentage.
   */
  const percent = $derived(
    total === null ? null : Math.min(100, Math.max(0, Math.round(((currentPage + 1) / total) * 100))),
  );

  /** Turns page turns into one stored fact, and holds the last one until the reader closes (S4). */
  let recorder: ReturnType<typeof createPageRecorder> | null = null;

  /**
   * The reading session: what the window says about being on screen, and what the reader does with it.
   *
   * It starts when the document actually opens — a document that failed to open is not reading time —
   * and its facts are written once, on the way out, because a page visit names the session it happened
   * in and the session therefore has to exist first (R3b).
   */
  let session: ReturnType<typeof createReadingSession> | null = null;

  /**
   * Sends the page the reader typed to the page view.
   *
   * The number the reader types is one-based, like every page number they see; the view speaks zero-based
   * offsets, so the conversion happens here and nowhere else — the bar that collects the number hands it
   * over untouched. A number outside the document is clamped to its own ends rather than refused: the
   * reader meant a page, and the nearest real one is the answer.
   */
  function jump(asked: string | number): void {
    // `bind:value` on a number input hands back a NUMBER, so the value is stringified before it is parsed:
    // calling `.trim()` on it threw inside the handler and the button did nothing at all.
    const value = Number.parseInt(String(asked).trim(), 10);
    if (!Number.isFinite(value)) return;
    const last = total === null ? value : total;
    const page = Math.min(Math.max(value, 1), Math.max(last, 1));
    jumpToPage = page - 1;
  }

  // S7–S9: the window's bar is drawn by `WindowBar`, and what it draws is reported up from here. The
  // effect reads only state that belongs to this screen, so a repaint of the shell cannot feed back into
  // it — the bar is a projection of the reader, never a second copy. The call itself is untracked: the
  // shell stores what it is handed and will re-render, and subscribing to its callback would turn that
  // re-render into another publish, and that publish into another render.
  $effect(() => {
    const bar: ReaderBar = {
      onBack: onClose,
      cover,
      title: entry.title,
      byline: entry.authors.join(", "),
      zoom: {
        label: zoomLabel,
        fit: fitMode,
        pinned,
        ladder,
        onFit: chooseFit,
        onPercent: choosePercent,
      },
      onJump: jump,
      concentrating,
      onConcentrate: concentrate,
    };
    untrack(() => onBar?.(bar));
  });

  // S8: concentration is REAL fullscreen, which is the window's own state and not the stored layout. The
  // effect's cleanup is what makes leaving unconditional: Esc, the pill's button, or the reader closing
  // all end with the same `setFullscreen(false)`, so no way out can leave the shell hidden behind a
  // fullscreen window.
  $effect(() => {
    if (!concentrating) return;
    void setWindowFullscreen(true).catch((error: unknown) => {
      console.error("the window could not be made fullscreen", error);
    });
    return () => {
      void setWindowFullscreen(false).catch((error: unknown) => {
        console.error("the window could not leave fullscreen", error);
      });
    };
  });

  onMount(() => {
    // A screen that is replaced before the document settles must not keep it: the loader owns a worker
    // and a transport, and neither has an owner left once this component is gone.
    let live = true;

    /**
     * Recomputes whether time should be counted at all.
     *
     * Both halves of L4's rule are read from the window itself rather than assumed: a hidden window is
     * not being read, and neither is an unfocused one, even while its pages are still on screen.
     */
    function syncActivity(): void {
      session?.setActive(
        document.visibilityState === "visible" && document.hasFocus(),
      );
    }

    // Any of these is the reader doing something, which is what lifts an idle pause.
    const onInteraction = (): void => {
      session?.interact();
    };
    const onFocus = (): void => {
      session?.interact();
      syncActivity();
    };
    // S8: Esc leaves concentration, wherever the focus is — the reader is looking at the page, not at a
    // control, so the way out cannot depend on what has focus.
    const onKeydown = (event: KeyboardEvent): void => {
      if (event.key === "Escape" && concentrating) {
        concentrating = false;
      }
    };
    // The way out is revealed by movement, which is the one gesture that says "I am still here".
    const onPointerMove = (): void => {
      revealPill();
    };

    document.addEventListener("visibilitychange", syncActivity);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", syncActivity);
    window.addEventListener("wheel", onInteraction, { passive: true });
    window.addEventListener("keydown", onInteraction);
    window.addEventListener("keydown", onKeydown);
    window.addEventListener("pointerdown", onInteraction);
    window.addEventListener("pointermove", onPointerMove);

    // The page and the document are asked for at the same time: the reader must not open at page one and
    // then jump, and the store's answer is needed before the page view exists.
    const remembered = invoke<number | null>("reader_position", { id: entry.id }).catch(() => null);
    // The cover names the book beside its title; without one the mark stands in, which is what a document
    // whose cover could not be rendered looks like everywhere else in the application.
    void invoke<string | null>("document_cover", { id: entry.id })
      .then((source) => {
        if (live) cover = source;
      })
      .catch(() => {});

    void Promise.all([openReaderDocument(entry.path), remembered]).then(
      ([opened, page]) => {
        if (!live) {
          opened.destroy();
          return;
        }
        position = page;
        currentPage = page ?? 0;
        recorder = createPageRecorder((changed) =>
          invoke("reader_remember_page", { id: entry.id, page: changed }).then(() => undefined),
        );
        session = createReadingSession({ now: () => Date.now() });
        // The page the reader opened at is on screen before any scroll can report it.
        session.page(position ?? 0);
        syncActivity();
        source = opened;
      },
      (error: unknown) => {
        if (live) failure = String(error);
      },
    );

    return () => {
      live = false;
      document.removeEventListener("visibilitychange", syncActivity);
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", syncActivity);
      window.removeEventListener("wheel", onInteraction);
      window.removeEventListener("keydown", onInteraction);
      window.removeEventListener("keydown", onKeydown);
      window.removeEventListener("pointerdown", onInteraction);
      window.removeEventListener("pointermove", onPointerMove);
      if (pillTimer !== null) {
        clearTimeout(pillTimer);
        pillTimer = null;
      }
      // The last page of a session is the one a resume needs, so it is written before the recorder goes
      // away rather than lost with the quiet period it was waiting out.
      void recorder?.flush();
      recorder?.stop();
      recorder = null;
      // The session is written once, at the end, because its visits name it. A write that fails is
      // swallowed for the same reason a page write is: a reader closing a book must not be interrupted
      // by bookkeeping, and there is no retry queue to feed.
      const facts = session?.finish();
      session = null;
      if (facts) {
        // Called exactly as `reader_remember_page` is: outside Tauri the call rejects and is swallowed,
        // which is the same stance as a page write that could not be stored.
        void invoke("reader_record_session", { id: entry.id, facts }).catch(() => {});
      }
      source?.destroy();
      source = null;
    };
  });
</script>

<section class="screen" class:concentrating aria-label={entry.title}>
  <!-- S7: there is no header of its own. The work's cover, title and author, the page field and the zoom
       live in the WINDOW's bar (`WindowBar`), published from here — one strip, so the paper gains the
       height the reader's second one used to take. -->

  {#if failure !== null}
    <div class="state">
      <p>{t("reader.failed", { message: failure })}</p>
      <button type="button" onclick={onFallback}>{t("reader.fallback")}</button>
    </div>
  {:else if source === null}
    <p class="state">{t("reader.opening")}</p>
  {:else}
    <div class="body">
      <div class="frame">
      <!-- S8: concentration has no gutter either. The paper is the whole screen. -->
      {#if !concentrating}
        <!-- The margin does the bookkeeping: where you are, the rail, and how long the book is. It is
             decoration for a sighted reader — `ReaderPages` keeps the live region that announces the same
             page to assistive technology — so it is hidden from the accessibility tree on purpose. -->
        <aside class="gutter" aria-hidden="true">
          <span class="page">{currentPage + 1}</span>
          <span class="rail"><i style:height={`${percent ?? 0}%`}></i></span>
          <span class="total">{total ?? "—"}{#if total !== null}<em>Páginas</em>{/if}</span>
        </aside>
      {/if}
      <div class="stage" style:--page-width={pageWidth === null ? null : `${pageWidth}px`}>
        <ReaderPages
          document={source.document}
          initialPage={position ?? 0}
          bind:this={pages}
          bind:currentPage
          {jumpToPage}
          onWidthChange={(width) => (pageWidth = width)}
          onPageChange={(page) => {
            recorder?.observe(page);
            session?.page(page);
            session?.interact();
          }}
        />
      </div>
      </div>
    </div>

    <!-- S9: the footer keeps the meter and the percentage. The page field moved into the window's bar,
         with the rest of the controls that act on the document; the footer is only the reading position
         now. S8: concentration puts the footer away as well — no chrome at all. -->
    {#if !concentrating}
      <footer class="foot">
        {#if percent !== null}
          <div class="progress" role="img" aria-label="{percent} % del libro leído">
            <span class="meter"><i style:width={`${percent}%`}></i></span>
            <span class="percent">{percent} %</span>
          </div>
        {/if}
      </footer>
    {/if}
  {/if}

  <!-- S8: the way out of concentration. Not a bar: a pill at the top centre that appears when the pointer
       moves and fades after two still seconds, so the paper is all that is left to look at. Esc is shown
       as the key it is; the button is the same way out for anyone who does not know the key. -->
  {#if concentrating}
    <div class="concentration" class:hidden={!pillVisible} role="status">
      <span>{t("reader.concentration")}</span>
      <kbd>Esc</kbd>
      <button
        type="button"
        aria-label={t("reader.exitConcentration")}
        title={t("reader.exitConcentration")}
        onclick={() => (concentrating = false)}
      >
        <svg
          viewBox="0 0 24 24"
          width="14"
          height="14"
          fill="none"
          stroke="currentColor"
          stroke-width="1.7"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
          focusable="false"
        >
          <path d="M9 4H4v5" />
          <path d="M15 4h5v5" />
          <path d="M15 20h5v-5" />
          <path d="M9 20H4v-5" />
        </svg>
      </button>
    </div>
  {/if}
</section>

<style>
  /* A column that fills whatever the shell gives it: the bars are fixed height, the pages take the rest.
     `min-height: 0` is what lets the pages shrink instead of pushing the bar out of the window. */
  /* Bar, pages and footer live inside ONE surface: the reader is a sheet of paper in a frame, not a panel
     inside another panel. */
  .screen {
    /* It FILLS the pane it is given. Without the growth it sized itself to its content, which in a wide
       window was a 430-pixel strip on the left and empty space everywhere else. */
    flex: 1 1 auto;
    width: 100%;
    min-width: 0;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    overflow: hidden;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    /* The way out of concentration floats over the paper, so this surface is its containing block. */
    position: relative;
  }

  /* S8: concentration is the paper and nothing else. The panel's own frame is chrome too — a border and a
     rounded corner around a fullscreen window read as a window inside the screen — so it goes with the
     bars, and the gutter's column with it. */
  .screen.concentrating {
    background: transparent;
    border-color: transparent;
    border-radius: 0;
  }

  .screen.concentrating .frame {
    --gutter: 0px;
    max-width: none;
  }

  /* `minmax(0, 1fr)` on BOTH axes is what makes the page view scrollable: with an `auto` row the stack
     grows to its full height, the scroller never overflows, and nothing on the screen can move — which
     looks exactly like a reader whose progress tracker is broken. */
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    justify-content: center;
    min-width: 0;
  }

  /* The margin and the paper are one column, centred in the window: at the window's edge the page number
     was as far from the page as the window was wide. */
  .frame {
    --gutter: 56px;
    display: grid;
    /* `max-content` on the paper column is what glues the margin to the sheet: the column takes the page's
       width instead of stretching to the window and leaving the number floating in the gap. */
    grid-template-columns: var(--gutter) max-content;
    justify-content: center;
    grid-template-rows: minmax(0, 1fr);
    width: 100%;
    max-width: 1180px;
    min-height: 0;
  }

  /* The gutter: page number, rail, total — read top to bottom, so the rail fills the way a book runs. */
  .gutter {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-4, 16px);
  }

  .page,
  .total {
    writing-mode: vertical-rl;
    color: var(--fg-subtle);
    font-variant-numeric: tabular-nums;
  }

  .page {
    color: var(--fg);
    font-family: var(--font-display, Georgia, serif);
    font-size: var(--text-base);
    letter-spacing: 0.16em;
  }

  .total {
    font-size: var(--text-xs);
    letter-spacing: var(--tracking-wide, 0.14em);
  }

  /* The word travels with the number and gives way first: below full width the margin has no room for it. */
  .total em {
    display: none;
    font-style: normal;
    font-size: 8px;
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--fg-subtle);
    /* In vertical writing the inline axis runs down the page, so this is the gap between the number and
       the word rather than a side margin. */
    margin-inline-start: 0.5em;
  }

  /* The only saturated thing on the screen, because progress is the one fact the reader is here for. */
  .rail {
    position: relative;
    flex: 0 0 180px;
    width: 4px;
    border-radius: var(--r-full, 999px);
    background: rgba(255, 255, 255, 0.09);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.05);
    overflow: hidden;
  }

  .rail i {
    position: absolute;
    inset: 0 0 auto 0;
    border-radius: var(--r-full, 999px);
    background: linear-gradient(to bottom, var(--brand), var(--brand-mid));
    /* The bright edge is where the reader is: the one mark that has to be findable at a glance. */
    box-shadow: inset 0 -2px 0 rgba(255, 255, 255, 0.92);
  }

  /* The page column is centred and never wider than a readable measure: in a wide window the extra width
     becomes margin around the paper instead of a page stretched to the glass. */
  /* The stage is as wide as the paper, so the margin sits against the sheet instead of at the window's
     edge. The width comes from the page view because the fit decides it; `100%` is the answer before the
     first layout exists. */
  .stage {
    display: flex;
    flex-direction: column;
    align-items: center;
    min-width: 0;
    min-height: 0;
    width: 100%;
    max-width: 1020px;
    padding: 6px 10px 6px 0;
  }

  .stage > :global(.reader) {
    width: var(--page-width, 100%);
    max-width: 1020px;
  }

  .foot {
    flex: none;
    display: flex;
    align-items: center;
    height: 32px;
    padding: 0 14px;
    border-top: 1px solid var(--line);
    font-size: var(--text-xs);
    color: var(--fg-subtle);
  }

  .progress {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .meter {
    display: block;
    width: 100px;
    height: 4px;
    border-radius: var(--r-full, 999px);
    background: rgba(255, 255, 255, 0.09);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.05);
    overflow: hidden;
  }

  .meter i {
    display: block;
    height: 100%;
    border-radius: var(--r-full, 999px);
    background: linear-gradient(to right, var(--brand), var(--brand-mid));
    box-shadow: inset -2px 0 0 rgba(255, 255, 255, 0.9);
  }

  .percent {
    font-size: var(--text-xs);
    color: var(--fg);
    font-variant-numeric: tabular-nums;
  }

  /* One rule per window mode, at the widths the window actually takes (430 / 634 / 838) plus full screen.
     The margin is the first thing to give way, and the zoom level the second. */
  @media (max-width: 520px) {
    .frame {
      --gutter: 30px;
    }

    .rail {
      flex-basis: 130px;
      width: 3px;
    }
  }

  @media (min-width: 521px) and (max-width: 700px) {
    .frame {
      --gutter: 48px;
    }
  }

  @media (min-width: 1200px) {
    .frame {
      --gutter: 88px;
    }

    .page {
      font-size: var(--text-xl);
    }

    .total {
      font-size: var(--text-sm);
    }

    .total em {
      display: inline;
    }

    .meter {
      width: 120px;
    }

    .rail {
      flex-basis: 300px;
      width: 5px;
    }
  }

  .state {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 24px;
    color: var(--fg-muted);
    font-size: var(--text-sm);
    text-align: center;
  }

  .state button {
    padding: 6px 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-sm, 8px);
    background: transparent;
    color: var(--fg);
    font: inherit;
    cursor: pointer;
  }

  /* S8: the way out of concentration, and the only thing drawn while it is in force
     (`design/pdf-reader-responsive/05-concentration.html`). It is not a bar: a pill at the top centre, revealed
     when the pointer moves and faded after two still seconds. */
  .concentration {
    position: absolute;
    top: 16px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 10;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 34px;
    padding: 0 6px 0 12px;
    border: 1px solid var(--glass-border);
    border-radius: var(--r-full, 999px);
    /* Solid, not glass: over the paper the translucent tint composites to ~#8c8b8f and its muted
       label reads at ~1.35:1. A solid canvas pill keeps the shape and passes AA. */
    background: var(--canvas);
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
    font-size: 12px;
    color: var(--fg-muted);
    transition: opacity 180ms var(--ease);
  }

  .concentration.hidden {
    opacity: 0;
    /* An invisible control that still takes the pointer would make the page impossible to click at the
       top of the screen. */
    pointer-events: none;
  }

  .concentration kbd {
    font: inherit;
    font-size: 10px;
    padding: 2px 6px;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    background: var(--surface-1);
    color: var(--fg);
  }

  .concentration button {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--fg-muted);
    cursor: pointer;
  }

  .concentration button:hover {
    background: var(--surface-2);
    color: var(--fg);
  }

  /* L4's rule for the interface, applied here: a fade is motion, and someone who asked for less motion
     gets the way out without one. The reveal still works — it simply appears and goes. */
  @media (prefers-reduced-motion: reduce) {
    .concentration {
      transition: none;
    }
  }
</style>
