<script lang="ts">
  import { onMount } from "svelte";
  import { errorSentence, type Translate } from "../lib/i18n";
  import {
    categoryEntries,
    currentUnixSeconds,
    homeCategories,
    libraryAuthors,
    libraryView,
    startCategoryRefresh,
    type FailureReason,
    type HomeCategory,
    type LibraryEntry,
  } from "../lib/library";
  import { categoryTitle } from "../lib/screens";
  import { DEFAULT_WINDOW_LAYOUT, type WindowLayout } from "../lib/window";
  import BookGrid from "./BookGrid.svelte";

  /**
   * The tile width each Inicio board measures (S13), layout by layout.
   *
   * Inicio's tiles are SMALLER than Biblioteca's cards on purpose: in Biblioteca the grid owns the whole
   * screen, while here the strip lives inside a panel and needs air on both sides. The three windowed
   * boards state the width outright — `design/inicio/01-inicio-430.html` draws 7.75 rem (124 px),
   * `02-inicio-634.html` 8.5 rem (136) and `03-inicio-838.html` 8.75 rem (140) — and full screen measures
   * it against the board's own seven-column cadence: its 65.4 rem column, minus the panel's two side
   * paddings and six gaps, over seven (`04-inicio-1920.html`).
   *
   * The column is inlined rather than carried as a variable because the application has no centred column
   * at full screen. That is the one thing of that board the application cannot honour: the tiles keep the
   * board's measured width, and more than seven of them fit in the wider column.
   */
  const tiles: Record<WindowLayout, string> = {
    "columns-2": "7.75rem",
    "columns-3": "8.5rem",
    "columns-4": "8.75rem",
    auto: "calc((65.4rem - 2 * 0.75rem - 6 * 0.6rem) / 7)",
  };

  /**
   * The air between a panel's head row and what it heads (S15), layout by layout.
   *
   * The window boards join the row to its strip at 8 px and separate two panels at 14 px; the owner
   * asked for more air inside the panel, so the join takes the 12 px those boards already give their
   * head row and their side padding. Twelve stays below the 14 px between two panels, so a section
   * still reads as one block. Full screen is the compressed board: 8 px is the smallest join any
   * board draws, and it is still almost three times the 0.18 rem the application drew there before.
   *
   * It is declared inline beside `--tile` for the same reason: one inspectable value per layout.
   */
  const headGaps: Record<WindowLayout, string> = {
    "columns-2": "0.75rem",
    "columns-3": "0.75rem",
    "columns-4": "0.75rem",
    auto: "0.5rem",
  };

  let {
    entries,
    inFlight,
    error,
    locale,
    layout = DEFAULT_WINDOW_LAYOUT,
    t,
    onOpenFolder,
    onOpenDocument,
    onOpenCategory,
    onNavigate,
  }: {
    entries: LibraryEntry[];
    inFlight: boolean;
    /** The listing's failure, with the cause the store classified (S2). */
    error: FailureReason | null;
    locale: string;
    /**
     * The window's layout, which decides each panel's rhythm and its tiles' width (S13).
     *
     * It is the same value Biblioteca is handed, and it is read here rather than from a breakpoint for
     * the reason `window.ts` states: the reader chose a layout, not a viewport width. Without it the
     * screen draws full screen's measurements, which is the layout the shell opens with.
     */
    layout?: WindowLayout;
    t: Translate;
    onOpenFolder: (entry: LibraryEntry) => void;
    /** Opens the document itself, in the system's own application for it (R37). */
    onOpenDocument: (entry: LibraryEntry) => void;
    onOpenCategory: (category: HomeCategory) => void;
    onNavigate: (target: "library" | "settings") => void;
  } = $props();

  // One instant for every carousel in a render, so "a long time" cannot differ between them (B3) —
  // and re-read on a tick, because the screen can stay open while a document crosses the staleness
  // threshold, which must move it between carousels without a remount.
  let now = $state(currentUnixSeconds());
  const sections = $derived(
    homeCategories.map((category) => ({
      category,
      items: categoryEntries(entries, category, now),
    })),
  );

  // R34: an Inicio with nothing to show has exactly TWO possible reasons, and the screen has to tell them
  // apart because they call for different actions — nothing has been found yet (the answer is a watched
  // folder), or documents exist and no source has recorded a reading (the answer is to open one, because
  // mirk never opens a document itself: it observes reading done elsewhere). One vague sentence over three
  // empty carousels was exactly what left the user asking whether the screen worked at all.
  const nothingToShow = $derived(sections.every((section) => section.items.length === 0));

  // L47. What the screen shows is one decision, and it lives in `libraryView` so Inicio and
  // Biblioteca obey the same rule and a test can pin it without rendering anything. The loader is the
  // sentence the catalogue already had for the first load: "Loading the library…" is exactly as true
  // of a rescan or a folder removal as it is of the first read, so no second string was added. That
  // sentence IS the loader — a spinner would add motion without adding information.
  const view = $derived(libraryView(entries, inFlight));

  // R40/S1. The editor's author list comes from the WHOLE listing, not from the carousel slice each grid
  // is handed: an author whose only document a carousel does not show would otherwise not exist there.
  const authorSuggestions = $derived(libraryAuthors(entries, locale));

  // The tick is the shared helper, and it is stopped when the screen unmounts, so a screen that is
  // not open runs no timer.
  onMount(() => startCategoryRefresh(() => (now = currentUnixSeconds())));
