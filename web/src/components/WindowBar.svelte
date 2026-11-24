<script lang="ts">
  import type { Translate } from "../lib/i18n";
  import { windowControls, type ReaderBar, type WindowControl } from "../lib/window";

  let {
    t,
    inTauri,
    maximized,
    reader = null,
    onAction,
    onDrag,
    onToggle,
  }: {
    t: Translate;
    inTauri: boolean;
    /**
     * Whether the window really is in the full-screen arrangement (S20 of `odd/tasks/ui-0.3.0.md`), which
     * flips the maximise control to restore. `null` is "not known yet" — the desktop process has not said
     * what the window is — and the control is then drawn neither pressed nor guessed.
     */
    maximized: boolean | null;
    /**
     * The work, when a reader has the window (S7–S9); `null` on every other screen, where the bar is
     * exactly what it always was.
     */
    reader?: ReaderBar | null;
    onAction: (control: WindowControl) => void;
    onDrag: () => void;
    /**
     * The double click on the bar. The parent decides what a toggle means — the stored layout, exactly
     * as the maximise control does — so the bar only reports the gesture.
     */
    onToggle?: () => void;
  } = $props();

  /** Whether the page field is open, and what the reader typed in it — one-based, as pages are counted. */
  let asking = $state(false);
  let typed = $state<string | number>("");

  /**
   * The chip's words: where the reader is, and how long the book is when that is known.
   *
   * It is the data rather than a sentence — `256 / 624` — because it is on screen on every page and the
   * word it used to carry cost the title the width it needs (S10). The accessible name still says what the
   * control does, with the numbers in it.
   */
  const chip = $derived({
    page: reader?.page ?? 1,
    total: reader?.total ?? null,
    label:
      reader === null
        ? ""
        : reader.total === null
          ? `${t("reader.jump")}: ${reader.page}`
          : `${t("reader.jump")}: ${reader.page} / ${reader.total}`,
  });

  /**
   * Hands the page to the reader and closes the field.
   *
   * The value is passed as it arrived, untouched: the conversion to a zero-based page and the clamp to
   * the document are the reader's, where they already live, and a second copy here would be a second
   * place a page number is interpreted.
   */
  function submitJump(): void {
    const asked = typed;
    asking = false;
    typed = "";
    reader?.onJump(asked);
  }

  // The bar is the window's drag handle: pressing it (but not one of its buttons) starts the move
  // gesture through an application command. The second press of a double click asks the parent to
  // toggle the window instead, and `detail` is what says so — the first press has already handed the
  // window to the compositor's drag loop, and that loop is what would eat a `dblclick`.
  function handleMouseDown(event: MouseEvent): void {
    if (!inTauri || event.button !== 0) {
      return;
    }
    // R5: `Element`, not `HTMLElement`. The target of a press on a control is usually the <svg> or a
    // <path> inside it, and asking an HTMLElement swallowed the press into `start_dragging` — the
    // gesture took the pointer, the click never completed, and the control only answered on the
    // presses that happened to land on its padding.
    //
    // `input` and `form` are here for the same reason as `button`: the page field is a real field, and
    // every press that is not on a control becomes a window drag. Every control this bar adds is a
    // `<button>` — a `<div role="button">` would be swallowed by exactly this line.
    if (event.target instanceof Element && event.target.closest("button, input, form") !== null) {
      return;
    }
    if (event.detail >= 2) {
      onToggle?.();
      return;
    }
    onDrag();
  }
</script>

<!--
  The custom top bar (A2). The application is undecorated on purpose, so this is the only title bar
  there is: pressing it moves the window, a double click toggles the two window states, and it draws
  exactly the four controls the user asked for — minimise, maximise/restore, hide and close (S4 of
  `odd/tasks/desktop-chrome.md`). Maximise is not a second size authority: it chooses the same stored
  layout Ajustes → Ventana does, which keeps the button, the double click and the selected option in
  agreement, and the bar stays visible in full screen so closing and hiding remain reachable there.
  S20 of `ui-0.3.0.md` adds which of its two drawings it shows: the WINDOW's state, as the shell measured
  it, and `null` — neither pressed nor guessed — while nobody has said what the window is.

  S10 of `odd/tasks/ui-0.3.0.md` makes it the reader's bar too: while a document is open, the work — the
  way back, its cover, its title and author, and the page chip — takes the wordmark's place, with the
  window's own controls after it. ONE strip. S17 adds the view's own controls, and it does so as a value the
  reader publishes: in the two wide modes — four per row and full screen — the boards draw the zoom and the
  way into concentration here, right after the page chip, and in the narrow ones they are the reader's
  footer. The bar therefore renders what it is handed and holds none of that state. The measurements are the
  boards' (`design/pdf-reader-responsive/01..04`): a 44 px strip, 28 px controls, a 26 px chip, a 24 × 30
  cover, a 30 px title/author block matching it, a 13 px title and an 11 px byline. Board 01 changes only
  the work's block — two per row drops the author and draws the title at 12 px over two lines — and it is
  the mode, not a breakpoint, that chooses it (S14).
