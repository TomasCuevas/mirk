<script lang="ts">
  // The reader screen: it opens one document and hands it to the continuous page view.
  //
  // The division of labour is deliberate. `ReaderPages` owns the reading surface and never opens
  // anything; `../lib/reader-source` owns the bytes and never draws. This file is the small piece
  // between them: it holds the loading state, the failure state, and the way out.
  //
  // It takes the window, and it feeds the window's bar: the work's cover, title and author and the page
  // chip are drawn by `WindowBar`, which is the window's ONE strip. This screen PUBLISHES that bar state up
  // (through `onBar`) instead of owning a strip of its own, because the state behind it is the reader's:
  // the page typed in the field is clamped by this document, and the chip names the page the page view
  // reports. The view's own controls — the zoom and the way into concentration — are this screen's too: they
  // are drawn in the WINDOW's bar in the two wide modes and in the footer below them (S17), and in both
  // places they are the same markup, the same state and the same handlers.
  //
  // The chrome is the board's (`design/pdf-reader-responsive/01..04`): ONE bar carries the work and the
  // page chip, the footer carries the reading progress, and the vertical page gutter exists only at four per
  // row and in full screen. Concentration puts all of it away.
  import { onMount, untrack } from "svelte";
  import ReaderPages from "./ReaderPages.svelte";
  import { openReaderDocument, type ReaderSource } from "../lib/reader-source";
  import { invoke, runningInTauri } from "../lib/tauri";
  import { createPageRecorder } from "../lib/reader-progress";
  import { createReadingSession } from "../lib/reader-session";
  import { loadWindowLayout } from "../lib/settings";
  import {
    DEFAULT_WINDOW_LAYOUT,
    encodeReaderZoom,
    parseReaderZoom,
    readerWideMode,
    readerZoom,
    setWindowFullscreen,
    type ReaderBar,
    type ReaderFit,
    type ReaderZoom,
    type WindowLayout,
  } from "../lib/window";
  import { readerFailureLine, type LibraryEntry } from "../lib/library";
  import type { ReaderOrigin } from "../lib/screens";
  import type { Translate } from "../lib/i18n";

  let {
    entry,
    t,
    origin,
    initialZoom = null,
    onClose,
    onFallback,
    onBar,
  }: {
    entry: LibraryEntry;
    /** The interface's word catalogue. */
    t: Translate;
    /**
     * The screen that requested this document, told by the shell (S17).
     *
     * The reader never works it out for itself: the shell is the component that knows which screen the card
     * was pressed on. It is carried here so the way out can name it, which is what Escape returns to.
     */
    origin: ReaderOrigin;
    /**
     * The zoom this work was given, or nothing when it has none (S17, S18).
     *
     * Read once, when the reader opens: a document's zoom is decided before the reading starts, and a value
     * arriving mid-book would be a re-fit nobody asked for. [`readerZoom`] answers with the default — pinned
     * at 100 % — when the work has none.
     */
    initialZoom?: ReaderZoom | null;
    /** Leaves the reader, back to the screen it was opened from. */
    onClose: (origin: ReaderOrigin) => void;
    /** Opens the document with the system's own application, when the reader cannot lay it out. */
    onFallback: () => void;
    /** Publishes what the window's bar draws while this document is open (S7–S9). */
    onBar?: (bar: ReaderBar) => void;
  } = $props();

  /** The loaded document, or `null` while it is still being opened. */
  let source = $state<ReaderSource | null>(null);
  /**
   * Why the document could not be opened at all, if it could not.
   *
   * It keeps the THROWN value, not its text: the cause is pdf.js's exception type, and the sentence is
   * looked up from it by code (S2 of `odd/tasks/error-phrases.md`). The raw message never reaches the
   * screen (S1); it goes to the log where the open failed.
   */
  let failure = $state<unknown | null>(null);
  /** The page the store remembers for this document, zero-based; `null` when it has never heard of one. */
  let position = $state<number | null>(null);

  /** The first page on screen, zero-based, bound from the page view. The gutter's number is this plus one. */
  let currentPage = $state(0);
  /** The document's own cover, as a URL the webview can load, or `null` while it is unknown. */
  let cover = $state<string | null>(null);
  /** The page the reader asked to jump to, zero-based; the page view scrolls to it and it is cleared. */
  let jumpToPage = $state<number | null>(null);
  /**
   * The window's layout, as the store has it: two, three or four per row, or full screen.
   *
   * It decides two things in this screen — whether the vertical gutter is drawn, and what `auto` resolves
   * to — and neither can be measured from the viewport: the reader chose a mode, not a breakpoint. It is
   * read from the store rather than passed down because the layout is the desktop process's fact, and a
   * failed read keeps the default rather than refusing to open a book.
   */
  let windowLayout = $state<WindowLayout>(DEFAULT_WINDOW_LAYOUT);
  /**
   * The zoom the reader opens with: the work's, or 100 % pinned (S17).
   *
   * Read once, through `untrack`: this is the value the book opens at, not a subscription to a prop that
   * another document's zoom could change under an open page. A supplied value wins. When the shell supplied
   * none, the work's remembered zoom is read alongside the document: if it arrives first the page view
   * mounts at it, and if it arrives later it is applied through the view's handle (S18).
   */
  const suppliedZoom = untrack(() => readerZoom(initialZoom));
  /** Whether the shell supplied no zoom, so the work's own has to be read from the store (S18). */
  const storedZoomPending = untrack(() => initialZoom === null || initialZoom === undefined);
  /** The fit rule in force, and the percentage when the reader named one instead. */
  let fitMode = $state<ReaderFit>(suppliedZoom.kind === "fit" ? suppliedZoom.rule : "auto");
  let pinned = $state<number | null>(suppliedZoom.kind === "percent" ? suppliedZoom.value : null);
  /** The scale the page view starts at: a pinned percentage, or 1 for a rule to fit from. */
  let initialScale = $state(
    suppliedZoom.kind === "percent" ? suppliedZoom.value / 100 : 1,
  );
  /**
   * The rule the page view starts under, or `null` when a percentage pins the zoom.
   *
   * A percentage is an instruction, so the view is told not to fit itself: a rule would replace the reader's
   * own choice with whatever the area implies, the moment the pages were measured.
   */
  let initialFit = $state<ReaderFit | null>(
    suppliedZoom.kind === "fit" ? suppliedZoom.rule : null,
  );
  /**
   * Whether the work's stored zoom has answered — with a value, a fallback or a failure (S18).
   *
   * The bar publishes no zoom control until this is true: a control that names 100 % while the store is
   * still being read would name a zoom the reader never chose, and then switch under the pointer.
   */
  let zoomReady = $state(!storedZoomPending);
  /**
   * Whether the reader actually chose a zoom with the control (S18).
   *
   * Only a choice is written. Opening a work and closing it at an untouched zoom — including a zoom the
   * store could not read — leaves the stored value alone, so the close consults this flag instead of
   * treating "the zoom in force" as something the reader chose.
   */
  let zoomChosen = $state(false);

  /** Adopts one zoom value for the page view; the two shapes are decided in this one place. */
  function adoptZoom(zoom: ReaderZoom): void {
    const chosen = readerZoom(zoom);
    fitMode = chosen.kind === "fit" ? chosen.rule : "auto";
    pinned = chosen.kind === "percent" ? chosen.value : null;
    initialScale = chosen.kind === "percent" ? chosen.value / 100 : 1;
    initialFit = chosen.kind === "fit" ? chosen.rule : null;
    // The store can answer after the page view exists, because its read no longer gates the document's
    // open. The adopted zoom then goes through the same handle the control uses, so it is not merely
    // waiting for a mount that already happened.
    if (pages !== null) {
      if (chosen.kind === "fit") pages.fitTo(chosen.rule);
      else pages.setScale(chosen.value / 100);
    }
  }

  /** The zoom in force, in the shape this work remembers it by (S18). */
  function currentZoom(): ReaderZoom {
    return pinned !== null
      ? { kind: "percent", value: pinned }
      : { kind: "fit", rule: fitMode };
  }

  /**
   * Writes a zoom the reader chose for this work (S18).
   *
   * Called when the zoom changes and when the reader closes — the two moments a choice can be written —
   * and never on a page turn, which does not change the zoom at all. An untouched zoom is not a choice,
   * so it writes nothing: a failed read must leave the stored value for the next open. A failed write is
   * swallowed: a reader closing a book must not be interrupted by a preference, and the next change
   * tries again.
   */
  function rememberZoom(): void {
    if (!zoomChosen) return;
    void invoke("reader_remember_zoom", {
      id: entry.id,
      page: currentPage,
      zoom: encodeReaderZoom(currentZoom()),
    }).catch(() => {});
  }
  /** Whether the zoom menu is open. It is the menu's own presentation, not the reader's state. */
  let zooming = $state(false);
  /** The three fit rules the menu offers, in the order the reader meets them. */
  const fits: readonly ReaderFit[] = ["page", "width", "auto"];
  /** The ladder the menu offers, the same one the design has. */
  const ladder = [50, 70, 85, 100, 125, 150, 175, 200, 300, 400];
  /** What the button says: the rule in force, or the percentage the reader chose. */
  const zoomLabel = $derived(
    pinned !== null ? `${pinned} %` : t(`reader.fit.${fitMode}`),
  );
  /** Whether this page is inside the desktop shell, which is what full screen needs. */
  const inTauri = runningInTauri();

  /**
   * S10: the vertical gutter is the board's at four per row and full screen, and nowhere else.
   *
   * At two and three per row the reading area is the whole width and the paper centres with equal margins:
   * a rail beside it would take a column from the sheet it is meant to measure.
   */
  const showGutter = $derived(readerWideMode(windowLayout));

  /**
   * S17: the view's controls go where the boards draw them, and that is the same line as the gutter's.
   *
   * Boards 03 and 04 put the zoom and the way into concentration in the window's bar, right after the page
   * chip; 01 and 02 put them in the footer, beside the progress. The MODE decides rather than a breakpoint,
   * because the mode is what sized the window.
   */
  const viewToolsInBar = $derived(readerWideMode(windowLayout));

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

  /** The page view's imperative handle, for the view controls this screen draws. */
  let pages = $state<{
    zoomBy: (direction: "in" | "out") => void;
    setScale: (value: number) => void;
    fitTo: (mode: ReaderFit) => void;
  } | null>(null);

  /** Applies a fit rule. The menu that named it closes itself; this is the rule, not the menu. */
  function chooseFit(mode: ReaderFit): void {
    zoomChosen = true;
    fitMode = mode;
    pinned = null;
    initialScale = 1;
    initialFit = mode;
    pages?.fitTo(mode);
    rememberZoom();
  }

  /** Applies a named percentage; a percentage is an instruction, not a hint. */
  function choosePercent(value: number): void {
    zoomChosen = true;
    pinned = value;
    initialScale = value / 100;
    initialFit = null;
    pages?.setScale(value / 100);
    rememberZoom();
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

  // S10: the window's bar is drawn by `WindowBar`, and what it draws is reported up from here. The effect
  // reads only state that belongs to this screen, so a repaint of the shell cannot feed back into it — the
  // bar is a projection of the reader, never a second copy. The call itself is untracked: the shell stores
  // what it is handed and will re-render, and subscribing to its callback would turn that re-render into
  // another publish, and that publish into another render.
  $effect(() => {
    const bar: ReaderBar = {
      // The bar's way out is the reader's, told which screen the book was opened from: the shell is what
      // returns there, and the way out cannot know it for itself.
      onBack: () => onClose(origin),
      cover,
      title: entry.title,
      byline: entry.authors.join(", "),
      page: currentPage + 1,
      total,
      onJump: jump,
      layout: windowLayout,
      concentrating,
      // S17: the controls themselves, or nothing when they are the footer's. The bar renders what it is
      // given and holds none of the state behind it. S18: while the work's stored zoom is still being
      // read, it publishes none — the bar must not name the default and then switch to the stored value.
      viewControls: viewToolsInBar && zoomReady ? viewControls : null,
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
    // control, so the way out cannot depend on what has focus. S17: the FIRST Escape only leaves
    // concentration, and the next one leaves the reader for the screen that opened it — the owner's own rule.
    const onKeydown = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") return;
      if (concentrating) {
        concentrating = false;
        return;
      }
      onClose(origin);
    };
    // The way out is revealed by movement, which is the one gesture that says "I am still here".
    const onPointerMove = (): void => {
      revealPill();
    };

    /**
     * Reads the window's stored layout, which decides the gutter and what `auto` resolves to.
     *
     * A failed read keeps the default: a book must open even when the preference cannot be read, and the
     * default is the layout the desktop process itself falls back to.
     */
    function readLayout(): void {
      void loadWindowLayout(invoke)
        .then((stored) => {
          if (live && stored !== null) windowLayout = stored;
        })
        .catch((error: unknown) => {
          console.error("the window layout could not be read", error);
        });
    }

    /**
     * Re-reads the layout after the window has resized.
     *
     * Changing the layout is always a resize — Ajustes sizes the window, and the bar's maximise control
     * goes through the same command — so the layout the reader was told at mount can be one the window has
     * already left. Debounced because a drag reports a resize per pixel, and the store is not a question to
     * ask a hundred times a second.
     */
    let layoutTimer: ReturnType<typeof setTimeout> | null = null;
    const onResize = (): void => {
      if (layoutTimer !== null) clearTimeout(layoutTimer);
      layoutTimer = setTimeout(() => {
        layoutTimer = null;
        readLayout();
      }, 150);
    };

    document.addEventListener("visibilitychange", syncActivity);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", syncActivity);
    window.addEventListener("wheel", onInteraction, { passive: true });
    window.addEventListener("keydown", onInteraction);
    window.addEventListener("keydown", onKeydown);
    window.addEventListener("pointerdown", onInteraction);
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("resize", onResize);

    readLayout();

    // The page and the document are asked for at the same time: the reader must not open at page one and
    // then jump, and the store's answer is needed before the page view exists.
    const remembered = invoke<number | null>("reader_position", { id: entry.id }).catch(() => null);
    // S18: the work's own zoom, asked for as soon as the reader opens. A supplied value wins, so the
    // store is consulted only when the shell did not supply one. The answer deliberately does NOT gate
    // the document's open: a slow store must not keep the book closed, and a reader who chooses a zoom
    // while the answer is in flight keeps that choice. The bar draws no zoom control until this settles,
    // and a failed read only lifts that hold — it never writes the default back.
    if (storedZoomPending) {
      void invoke<string | null>("reader_zoom", { id: entry.id })
        .then((stored) => {
          if (!live) return;
          // A late answer loses to a choice the reader already made: it is neither adopted nor written.
          if (!zoomChosen) {
            const zoom = parseReaderZoom(stored);
            if (zoom !== null) adoptZoom(zoom);
          }
          zoomReady = true;
        })
        .catch(() => {
          // A zoom that could not be recalled is the default, silently: the stored value survives for the
          // next open because no close write follows an untouched zoom.
          if (live) zoomReady = true;
        });
    }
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
        if (!live) return;
        // The cause is logged where it happens: the screen shows the catalogue's sentence for the
        // code, and S1 leaves the raw text to stderr/console.
        console.error("the document could not be opened", error);
        failure = error;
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
      window.removeEventListener("resize", onResize);
      if (layoutTimer !== null) {
        clearTimeout(layoutTimer);
        layoutTimer = null;
      }
      if (pillTimer !== null) {
        clearTimeout(pillTimer);
        pillTimer = null;
      }
      // S18: a zoom the reader chose is written on the way out, so the next open mounts at it. The flag
      // is what makes "chosen" different from "in force": an untouched work writes nothing, so a read
      // that failed cannot replace its stored zoom with the default.
      if (source !== null) rememberZoom();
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

<!--
  S17: the view's controls, as ONE piece of markup with one set of handlers.

  The mode decides where it is drawn, not the markup: in the bar at four per row and in full screen (where
  the reader publishes it and `WindowBar` lends it the strip, right after the page chip) and in the footer at
  two and three. That is why it is a snippet rather than two copies — the zoom menu's open state, the rule in
  force and the fullscreen call belong to this screen, and a second copy would be a second reader.

  It is declared here, before the screen, because the bar state published from the script carries it: a
  snippet declared after markup is emitted after the code that uses it, and the reader would publish a value
  that does not exist yet.
-->
{#snippet viewControls()}
  <div class="view-tools" class:in-bar={viewToolsInBar}>
    <div class="zoom">
      <button
        type="button"
        class="zoom-button"
        aria-haspopup="listbox"
        aria-expanded={zooming}
        aria-label={`${t("reader.zoom")}: ${zoomLabel}`}
        title={`${t("reader.zoom")}: ${zoomLabel}`}
        onclick={() => (zooming = !zooming)}
      >
        <span class="zoom-label">{zoomLabel}</span>
        <span class="caret" aria-hidden="true">▾</span>
      </button>
      {#if zooming}
        <div class="zoom-menu" role="listbox" aria-label={t("reader.zoom")}>
          {#each fits as fit (fit)}
            <button
              type="button"
              class="opt"
              role="option"
              aria-selected={pinned === null && fitMode === fit}
              onclick={() => {
                zooming = false;
                chooseFit(fit);
              }}
            >
              <span>{t(`reader.fit.${fit}`)}</span><span class="dot"></span>
            </button>
          {/each}
          <div class="sep" role="presentation"></div>
          {#each ladder as value (value)}
            <button
              type="button"
              class="opt"
              role="option"
              aria-selected={pinned === value}
              onclick={() => {
                zooming = false;
                choosePercent(value);
              }}
            >
              <span>{value} %</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    <!-- S8: the way into concentration. Four corners opening: the screen losing its frame. -->
    <button
      type="button"
      class="concentrate"
      aria-label={t("reader.concentrate")}
      title={t("reader.concentrate")}
      disabled={!inTauri}
      onclick={concentrate}
    >
      <svg
        viewBox="0 0 24 24"
        width="16"
        height="16"
        fill="none"
        stroke="currentColor"
        stroke-width="1.6"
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
{/snippet}

<section class="screen" class:concentrating aria-label={entry.title}>
  <!-- S10: there is no header of its own. The work — back, cover, title, author and the page chip — lives
       in the WINDOW's bar (`WindowBar`), published from here; the view's controls are this screen's own
       snippet, drawn in that same bar in the two wide modes and here in the footer below it (S17). -->

  {#if failure !== null}
    <div class="state">
      <p>{readerFailureLine(failure, t)}</p>
      <button type="button" onclick={onFallback}>{t("reader.fallback")}</button>
    </div>
  {:else if source === null}
    <p class="state">{t("reader.opening")}</p>
  {:else}
    <div class="body">
      <div class="frame" class:railed={!concentrating && showGutter} class:wide={windowLayout === "auto"}>
        <!-- S10: the gutter exists at four per row and full screen, and concentration has none either. It
             does the bookkeeping — where you are, the rail, and how long the book is — and it is
             decoration for a sighted reader: `ReaderPages` keeps the live region that announces the same
             page to assistive technology, so it is hidden from the accessibility tree on purpose. -->
        {#if !concentrating && showGutter}
          <aside class="gutter" aria-hidden="true">
            <span class="page">{currentPage + 1}</span>
            <span class="rail"><i style:height={`${percent ?? 0}%`}></i></span>
            <span class="total">{total ?? "—"}{#if total !== null}<em>Páginas</em>{/if}</span>
          </aside>
        {/if}
        <div class="stage">
          <ReaderPages
            document={source.document}
            initialPage={position ?? 0}
            {initialScale}
            {initialFit}
            {windowLayout}
            bind:this={pages}
            bind:currentPage
            {jumpToPage}
            onPageChange={(page) => {
              recorder?.observe(page);
              session?.page(page);
              session?.interact();
            }}
          />
        </div>
      </div>
    </div>

    <!-- S10/S17: the footer carries the reading progress, and the view's controls — the zoom, which names
         the fit rule in force, and the way into full screen — only in the two narrow modes, where the boards
         draw them here. S8: concentration puts the footer away as well, so no chrome is left at all. -->
    {#if !concentrating}
      <footer class="foot" class:wide={windowLayout === "auto"}>
        {#if !viewToolsInBar}
          {@render viewControls()}
        {/if}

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
    /* S17: with no gutter there is no gutter track either, and the reading column takes the whole frame. */
    max-width: none;
  }

  /* `minmax(0, 1fr)` on BOTH axes is what makes the page view scrollable: with an `auto` row the stack
     grows to its full height, the scroller never overflows, and nothing on the screen can move — which
     looks exactly like a reader whose progress tracker is broken. */
  /* The READING AREA: the box between the bar and the footer, and the containing block of the stage. The
     stage is positioned against it, so the pages' scroll surface covers the whole area rather than the
     column inside it (S19). */
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    justify-content: center;
    min-width: 0;
    position: relative;
  }

  /* The margin and the paper are one row: the gutter takes its own fixed column, and the reading column
     takes the rest, so the sheet centres inside it with equal margins. At two and three per row the board
     draws no gutter at all, so the column is the whole width.

     The reading column is deliberately NOT sized by the paper: the `width` fit measures that column, and a
     column the fit itself resized would be a ruler that grows with the thing it measures — which is why a
     resize used to change nothing and "automático" looked broken. Since S19 the column itself is drawn by
     the page view, from the values this frame publishes; what the frame decides is where the pair sits.

     S14: the column's readable measure lives in `--measure`, because the frame's width is the measure PLUS
     the gutter wherever the board draws one (03 and 04 put the margin against the sheet and centre the
     pair). A frame capped at the measure alone left the gutter 36 px adrift from the paper at full screen,
     which is the one thing the board's own comment forbids: "el margen va pegado a la hoja". */
  /* S14/S17: ONE reading column, and the gutter's column added beside it only where the board draws the
     gutter.

     The track list is what places the gutter, and the emptied first track once put the reading column where
     the gutter's element was not — concentration, and also two and three per row — so a reader rendered
     nothing at all: the two tracks and the gutter's element are the same fact and are declared together.
     The stage no longer lives in this grid (S19: it takes the reading area's whole box), so the `1fr` track
     is the column's place in the pair and the pages' container is the stage. */
  .frame {
    --gutter: 0px;
    --measure: 1020px;
    /* S19: the reading area's margins, which the page view turns into the reading column it centres the
       sheet in. Beside the gutter the sheet's leading margin IS the gutter's column — the board glues the
       margin to the paper (`padding: 16px 20px 16px 0` in `03` and `04`) — so it gives way to it. */
    --reading-pad-start: 20px;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    width: 100%;
    max-width: 1180px;
    min-height: 0;
    min-width: 0;
  }

  /* S10: the gutter's column exists only where the board draws the gutter. */
  .frame.railed {
    --gutter: 56px;
    --reading-pad-start: 0px;
    grid-template-columns: var(--gutter) minmax(0, 1fr);
    max-width: calc(var(--gutter) + var(--measure));
  }

  .frame.railed.wide {
    --gutter: 88px;
  }

  /* The gutter: page number, rail, total — read top to bottom, so the rail fills the way a book runs. */
  .gutter {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
  }

  .frame.wide .gutter {
    gap: 22px;
  }

  .page,
  .total {
    writing-mode: vertical-rl;
    font-variant-numeric: tabular-nums;
  }

  .page {
    color: var(--fg);
    font-family: var(--font-display, Georgia, serif);
    font-size: 15px;
    letter-spacing: 0.16em;
  }

  .frame.wide .page {
    font-size: 18px;
  }

  .total {
    font-size: 12px;
    letter-spacing: 0.14em;
    color: var(--fg-muted);
  }

  /* The owner's ruling on the board: the number and the word read at different tones, and the word appears
     only where there is room for it — full screen. */
  .frame.wide .total {
    font-size: 13px;
    color: var(--fg);
  }

  /* The word travels with the number and gives way first: below full width the margin has no room for it. */
  .total em {
    display: none;
    font-style: normal;
    font-size: 8px;
    letter-spacing: 0.16em;
    text-transform: uppercase;
    /* S14: the board names `--fg-muted` for it — seven to one over the field — and keeps `--fg-subtle`, four
       to one, for marks nobody has to read. */
    color: var(--fg-muted);
    /* In vertical writing the inline axis runs down the page, so this is the gap between the number and
       the word rather than a side margin. */
    margin-inline-start: 0.5em;
  }

  .frame.wide .total em {
    display: inline;
  }

  /* The only saturated thing on the screen, because progress is the one fact the reader is here for. The
     board draws the track and the fill and nothing else: two pixels of corner, no ring around the track and
     no bright edge on the fill, so the fill's own extent is what says where the reader is. */
  .rail {
    position: relative;
    flex: none;
    width: 4px;
    height: 180px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.09);
    overflow: hidden;
  }

  .rail i {
    position: absolute;
    inset: 0 0 auto 0;
    background: linear-gradient(to bottom, var(--brand), var(--brand-mid));
  }

  /* THE STAGE IS THE READING AREA. It takes the body's whole box — the margins around the sheet included —
     because the pages' scroll surface fills it: a wheel over a margin has to land on the surface, and the
     stage was the element it landed on, listening for nothing (S19).

     The reading COLUMN is drawn inside the page view now (`ReaderPages`' column), which is what the fit
     rules measure: the screen publishes the measure, the gutter's column and the leading margin, and the
     page view turns them into the surface's padding and the column the sheet centres in. The `1fr` track
     the stage was grid-placed into stays in the frame, because it is the reading column's place in the
     board's two-column composition and the gutter is glued to it. */
  .stage {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    left: 0;
  }

  /* S10: the footer carries the view's controls and the reading progress. The board's 38 px, because this
     is the footer that has tools in it. */
  .foot {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    height: 38px;
    padding: 0 14px;
    border-top: 1px solid var(--line);
    color: var(--fg-muted);
    font-size: 11px;
  }

  /* The view's controls: the zoom and the way into concentration, in the footer at two and three per row
     and in the window's bar at four per row and in full screen (S17). One box, two places. */
  .view-tools {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  /* The zoom: the rule in force (or the percentage the reader named), with the rules and the ladder under
     it. The same piece as the bar's page chip — 12 px, 26 px tall, the same side padding. */
  .zoom {
    position: relative;
    flex: none;
  }

  .zoom-button {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    background: var(--surface-1);
    color: var(--fg);
    font: inherit;
    font-size: 12px;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
    transition: background var(--fast) var(--ease);
  }

  .zoom-button:hover:not(:disabled) {
    background: var(--surface-2);
  }

  .zoom-button .caret {
    font-size: 8px;
    line-height: 1;
    color: var(--fg-muted);
  }

  /* The menu opens UPWARDS: the footer is the bottom of the window, and a menu under it would leave the
     window. */
  .zoom-menu {
    position: absolute;
    bottom: 32px;
    left: 0;
    z-index: 5;
    min-width: 11rem;
    padding: 6px;
    background: #14101d;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    box-shadow: var(--shadow-modal);
  }

  /* S17: in the bar it opens DOWNWARDS — the bar is the top of the window — and it hangs from the control's
     right edge, because the controls sit beside the window's own and a menu growing to the right would leave
     the window. */
  .view-tools.in-bar .zoom-menu {
    top: 32px;
    bottom: auto;
    left: auto;
    right: 0;
  }

  .opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    width: 100%;
    height: 26px;
    padding: 0 8px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--fg-muted);
    font: inherit;
    font-size: 11px;
    text-align: left;
    cursor: pointer;
  }

  .opt:hover {
    background: var(--surface-2);
    color: var(--fg);
  }

  .opt[aria-selected="true"] {
    color: var(--fg);
  }

  .opt .dot {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.16);
  }

  .opt[aria-selected="true"] .dot {
    background: var(--success);
    box-shadow: 0 0 0 2px rgba(143, 214, 180, 0.22);
  }

  .sep {
    height: 1px;
    margin: 6px 8px;
    background: var(--line);
  }

  .concentrate {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-muted);
    cursor: pointer;
    transition: background var(--fast) var(--ease), color var(--fast) var(--ease);
  }

  .concentrate:hover:not(:disabled) {
    background: var(--surface-2);
    color: var(--fg);
  }

  .concentrate:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .concentrate svg {
    width: 16px;
    height: 16px;
  }

  .progress {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .meter {
    display: block;
    width: 100px;
    height: 3px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.09);
    overflow: hidden;
  }

  .meter i {
    display: block;
    height: 100%;
    background: linear-gradient(to right, var(--brand), var(--brand-mid));
  }

  .percent {
    /* The board's footer is an 11 px strip at every width and its figures are the strip's own size. The token
       layer's `--text-xs` is the rem the whole interface grows by at full screen (L15), which took the
       percentage with it: a 38 px strip whose own text disagreed with its own label. */
    font-size: 11px;
    color: var(--fg);
    font-variant-numeric: tabular-nums;
  }

  /* Full screen is the one mode read from farther away, so its gutter, rail and meter grow with it
     (board `04-fullscreen.html`). The three windowed layouts keep the same measurements the boards give
     them at every width — the mode decides, not a breakpoint, because the reader chose a mode. */
  .frame.wide .rail {
    height: 300px;
    width: 5px;
  }

  .foot.wide .meter {
    width: 120px;
    height: 4px;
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
