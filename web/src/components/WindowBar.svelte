<script lang="ts">
  import type { Translate } from "../lib/i18n";
  import {
    windowControls,
    type ReaderBar,
    type ReaderFit,
    type WindowControl,
  } from "../lib/window";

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
    /** Whether the full-screen layout is in force, which flips the maximise control to restore. */
    maximized: boolean;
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

  /** The three fit rules the zoom menu offers, in the order the reader meets them. */
  const fits: readonly ReaderFit[] = ["page", "width", "auto"];

  /** Whether the zoom menu is open. It is the menu's own presentation, not the reader's state. */
  let zooming = $state(false);
  /** Whether the page field is open, and what the reader typed in it — one-based, as pages are counted. */
  let asking = $state(false);
  let typed = $state<string | number>("");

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

  R5 of `odd/tasks/reader.md` makes it the reader's bar too (S7–S9): while a document is open, the work
  — its cover, title and author — takes the wordmark's place, and the controls that act on the document
  (the way back, the page field, the zoom and concentration) sit beside the window controls. ONE strip,
  not two: the paper gains the height the reader's own second strip used to take. The measurements are
  the board's (`design/pdf-reader-responsive/01-two-per-row.html`): a 44 px strip, a 24 × 30 cover, a 30 px
  title/author block matching it, 26 px pills and the 28 px icon buttons the bar already draws.