</script>

<!--
  Inicio (R2, R4). The header is only what names the screen: the explanatory prose is gone. What
  replaces it is the summaries themselves — three panels whose categories are stated on screen (B4),
  each holding a strip that scrolls sideways (B1) and each carrying the control that opens its full
  list (B2). A panel with nothing in it says so instead of showing an empty strip (B1).

  S13: each category is the section container its board draws — one surface, one hairline, one radius
  and one padding per section — with the heading and its control in the panel's own row. The tile
  width is that layout's single `--tile` value, which the strip and the empty slot both read.
-->
<section class="screen">
  <h1>{t("home.heading")}</h1>

  {#if view === "loading"}
    <p class="state">{t("library.loading")}</p>
  {:else if error !== null}
    <p class="state error">{t("library.error", { message: errorSentence(error.reasonCode, t) })}</p>
  {:else}
    {#if !inFlight && nothingToShow}
      <!-- R34. Only when there is nothing to show, so R2 still holds: the header names the screen, and a
           reader who has something in their library never sees this. It states the missing fact and offers
           the one action that can supply it — and it invents nothing, because an empty screen that fills
           itself with plausible-looking content is the lie this whole product exists to avoid. -->
      {@const emptyLibrary = entries.length === 0}
      <div class="first-run">
        <h2>{t(emptyLibrary ? "home.firstRun.emptyLibrary.title" : "home.firstRun.noRecords.title")}</h2>
        <p>
          {t(emptyLibrary ? "home.firstRun.emptyLibrary.body" : "home.firstRun.noRecords.body")}
        </p>
        <button type="button" onclick={() => onNavigate(emptyLibrary ? "settings" : "library")}>
          {t(emptyLibrary ? "home.firstRun.emptyLibrary.action" : "home.firstRun.noRecords.action")}
        </button>
      </div>
    {/if}
    {#each sections as section (section.category)}
      <section
        class="carousel"
        class:narrow={layout === "columns-2"}
        class:full={layout === "auto"}
        style="--tile: {tiles[layout]}; --head-gap: {headGaps[layout]}"
      >
        <div class="head">
          <h2>{categoryTitle(section.category, t)}</h2>
          <!-- B2: the button is at the top of the panel and opens the category's own screen. Its
               accessible name names the category, so three identical-looking controls are three
               different destinations to a screen reader as well. S13: it is the board's pill — a
               compact control with the arrow — and the words inside it are the catalogue's own.
               S15: the words and the arrow sit in their own boxes, so the control can carry a
               control's weight and hit area without becoming a primary action. -->
          <button
            type="button"
            class="more"
            aria-label={t("home.openCategoryLabel", {
              category: categoryTitle(section.category, t),
            })}
            onclick={() => onOpenCategory(section.category)}
          >
            <span class="more-label">{t("home.openCategory")}</span>
            <svg class="more-arrow" viewBox="0 0 16 16" width="12" height="12" fill="none"
              stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"
              aria-hidden="true">
              <path d="M3.5 8h9" />
              <path d="M8.5 4l4 4-4 4" />
            </svg>
          </button>
        </div>

        {#if section.items.length === 0}
          <!-- B1: an empty carousel keeps the place a card would take — the same cover placeholder, and
               the short message right under it — so the next heading is not pressed against this one.
               It is deliberately SHORTER than a carousel holding cards, because the user found a tile
               that reserved the whole text block too tall and too narrow: reserving that block was what
               made the card read as stretched, and the message floated in the middle of the emptiness
               it created (L31). -->
          <div class="empty">
            <div class="empty-cover" style="aspect-ratio: 9 / 11" aria-hidden="true"></div>
            <div class="empty-body">
              <p>{t("home.categoryEmpty")}</p>
            </div>
          </div>
        {:else}
          <BookGrid
            entries={section.items}
            authors={authorSuggestions}
            {t}
            {onOpenFolder}
            {onOpenDocument}
            layout="strip"
          />
        {/if}
      </section>
    {/each}
  {/if}
</section>

<style>
  /* The screen is a column of blocks whose spacing each block states (S13): the boards measure three
     different gaps — heading to first panel, panel to panel, and the 1 rem the first-run note and the
     state sentences keep — so one shared `gap` cannot carry them all. */
  .screen {
    display: flex;
    flex-direction: column;
  }

  /* The first-run note uses the same border and muted text as the rest of the application, so it reads as
     one more block of the screen rather than as an alert. Its 1 rem below the heading is the space the
     screen already gave it. */
  .first-run {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.5rem;
    margin-top: 1rem;
    padding: 0.85rem 1rem;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
  }

  .first-run h2 {
    margin: 0;
    font-size: var(--text-base);
    color: var(--fg);
  }

  .first-run p {
    margin: 0;
    font-size: var(--text-sm);
    line-height: 1.45;
    color: var(--fg-muted);
  }

  .first-run button {
    font: inherit;
    font-size: var(--text-sm);
    padding: 0.4rem 0.8rem;
    color: var(--fg);
    background: var(--surface-1);
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    cursor: pointer;
    transition: background var(--fast) var(--ease), border-color var(--fast) var(--ease);
  }

  .first-run button:hover {
    background: var(--surface-2);
    border-color: var(--line-strong);
  }

  /* The screen's title is the one the token file defines: no component states its own size. */
  h1 {
    margin: 0;
  }

  /* S13: each category is the section container the board draws — its own surface, hairline, radius and
     padding, drawn once per section — instead of a heading floating on the page. The three windows'
     boards agree on everything but the side padding, which is why they are stated three times: the 430
     window measures 10 px 11 px 12 px and a heading row that may wrap, 634 and 838 measure 10 px 12 px
     12 px on one row, and full screen trades padding for the height three panels need in 1080 px. */
  .carousel {
    /* The tile width is declared inline on the element so it is a single, inspectable value; BookGrid's
       strip and the empty slot below both read it as `--tile`. */
    display: flex;
    flex-direction: column;
    /* S15: the head row and the strip are two parts of one panel, not one block. The value is
       declared inline per layout because full screen is the board's compressed variant; a strip and
       an empty slot are both children of this panel, so both take the same gap. */
    gap: var(--head-gap);
    /* The screen's own 1 rem. The boards' measured gaps — 10 px from the heading to the first panel,
       14 px between two panels — are stated by the two rules that follow. */
    margin-top: 1rem;
    padding: 0.625rem 0.75rem 0.75rem;
    border: 1px solid var(--line);
    /* 14 px, the value all four boards draw. The radius scale has no 14 (its neighbours are 12 and 16)
       and the four panels agree with each other, so the board's number is the one stated. */
    border-radius: 0.875rem;
    /* The boards' 2.8 % white. The token layer's unfilled panel is the same idea at 3.5 %, and a panel
       named by a token is what keeps this from becoming a colour of its own. */
    background: var(--surface);
  }

  /* The board's 10 px between the screen's heading and the first panel. Later in the file than the
     sibling rule so the first panel goes on taking it. */
  .carousel:first-of-type {
    margin-top: 0.625rem;
  }

  /* The owner's own correction of the first mockups: *"agregar mas separacion entre cada seccion"* —
     14 px between two panels, so a section reads as a block and not as the next line of a list. */
  .carousel + .carousel {
    margin-top: 0.875rem;
  }

  /* 430: the third heading is long enough to meet the pill, so the row wraps and the pill keeps the right
     edge of the line it lands on, instead of squeezing the heading it belongs to. */
  .carousel.narrow .head {
    flex-wrap: wrap;
    align-items: baseline;
    column-gap: 0.5rem;
    row-gap: 0.125rem;
  }

  .carousel.narrow .head .more {
    margin-left: auto;
  }

  /* 430's side padding is 11 px rather than 12: the strip inside the panel is smaller than Biblioteca's
     cards, and the panel's own edge has to leave the next one visible. */
  .carousel.narrow {
    padding: 0.625rem 0.6875rem 0.75rem;
  }

  /* Full screen's panels are the same object drawn tighter: the heading, the three strips and the space
     between them have to fit in 1080 px, so the padding gives way — and the head-to-strip air is the
     layout's own inline value (S15). */
  .carousel.full {
    margin-top: 0.5rem;
    padding: 0.35rem 0.75rem 0.45rem;
  }

  .carousel.full:first-of-type {
    margin-top: 0.5rem;
  }

  .carousel.full + .carousel {
    margin-top: 1.15rem;
  }

  .head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 0.75rem;
  }

  /* Full screen has the room for a wider gap between the heading and its pill than the windows do. */
  .carousel.full .head {
    gap: 1rem;
  }

  /* A panel that follows the first-run note keeps the 1 rem the screen gives that note, at every
     layout: the note is the screen explaining itself, and the panels below it are not part of a board. */
  .first-run + .carousel {
    margin-top: 1rem;
  }

  h2 {
    margin: 0;
  }

  .head h2 {
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    line-height: 1.3;
    letter-spacing: -0.005em;
    color: var(--fg);
  }

  /* S15: the way out of a panel is a control, not a caption. The board's pill was 26 px tall on a plain
     hairline, and beside the heading it measured as a word. It keeps the pill's shape and its
     achromatic restraint — a section control must not compete with the category's name — and gains
     what a control needs to be recognised: the board's 26 px target plus one `--space-1` step (30 px),
     the control face at `--text-sm`/medium, a border that means something, a hover fill, a pressed
     fill, and the token layer's focus ring. The arrow still steps 2 px on hover; the movement is a
     flourish, not the affordance. */
  .head .more {
    display: inline-flex;
    align-items: center;
    flex: none;
    gap: var(--space-1);
    min-height: 1.875rem;
    padding: 0 var(--space-3);
    border: 1px solid var(--line-strong);
    border-radius: var(--r-full);
    background: var(--surface-1);
    color: var(--fg);
    font: inherit;
    font-size: var(--text-sm);
    font-weight: var(--weight-medium);
    line-height: 1;
    cursor: pointer;
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }

  /* The label and the arrow are one box each: the words never wrap away from the arrow, and the arrow
     keeps its 12 px when the panel is at its narrowest. */
  .more-label {
    white-space: nowrap;
  }

  .head .more svg {
    flex: none;
    transition: transform var(--fast) var(--ease);
  }

  .head .more:hover {
    background: var(--surface-2);
  }

  .head .more:active {
    background: var(--surface-3);
  }

  .head .more:focus-visible {
    outline: 2px solid var(--line-focus);
    outline-offset: 2px;
  }

  /* The board's one gesture on the control: the arrow steps 2 px towards what it opens. */
  .head .more:hover svg {
    transform: translateX(2px);
  }

  /* The loading and error sentences are the only children the screen has in those states, so their
     1 rem below the heading is stated here rather than left to a shared gap. */
  .state {
    margin: 1rem 0 0;
    color: var(--fg-muted);
  }

  /* The empty slot is the same rectangle as a real card: the same width, padding and border, a cover
     with the same 9/11 ratio, and the same fixed-height text block below it. They are the same size
     because they are built from the same numbers, not because two sets of numbers were tuned to agree —
     which is what the user asked for. */
  /* The same chrome the real card has — one surface, one hairline, same radius — so the empty slot reads
     as a card-shaped slot rather than as a dashed box drawn around the cover placeholder. The first
     attempt copied the card's measurements but kept a dashed translucent frame, and the result was a
     frame inside a frame (L31). */
  .empty {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    width: var(--tile);
    padding: 0.45rem;
    box-sizing: border-box;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
  }

  /* The same cover the card draws, rule for rule: the placeholder and a real cover are one object. */
  .empty-cover {
    /* Same `border-box` ratio as the card's cover, so both are the same rectangle. */
    box-sizing: border-box;
    border: 1px solid var(--line);
    border-radius: var(--r-md);
    background: var(--surface-1);
    background-image: repeating-linear-gradient(
      45deg,
      transparent 0 9px,
      rgba(255, 255, 255, 0.018) 9px 18px
    );
    color: var(--fg-subtle);
    font-size: var(--text-xs);
  }

  .empty-body {
    display: flex;
    align-items: center;
    justify-content: center;
    text-align: center;
  }

  .empty-body p {
    margin: 0;
    color: var(--fg-subtle);
    font-size: var(--text-xs);
  }

  .state.error {
    color: var(--danger);
  }
</style>