-->
<!-- The bar is a drag handle, not a control; its own buttons carry the interactive semantics. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<header
  class:reading={reader !== null}
  class:compact={reader !== null && reader.layout === "columns-2"}
  onmousedown={handleMouseDown}
>
  {#if reader === null}
    <span class="brand">{t("app.name")}</span>
  {:else}
    {@const work = reader}
    <!-- The way out, where the product's name was: leaving the reader is the one action that returns to
         the library, and it is the same outcome the reader's own close control had. -->
    <button
      type="button"
      class="back"
      aria-label={t("reader.back")}
      title={t("reader.back")}
      onclick={work.onBack}
    >
      <svg
        viewBox="0 0 24 24"
        width="16"
        height="16"
        fill="none"
        stroke="currentColor"
        stroke-width="1.7"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
        focusable="false"
      >
        <path d="M14 6l-6 6 6 6" />
      </svg>
    </button>

    <!-- The work's own cover, or the mark a card falls back to when there is none. -->
    {#if work.cover !== null}
      <img class="cover" src={work.cover} alt="" aria-hidden="true" />
    {:else}
      <span class="mark" aria-hidden="true"></span>
    {/if}

    <!-- S9/L83: the title and the author are ONE piece the height of the cover, each line with its own
         line-height and the pair centred against it. The old block centred nothing, so the byline sat
         on the block's floor and the title looked broken. -->
    <div class="meta">
      <p class="title">{work.title}</p>
      {#if work.byline !== ""}
        <p class="byline">{work.byline}</p>
      {/if}
    </div>

    <!-- S10: the page chip. It is the data — where the reader is and how long the book is — in tabular
         figures, and one press opens the field that changes it. It is the LAST of the work's pieces,
         immediately before the view's controls in the wide modes and the window's own controls. -->
    {#if asking}
      <form
        class="ask"
        onsubmit={(event) => {
          event.preventDefault();
          submitJump();
        }}
      >
        <label class="ask-label" for="reader-jump">{t("reader.jump")}</label>
        <input
          id="reader-jump"
          class="ask-input"
          type="number"
          min="1"
          bind:value={typed}
          onblur={() => {
            asking = false;
            typed = "";
          }}
        />
      </form>
    {:else}
      <button
        type="button"
        class="jump"
        aria-label={chip.label}
        title={t("reader.jump")}
        onclick={() => (asking = true)}
      >
        <span class="jump-now">{chip.page}</span>
        {#if chip.total !== null}
          <span class="jump-sep">/</span><span class="jump-of">{chip.total}</span>
        {/if}
      </button>
    {/if}

    <!-- S17: the view's controls, in the two wide modes: the boards draw the zoom and the way into
         concentration here, immediately after the page chip. The reader owns the markup and the handlers;
         the bar lends the strip. -->
    {#if work.viewControls !== null}
      {@render work.viewControls()}
    {/if}

    <!-- One rule of separation between the reader's controls and the window's own. -->
    <span class="divider" role="presentation"></span>
  {/if}

  <div class="controls" role="group" aria-label={t("window.controls")}>
    {#each windowControls as control (control.action)}
      <!-- S20: the state is the WINDOW's, and `true` is the only value that means "pressed". `null` — no
           answer yet — is drawn as the unpressed control with its toggle state unsaid, rather than as
           `false`: claiming the window is windowed would be the same offline guess in the other direction. -->
      {@const restore = control.action === "maximize" && maximized === true}
      {@const labelKey = restore ? "window.restore" : control.labelKey}
      {@const icon = restore ? "restore" : control.icon}
      <button
        type="button"
        class:close={control.action === "close"}
        class:pressed={restore}
        title={t(labelKey)}
        aria-label={t(labelKey)}
        aria-pressed={control.action === "maximize" && maximized !== null ? maximized : undefined}
        disabled={!inTauri}
        onclick={() => onAction(control)}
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
          {#if icon === "minimize"}
            <path d="M6 12h12" />
          {:else if icon === "maximize"}
            <rect x="6" y="6" width="12" height="12" rx="1.6" />
          {:else if icon === "restore"}
            <!-- The state the window is in when the control is pressed: stacked panes, the shape the
                 platform uses for "restore". -->
            <rect x="5.5" y="8" width="9.5" height="9.5" rx="1.4" />
            <path d="M9 8V6.5A1.5 1.5 0 0 1 10.5 5h7A1.5 1.5 0 0 1 19 6.5v7a1.5 1.5 0 0 1-1.5 1.5H16" />
          {:else if icon === "hide"}
            <!-- R16: the first drawing was an arrow into a tray, and the user read it as "download" —
                 which it is, in every icon set. Hiding a window is hiding it, so this is an eye with
                 a slash: the one metaphor that cannot be mistaken for a transfer. -->
            <path d="M4.2 12s3-5.2 7.8-5.2S19.8 12 19.8 12s-3 5.2-7.8 5.2S4.2 12 4.2 12z" />
            <circle cx="12" cy="12" r="2.1" />
            <path d="M5 19 19 5" />
          {:else}
            <path d="M7 7l10 10" />
            <path d="M17 7L7 17" />
          {/if}
        </svg>
      </button>
    {/each}
  </div>
</header>

<style>
  /* The bar's words are rem-sized, so its drawings are too: at the full-screen root the bar is taller and
     a 16 px glyph would read as an undersized control. */
  button svg {
    width: 1rem;
    height: 1rem;
  }

  header {
    flex: none;
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.05), rgba(255, 255, 255, 0.015)), var(--glass);
    backdrop-filter: blur(var(--glass-blur)) saturate(1.08);
    -webkit-backdrop-filter: blur(var(--glass-blur)) saturate(1.08);
    border-bottom: 1px solid var(--glass-border);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    height: 2.75rem;
    padding: 0 0.35rem 0 1rem;
    color: var(--fg);
    user-select: none;
    /* The page field opens inside the bar, and a positioned header keeps anything under it from painting
       over the bar. Two is the shell's own layer (its body is one), and it stays under a modal so opening
       the book's editor still covers the bar. */
    position: relative;
    z-index: 2;
  }

  /* The wordmark is the one place the product names itself. The dot is the mark: one accent, small,
     and it is not a button and not a status — it only says "this is mirk". A pseudo-element keeps the
     markup unchanged, so the accessible name is still just the product's name. */
  .brand {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    font-size: 0.95rem;
    font-weight: var(--weight-semibold);
    letter-spacing: -0.01em;
  }

  .brand::before {
    content: "";
    width: 0.4rem;
    height: 0.4rem;
    border-radius: 50%;
    background: var(--brand);
    box-shadow: 0 0 14px var(--brand-glow), 0 0 3px var(--brand);
    /* L4: the one moving glint in the interface — slow enough to read as a reflection rather than a
       notification, and still for anyone who asked for less motion. */
    animation: brand-glint 7s ease-in-out infinite;
  }

  @keyframes brand-glint {
    0%,
    100% {
      box-shadow: 0 0 12px var(--brand-glow), 0 0 3px var(--brand);
    }
    50% {
      box-shadow: 0 0 22px var(--brand-glow), 0 0 5px var(--brand);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .brand::before {
      animation: none;
    }
  }

  .controls {
    display: flex;
    gap: 0.1rem;
  }

  header button {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--fg-muted);
    font: inherit;
    font-size: 0.8rem;
    line-height: 1;
    cursor: pointer;
    transition: background var(--fast) var(--ease), color var(--fast) var(--ease);
  }

  /* The square controls: the four window buttons and the way back. 28 px at the design's root, in rem so
     the full-screen root grows them with the bar; the reader's bar pins them to the board's 28 px. */
  .controls button,
  .back {
    width: 1.75rem;
    height: 1.75rem;
    border-radius: var(--r-sm);
  }

  header button:hover:not(:disabled) {
    background: var(--surface-2);
    color: var(--fg);
  }

  /* The maximised state is a state, not only a label: the control stays lifted while the window is
     full screen, the same way a pressed toggle does. */
  header button.pressed:not(:disabled) {
    background: var(--surface-2);
    color: var(--fg);
  }

  header button.close:hover:not(:disabled) {
    background: var(--danger);
    color: #ffffff;
  }

  header button:disabled {
    opacity: 0.35;
    cursor: default;
  }

  /* The reader's bar: ONE 44 px strip carrying the work, with the board's measurements
     (`design/pdf-reader-responsive/01..04`). The numbers are the board's own pixels rather than rem, because
     the board keeps the bar at 44 in every mode — full screen grows the interface (L15) but not this strip,
     which is the window's frame and not part of the document. The library's bar keeps its rem sizing. */
  header.reading {
    height: 44px;
    gap: 10px;
    padding: 0 6px 0 8px;
  }

  header.reading button svg {
    width: 16px;
    height: 16px;
  }

  header.reading .controls {
    gap: 1px;
  }

  header.reading .controls button,
  header.reading .back {
    width: 28px;
    height: 28px;
    border-radius: 6px;
  }

  /* The work's cover, at the height of the title/author block beside it. */
  .cover,
  .mark {
    flex: none;
    width: 1.5rem;
    height: 1.875rem;
    border-radius: 3px;
  }

  header.reading .cover,
  header.reading .mark {
    width: 24px;
    height: 30px;
  }

  .cover {
    object-fit: cover;
    border: 1px solid var(--line-strong);
    background: var(--surface-1);
  }

  /* The fallback a card uses: a cover that could not be rendered is the mark, not a broken image. */
  .mark {
    background: var(--brand);
  }

  /* S9/L83: ONE block the height of the cover, the two lines centred inside it, each with its own
     line-height. The whole point is that the pair never leans: a title with the default line-height and
     a byline pinned under it is what read as "un poco roto". */
  .meta {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    flex-direction: column;
    justify-content: center;
    height: 1.875rem;
    gap: 2px;
  }

  header.reading .meta {
    height: 30px;
  }

  .title,
  .byline {
    margin: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .title {
    font-size: 0.8125rem;
    line-height: 1.1;
    font-weight: 500;
    letter-spacing: -0.01em;
    color: var(--fg);
  }

  header.reading .title {
    font-size: 13px;
  }

  .byline {
    font-size: 0.6875rem;
    line-height: 1.1;
    letter-spacing: 0.005em;
    color: var(--fg-muted);
  }

  header.reading .byline {
    font-size: 11px;
  }

  /* S10: the page chip. It is the data the reader always wants — `256 / 624` — not a word asking for a
     turn, so it is drawn in tabular figures on one baseline, the same piece as the zoom control in the
     footer (12 px, 26 px tall, the same side padding), and it opens the field when pressed. */
  .jump {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 3px;
    height: 1.625rem;
    padding: 0 0.5625rem;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface-1);
    color: var(--fg);
    font-size: 0.75rem;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }

  /* The chip and the strip are one piece, so they are measured in the same unit: the board's 26 px, 12 px
     and 9 px stay exactly those numbers in full screen too, where the rest of the interface is drawn on an
     18 px root (L15). In rem the chip was the one thing inside the bar that outgrew the bar it sits in. */
  header.reading .jump {
    height: 26px;
    padding: 0 9px;
    font-size: 12px;
  }

  .jump:hover:not(:disabled) {
    background: var(--surface-2);
    border-color: var(--line-strong);
    color: var(--fg);
  }

  .jump-now {
    font-weight: 600;
  }

  .jump-sep,
  .jump-of {
    color: var(--fg-muted);
  }

  .ask {
    flex: none;
    display: flex;
    align-items: center;
    gap: 0.375rem;
  }

  .ask-label {
    font-size: 0.6875rem;
    color: var(--fg-muted);
  }

  .ask-input {
    width: 3.5rem;
    height: 1.625rem;
    padding: 0 0.375rem;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    background: var(--surface-1);
    color: var(--fg);
    font: inherit;
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
  }

  /* S14: two per row is the 430 px window, and board 01 is the only one that changes the work's block: the
     author goes, and the title takes 12 px over two lines before it is cut, so a long one is not cut in the
     middle of its first word. The MODE decides rather than a breakpoint, because the mode is what sized the
     window: a narrow browser window whose layout is three per row must not draw the narrow drawing, and the
     bar's compact form is the same fact the gutter and the zoom rules already switch on. Every control
     stays; nothing is pushed onto a second row. */
  header.reading.compact .byline,
  header.reading.compact .ask-label {
    display: none;
  }

  header.reading.compact .title {
    display: -webkit-box;
    font-size: 12px;
    line-height: 1.12;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    white-space: normal;
  }

  /* The one rule that separates the reader's controls from the window's. */
  .divider {
    flex: none;
    width: 1px;
    height: 1.125rem;
    margin: 0 0.125rem;
    background: var(--line-strong);
  }

  header.reading .divider {
    height: 18px;
    margin: 0 2px;
  }
</style>