-->
<!-- The bar is a drag handle, not a control; its own buttons carry the interactive semantics. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<header onmousedown={handleMouseDown}>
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

    <!-- S9: the page field lives here now. It collects the number; the reader converts and clamps it. -->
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
        aria-label={t("reader.jump")}
        title={t("reader.jump")}
        onclick={() => (asking = true)}
      >
        <svg
          viewBox="0 0 24 24"
          width="13"
          height="13"
          fill="none"
          stroke="currentColor"
          stroke-width="1.7"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
          focusable="false"
        >
          <path d="M5 12h11" />
          <path d="M12 7l5 5-5 5" />
          <path d="M19 5v14" />
        </svg>
        <span class="jump-text">{t("reader.jump")}</span>
      </button>
    {/if}

    <!-- The zoom is one control that names the rule in force, with the rules and the ladder under it. -->
    <div class="zoom">
      <button
        type="button"
        class="zoom-button"
        aria-haspopup="listbox"
        aria-expanded={zooming}
        aria-label={`${t("reader.zoom")}: ${work.zoom.label}`}
        onclick={() => (zooming = !zooming)}
      >
        <span class="zoom-label">{work.zoom.label}</span>
        <span class="caret" aria-hidden="true">▾</span>
      </button>
      {#if zooming}
        <div class="zoom-menu" role="listbox" aria-label={t("reader.zoom")}>
          {#each fits as fit (fit)}
            <button
              type="button"
              class="opt"
              role="option"
              aria-selected={work.zoom.pinned === null && work.zoom.fit === fit}
              onclick={() => {
                zooming = false;
                work.zoom.onFit(fit);
              }}
            >
              <span>{t(`reader.fit.${fit}`)}</span><span class="dot"></span>
            </button>
          {/each}
          <div class="sep" role="presentation"></div>
          {#each work.zoom.ladder as value (value)}
            <button
              type="button"
              class="opt"
              role="option"
              aria-selected={work.zoom.pinned === value}
              onclick={() => {
                zooming = false;
                work.zoom.onPercent(value);
              }}
            >
              <span>{value}%</span>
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
      aria-pressed={work.concentrating}
      disabled={!inTauri}
      onclick={work.onConcentrate}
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

    <!-- One rule of separation between the reader's controls and the window's own. -->
    <span class="divider" role="presentation"></span>
  {/if}

  <div class="controls" role="group" aria-label={t("window.controls")}>
    {#each windowControls as control (control.action)}
      {@const restore = control.action === "maximize" && maximized}
      {@const labelKey = restore ? "window.restore" : control.labelKey}
      {@const icon = restore ? "restore" : control.icon}
      <button
        type="button"
        class:close={control.action === "close"}
        class:pressed={restore}
        title={t(labelKey)}
        aria-label={t(labelKey)}
        aria-pressed={control.action === "maximize" ? maximized : undefined}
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
    /* The zoom menu opens below the bar, and a positioned header is what keeps it above the window's
       own body instead of being painted under the next panel. Two is the shell's own layer (its body is
       one), and it stays under a modal so opening the book's editor still covers the bar. */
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

  /* The square controls: the four window buttons, the way back, and the way into concentration.
     28 px at the design's root, in rem so the full-screen root grows them with the bar. */
  .controls button,
  .back,
  .concentrate {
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

  /* The work's cover, at the height of the title/author block beside it. */
  .cover,
  .mark {
    flex: none;
    width: 1.5rem;
    height: 1.875rem;
    border-radius: 3px;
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

  .byline {
    font-size: 0.6875rem;
    line-height: 1.1;
    letter-spacing: 0.005em;
    color: var(--fg-muted);
  }

  /* The page control is a pill, not a menu: one press opens the field beside it. */
  .jump {
    flex: none;
    gap: 0.375rem;
    height: 1.625rem;
    padding: 0 0.625rem;
    border: 1px solid var(--line);
    border-radius: var(--r-full, 999px);
    color: var(--fg-muted);
    font-size: 0.6875rem;
  }

  .jump:hover:not(:disabled) {
    background: var(--surface-1);
    color: var(--fg);
  }

  .jump svg {
    width: 0.8125rem;
    height: 0.8125rem;
    opacity: 0.75;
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
    font-size: 0.6875rem;
    font-variant-numeric: tabular-nums;
  }

  .zoom {
    position: relative;
    flex: none;
  }

  .zoom-button {
    display: flex;
    align-items: center;
    gap: 0.375rem;
    height: 1.625rem;
    padding: 0 0.5rem;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-sm, 6px);
    background: var(--surface-1);
    color: var(--fg);
    font-size: 0.6875rem;
    font-variant-numeric: tabular-nums;
  }

  .zoom-button .caret {
    font-size: 0.5625rem;
    color: var(--fg-muted);
  }

  .zoom-menu {
    position: absolute;
    top: 1.875rem;
    right: 0;
    z-index: 5;
    min-width: 11rem;
    padding: 0.375rem;
    background: #14101d;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-md, 8px);
    box-shadow: var(--shadow-modal);
  }

  .opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    width: 100%;
    height: 1.625rem;
    padding: 0 0.5rem;
    border: 0;
    border-radius: var(--r-sm, 6px);
    background: none;
    color: var(--fg-muted);
    font-size: 0.6875rem;
    text-align: left;
  }

  .opt:hover {
    background: var(--surface-2);
    color: var(--fg);
  }

  .opt[aria-selected="true"] {
    color: var(--fg);
  }

  .opt .dot {
    width: 0.75rem;
    height: 0.75rem;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.16);
  }

  .opt[aria-selected="true"] .dot {
    background: var(--success);
    box-shadow: 0 0 0 2px rgba(143, 214, 180, 0.22);
  }

  /* L11 of `odd/tasks/reader.md`'s board (`design/pdf-reader-responsive/01-two-per-row.html`): the narrowest window is
     430 px, and the bar is ONE row there too — nothing may be pushed off it, least of all the window's own
     controls. What gives way, in this order: the author, the air between the controls, the zoom's label,
     the pill's word and the rule before the window controls. Every control stays reachable; what goes is
     its text, not its action. */
  @media (max-width: 520px) {
    header {
      gap: 0.375rem;
      padding: 0 0.25rem 0 0.375rem;
    }

    .back,
    .concentrate,
    .controls button {
      width: 1.625rem;
      height: 1.625rem;
    }

    button svg {
      width: 0.9375rem;
      height: 0.9375rem;
    }

    .cover,
    .mark {
      width: 1.125rem;
      height: 1.5rem;
    }

    .meta {
      height: 1.5rem;
    }

    .title {
      font-size: 0.75rem;
    }

    /* The author is the first thing the narrow bar gives up, and it is the one thing that is not an
       action: everything below loses a word, not a control. */
    .byline,
    .jump-text,
    .zoom-label,
    .ask-label,
    .divider {
      display: none;
    }

    .jump,
    .zoom-button {
      padding: 0 0.375rem;
    }

    /* The 26 px gap the controls keep in a window, and none in the narrow bar, which has no room for air
       it does not spend on the title. */
    .controls {
      gap: 0;
    }
  }

  .sep {
    height: 1px;
    margin: 0.375rem 0.5rem;
    background: var(--line);
  }

  /* The one rule that separates the reader's controls from the window's. */
  .divider {
    flex: none;
    width: 1px;
    height: 1.125rem;
    margin: 0 0.125rem;
    background: var(--line-strong);
  }
</style>
