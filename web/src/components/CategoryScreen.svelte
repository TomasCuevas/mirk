<script lang="ts">
  import { onMount } from "svelte";
  import { errorSentence, type Translate } from "../lib/i18n";
  import {
    categoryEntries,
    currentUnixSeconds,
    libraryAuthors,
    libraryView,
    startCategoryRefresh,
    type FailureReason,
    type HomeCategory,
    type LibraryEntry,
  } from "../lib/library";
  import { categoryDefinition, categoryTitle } from "../lib/screens";
  import BookGrid from "./BookGrid.svelte";

  let {
    category,
    entries,
    inFlight,
    error,
    locale,
    t,
    onOpenFolder,
    onOpenDocument,
    onBack,
  }: {
    category: HomeCategory;
    entries: LibraryEntry[];
    inFlight: boolean;
    /** The listing's failure, with the cause the store classified (S2). */
    error: FailureReason | null;
    locale: string;
    t: Translate;
    onOpenFolder: (entry: LibraryEntry) => void;
    /** Opens the document itself, in the system's own application for it (R37). */
    onOpenDocument: (entry: LibraryEntry) => void;
    onBack: () => void;
  } = $props();

  // The same measurement Inicio uses, so the carousel and its full list cannot disagree about which
  // documents belong to the category (B3) — and re-read on the same tick, for the same reason: the
  // list can stay open while a record crosses the staleness threshold.
  let now = $state(currentUnixSeconds());
  const items = $derived(categoryEntries(entries, category, now));

  // L47. The screen decides through the same pure function as Inicio and Biblioteca, over the
  // category's OWN list: an empty category is only presented AS empty once nothing is in flight, and
  // a category that already shows documents never loses them to a loader. The loader is the catalogue's
  // existing loading sentence, which is as true of a scan as of the first read.
  const view = $derived(libraryView(items, inFlight));

  // R40/S1. The editor's author list is computed from the WHOLE listing, not from the category's own
  // items: the category is what this screen shows, and the authors a reader may want to type are every
  // author the library holds.
  const authorSuggestions = $derived(libraryAuthors(entries, locale));

  onMount(() => startCategoryRefresh(() => (now = currentUnixSeconds())));
</script>

<!--
  One category's full list (B2), a screen of its own rather than a filter bolted onto Biblioteca. It
  renders the same cards through the same component as the library, and it states the category's own
  definition at the top (B4), because "finished" and "in progress" are readings of a stored position
  rather than facts the document carries.
-->
<section class="screen">
  <!-- A way back that does not depend on the bottom navigation. It calls the same navigation the
       navbar's Inicio button uses (App wires it to `selectScreen("home")`), so returning from a
       category uses the existing routing rather than a second mechanism. -->
  <!-- R15: a back control reads as one when it carries the arrow that means "back"; the text alone
       made it look like one more button. -->
  <button type="button" class="back" onclick={onBack}>
    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor"
        stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M12.5 8h-9" />
        <path d="M7.5 4 3.5 8l4 4" />
      </svg>
    {t("category.back")}
  </button>

  <h1>{categoryTitle(category, t)}</h1>
  <p class="definition">{categoryDefinition(category, t)}</p>

  {#if view === "loading"}
    <p class="state">{t("library.loading")}</p>
  {:else if error !== null}
    <p class="state error">{t("library.error", { message: errorSentence(error.reasonCode, t) })}</p>
  {:else if view === "empty"}
    <p class="state">{t("home.categoryEmpty")}</p>
  {:else}
    <BookGrid
      entries={items}
      authors={authorSuggestions}
      {t}
      {onOpenFolder}
      {onOpenDocument}
    />
  {/if}
</section>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  h1 {
    margin: 0;
  }

  .back {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    align-self: flex-start;
    padding: 0.35rem 0.6rem;
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    background: var(--surface-1);
    color: var(--fg-muted);
    font: inherit;
    font-size: var(--text-xs);
    cursor: pointer;
    transition: background var(--fast) var(--ease), color var(--fast) var(--ease);
  }

  .back:hover {
    background: var(--surface-2);
    color: var(--fg);
  }

  .definition,
  .state {
    margin: 0;
    color: var(--fg-muted);
  }

  .definition {
    font-size: var(--text-sm);
  }

  .state.error {
    color: var(--danger);
  }
</style>
