<script lang="ts">
  import type { Translate } from "../lib/i18n";
  import { settingsSectionTitle } from "../lib/screens";
  import { gridColumns, layoutLabelKey, windowLayouts, type WindowLayout } from "../lib/window";

  let {
    layout,
    t,
    onLayout,
    onBack,
  }: {
    layout: WindowLayout;
    t: Translate;
    onLayout: (layout: WindowLayout) => void;
    /** Returns to the Ajustes index (R43/S2), through the same hash navigation as everything else. */
    onBack: () => void;
  } = $props();

  /**
   * Each option with the window it produces (S5).
   *
   * The bars are the count `gridColumns` asks the grid for, so a picture cannot promise a row the grid
   * would not draw. Full screen has no count of its own — `auto-fill` decides — so its picture is four
   * bars filling the width beside the rail, which is where its navigation sits.
   */
  const options = windowLayouts.map((option) => ({
    option,
    bars: Array.from({ length: option === "auto" ? 4 : Number(gridColumns(option)) }),
    railed: option === "auto",
  }));
</script>

<!--
  S5 of `odd/tasks/ui-0.3.0.md`. The Ventana sub-screen: how many documents a row holds, and with it how
  the window is used.

  The four choices are DRAWN instead of described: each one carries a picture of the window it produces,
  above its name, so the decision is made by looking at four windows rather than by reading four labels.
  The window in force carries the fill, the check and "in use" — one statement of the state, since the
  pressed button already announces it — and one line at the bottom says what the choice does. Board:
  `design/settings-window/03-settings-window-838.html`.
-->
<section class="screen">
  <!-- R43/S2: a way back, named after the screen it returns to. It is a control of its own — a pill with
       its border and its background — so it reads as a destination instead of as a caption. -->
  <button type="button" class="back" aria-label={t("settings.backLabel")} onclick={onBack}>
    <svg
      viewBox="0 0 16 16"
      width="12"
      height="12"
      fill="none"
      stroke="currentColor"
      stroke-width="1.7"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d="M12.5 8h-9" />
      <path d="M7.5 4 3.5 8l4 4" />
    </svg>
    {t("settings.back")}
  </button>

  <h1>{settingsSectionTitle("window", t)}</h1>

  <!-- One decision, four forms. The group is named, and each option is a pressed button, so the state is
       asked for rather than inferred from which card looks brighter. -->
  <div class="options" role="group" aria-label={t("settings.window.label")}>
    {#each options as { option, bars, railed } (option)}
      <button
        type="button"
        class="option"
        aria-pressed={layout === option}
        onclick={() => onLayout(option)}
      >
        <!-- The drawing is decoration: the option's name and `aria-pressed` are its accessible name. -->
        <span class="preview" class:full={railed} aria-hidden="true">
          {#if railed}
            <i class="rail"></i>
          {/if}
          {#each bars as _bar, index (index)}
            <i class="bar"></i>
          {/each}
        </span>

        <span class="label">
          <span class="name">{t(layoutLabelKey(option))}</span>
          {#if layout === option}
            <!-- The check is the drawing of the state the button already announces, so it is hidden from
                 assistive technology rather than saying "in use" a second time. -->
            <span class="state" aria-hidden="true">
              <svg
                viewBox="0 0 20 20"
                width="12"
                height="12"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
                focusable="false"
              >
                <path d="M4 10.5l4 4 8-9" />
              </svg>
              {t("settings.window.inUse")}
            </span>
          {/if}
        </span>
      </button>
    {/each}
  </div>

  <p class="note">{t("settings.window.note")}</p>
</section>

<style>
  /* Motion: the two transitions here and the 2 px hover shift are the only movement on this screen, and
     `styles/tokens.css` already collapses every transition for a reader who asked for less of it — so
     this component adds no `prefers-reduced-motion` rule of its own. */
  .screen {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  h1 {
    margin: 0;
  }

  /* The way back is a control, not a caption: 28 px of height, its own border and fill, and a chevron in
     the mark's colour so the direction reads before the word does. */
  .back {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: 0.3rem;
    min-height: 1.75rem;
    padding: 0 0.7rem 0 0.5rem;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
    background: var(--surface-1);
    color: var(--fg);
    font: inherit;
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    cursor: pointer;
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }

  .back svg {
    color: var(--brand);
    transition: transform var(--fast) var(--ease);
  }

  .back:hover {
    background: var(--surface-2);
    border-color: var(--line-strong);
  }

  .back:hover svg {
    transform: translateX(-2px);
  }

  .back:focus-visible {
    outline: 2px solid var(--line-focus);
    outline-offset: 2px;
  }

  /* Two pictures per row while the window is narrow, four in a row once there is room — the same 52 rem
     the index uses, and where the four windows can finally be compared at a glance. */
  .options {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.625rem;
  }

  .option {
    display: grid;
    gap: 0.5rem;
    padding: 0.7rem 0.7rem 0.75rem;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    background: var(--surface);
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }

  .option:hover {
    background: var(--surface-1);
    border-color: var(--line-strong);
  }

  /* The window in force: the board's own fill and border, and the one colour on this screen that says
     "this is the one". */
  .option[aria-pressed="true"] {
    border-color: rgba(230, 163, 201, 0.5);
    background: rgba(230, 163, 201, 0.1);
  }

  .option:focus-visible {
    outline: 2px solid var(--line-focus);
    outline-offset: 2px;
  }

  /* The drawn window: a pane with the bars of the row inside it. The bars are gradients, not images, so
     the picture follows the palette instead of contradicting it. */
  .preview {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    align-items: end;
    gap: 3px;
    height: 3.625rem;
    padding: 0.3125rem;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-sm);
    background: rgba(10, 7, 20, 0.6);
    overflow: hidden;
  }

  .bar {
    display: block;
    height: 2.125rem;
    border-radius: 2px;
    background: linear-gradient(170deg, var(--surface-3), var(--surface));
  }

  /* Full screen is the layout whose navigation moves into a rail, so its picture shows one — the only
     thing that tells it apart from four per row at a glance. */
  .preview.full {
    grid-auto-flow: row;
    grid-template-columns: 0.75rem repeat(4, minmax(0, 1fr));
  }

  .rail {
    display: block;
    align-self: stretch;
    height: 100%;
    border-radius: 2px;
    background: var(--surface-3);
    box-shadow: inset -1px 0 0 var(--line-strong);
  }

  .label {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
  }

  .name {
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
  }

  .state {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    font-size: var(--text-xs);
    color: var(--brand);
  }

  .state svg {
    flex: none;
  }

  /* The screen's one line of prose. The board paints it with `--fg-subtle`, which the token layer
     reserves for non-essential marks; this sentence is the screen's explanation, so it takes the muted
     body tone instead. */
  .note {
    margin: 0;
    font-size: var(--text-xs);
    line-height: 1.5;
    color: var(--fg-muted);
  }

  /* Four in a row once there is room: the comparison the board makes at 838 px. */
  @media (min-width: 52rem) {
    .options {
      grid-template-columns: repeat(4, minmax(0, 1fr));
      gap: 0.75rem;
    }
  }
</style>
