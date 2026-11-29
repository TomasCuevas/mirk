<script lang="ts">
  import { errorSentence, type Translate } from "../lib/i18n";
  import {
    ALL_AUTHORS,
    authorFilter,
    continueReading,
    describeAuthors,
    describeLibraryMessage,
    describeNoMatches,
    describeProgressView,
    displayTitle,
    fetchCover,
    filterAuthors,
    filterByAuthor,
    filterEntries,
    libraryAuthors,
    libraryView,
    pageWindow,
    paginate,
    recentWorks,
    sortEntries,
    sortKeys,
    type FailureReason,
    type LibraryEntry,
    type SortKey,
  } from "../lib/library";
  import { libraryPageSize, type WindowLayout } from "../lib/window";
  import { invoke } from "../lib/tauri";
  import BookGrid from "./BookGrid.svelte";

  let {
    entries,
    inFlight,
    error,
    locale,
    layout,
    t,
    onOpenFolder,
    onOpenDocument,
    onResetScroll,
    suggestionsCount,
    onOpenSuggestions,
  }: {
    entries: LibraryEntry[];
    inFlight: boolean;
    /** The listing's failure, with the cause the store classified (S2). */
    error: FailureReason | null;
    locale: string;
    /** The window's layout, which decides the page size, the pager's place and the filters' row (L11). */
    layout: WindowLayout;
    t: Translate;
    onOpenFolder: (entry: LibraryEntry) => void;
    /** Opens the document itself, in the system's own application for it (R37). */
    onOpenDocument: (entry: LibraryEntry) => void;
    /**
     * Puts the shell's scroll back at the top, which the screen asks for when it turns a page (L73).
     *
     * The shell owns the one scrolling container — the screen between the top bar and the navbar — so a
     * screen cannot reset it itself, and turning a page is not a navigation: `view` does not change, so
     * the reset that answers navigation never fires. Without this, page two of the library opens
     * wherever page one was scrolled to, which is the report that opened this round.
     */
    onResetScroll: () => void;
    /**
     * How many suggestions are waiting for a decision, or `null` while the queue has not answered.
     *
     * The three states are three sentences on purpose (S8 of `odd/tasks/suggestions-screen.md`): `null`
     * is "the queue has not answered yet", `0` is "there is genuinely nothing waiting", and a count is
     * a queue to decide. A screen that says "nothing to review" before the answer arrives is claiming
     * something it does not know.
     */
    suggestionsCount: number | null;
    /** Opens the suggestions screen, which is a view of its own (§8). */
    onOpenSuggestions: () => void;
  } = $props();

  // Filter, sort and page state is local to the screen, because it is a view of the listing and not a
  // property of the library. Filter and sort are pure functions over the listing already in hand
  // (S3/L19), and the page is cut from their result afterwards, so changing it cannot drop either.
  let query = $state("");
  let sort = $state<SortKey>("title");
  let page = $state(1);

  // R39. The author the reader picked, held as the selector's own value, where `ALL_AUTHORS` means
  // "all". What the screen actually filters by is *derived* from the authors the cards show right now
  // (`chosenAuthor`), which is how a chosen author who leaves the library falls back to "all" on the
  // next render, silently and without an effect watching for it (S4).
  let authorChoice = $state(ALL_AUTHORS);
  const authors = $derived(filterAuthors(entries, locale));
  const chosenAuthor = $derived(authorFilter(authors, authorChoice));
  // R40/S1. The editor's own list is a different rule over a different scope: every author the reader
  // has used, including their own, computed from the WHOLE listing — never from `paged.items`, which is
  // the ten documents this page holds and is exactly how an author on page two stopped existing.
  const authorSuggestions = $derived(libraryAuthors(entries, locale));

  // `null` means there is something to list, so the empty-library sentence and the grid are
  // mutually exclusive rather than layered.
  const emptyMessage = $derived(describeLibraryMessage(entries, t));
  // L47. One decision for what the screen shows, shared with Inicio and pinned without rendering: an
  // empty listing is only presented AS empty once nothing is in flight. The loader is the catalogue's
  // existing loading sentence, which is as true of a rescan as of the first read.
  const view = $derived(libraryView(entries, inFlight));
  // R39/S3: text first, then author, then order — one pipeline over the whole listing, so no two of
  // the three controls can disagree about what is on screen.
  const visible = $derived(
    sortEntries(filterByAuthor(filterEntries(entries, query), chosenAuthor), sort, locale),
  );
  // R10: the page is cut from the whole filtered, sorted listing, and the helper clamps the page into
  // range when a filter shrinks the listing under the reader. L11: the cut is the row's own size, so a
  // page never ends halfway through a row.
  const paged = $derived(paginate(visible, page, libraryPageSize(layout)));

  // S9 of `odd/tasks/ui-0.3.0.md`: the two sections the approved board draws above the whole library —
  // the work in progress with one way to continue, and a short row of what was opened. Both are
  // SELECTIONS made by `library.ts` and not by this screen: which work is "in progress", which ones are
  // "recent" and in what order are rules, and a rule decided by sorting inline is a rule nobody can test.
  // `null` and an empty row are the two answers that draw nothing at all — no empty box, no empty row —
  // and `recentWorks` leaves the work above out of the row below it, so no document appears twice.
  const continuing = $derived(continueReading(entries, t));
  const recent = $derived(recentWorks(entries, continuing === null ? null : continuing.entry));

  // S12 of `odd/tasks/ui-0.3.0.md`: the two sections draw the DOCUMENT's own cover, asked for through
  // the same command a grid card uses and kept here keyed by entry id. Both sections read from one
  // call site because a section is not a card: a card owns its own fetch, and these two share one
  // screen.
  //
  // What is displayed is only ever an answer: a rectangle with no entry here is the stand-in, which is
  // also what a `null` answer and a failed one leave behind — a missing cover is not an error the
  // reader should read. The effect depends on the SELECTION, so a different work in progress (or a row
  // that changed) is asked for on its first appearance, while `asked` — deliberately NOT reactive —
  // records the works already asked about, so a parent handing back the same library in a new array (a
  // rescan, a poll) re-runs the effect without asking again for a cover it already answered.
  let covers = $state<Record<number, string | undefined>>({});
  const asked = new Set<number>();
  const coverWorks = $derived(continuing === null ? recent : [continuing.entry, ...recent]);

  $effect(() => {
    for (const entry of coverWorks) {
      if (asked.has(entry.id)) {
        continue;
      }
      asked.add(entry.id);
      void fetchCover(entry, invoke).then((source) => {
        // `fetchCover` already turns a rejection into `null` (R32), so this only has to ignore it.
        if (source !== null) {
          covers[entry.id] = source;
        }
      });
    }
  });

  // One way to turn a page, so the scroll reset cannot be forgotten on one of the two controls — the
  // pager is rendered twice (above and below the grid) and both go through here.
  function turnTo(next: number): void {
    page = next;
    onResetScroll();
  }
  // R39/S5: the sentence for a listing filtered into nothing names what was filtered — the query when
  // there is text, the chosen author when there is not, and nothing at all when neither was set.
  const noMatches = $derived(describeNoMatches(query, chosenAuthor, t));
</script>

<section class="screen">
  <!-- S8 (L10): the way to the queue sits BESIDE the title, never on a row of its own. The screen is a
       flex column, so a bare button stretched across the whole width and read as a banner instead of an
       action; inside this row it keeps its own size and belongs to the screen it is on. -->
  <div class="title-row">
    <div class="title-text">
      <h1>{t("library.heading")}</h1>

      {#if view !== "loading" && error === null && entries.length > 0}
        <!-- R15: the count says something only when it says something new. "42 of 42 documents" is
             arithmetic dressed as information; the whole number is stated once, and the filtered
             fraction appears only when a filter or a page actually hides documents. It sits under the
             title, where a subtitle belongs, rather than floating at the end of a row of controls. -->
        <p class="lede">
          {paged.total === entries.length
            ? t("library.countAll", { total: entries.length })
            : t("library.count", { shown: paged.total, total: entries.length })}
        </p>
      {/if}
    </div>

    <!-- It stays reachable when the library itself is empty or failed to load — a reader with nothing in
         the library is the one who most needs the queue — and stays enabled with zero, because the screen
         that explains what a suggestion is, is the one that opens. -->
    <button class="suggestions-entry" type="button" onclick={onOpenSuggestions}>
      {suggestionsCount === null
        ? t("library.suggestions")
        : suggestionsCount === 0
          ? t("library.suggestionsNone")
          : t("library.suggestionsPending", { count: suggestionsCount })}
    </button>
  </div>

  {#if view === "loading"}
    <p class="state">{t("library.loading")}</p>
  {:else if error !== null}
    <p class="state error">{t("library.error", { message: errorSentence(error.reasonCode, t) })}</p>
  {:else if view === "empty"}
    <p class="state">{emptyMessage}</p>
  {:else}
    <div class="controls" class:row={layout === "auto"}>
      <label>
        <span>{t("library.filterLabel")}</span>
        <input type="search" bind:value={query} placeholder={t("library.filterPlaceholder")} />
      </label>
      <!-- R39/S1: a third control, beside the text filter and the sort — neither replaces the other two.
           It lists the authors the cards show plus an "all" entry, and it is bound one way to the
           RESOLVED choice so a value that left the library cannot stay in the box while the grid
           behind it lists everybody (S4). -->
      <label>
        <span>{t("library.authorLabel")}</span>
        <select
          value={chosenAuthor}
          onchange={(event) => (authorChoice = event.currentTarget.value)}
        >
          <option value={ALL_AUTHORS}>{t("library.authorAll")}</option>
          {#each authors as author (author)}
            <option value={author}>{author}</option>
          {/each}
        </select>
      </label>
      <label>
        <span>{t("library.sortLabel")}</span>
        <select bind:value={sort}>
          {#each sortKeys as key (key)}
            <option value={key}>{t(`library.sort.${key}`)}</option>
          {/each}
        </select>
      </label>
    </div>

    <!-- S9 of `odd/tasks/ui-0.3.0.md`: the two sections the approved board draws above the whole
         library — the work in progress with ONE way to continue, then a short row of what was opened.
         They are an opening, not a second listing: the grid below keeps its filters and its pager, and
         each section is omitted entirely when its selection is empty, because an empty box would claim
         there is something here about nothing. -->
    {#if continuing !== null || recent.length > 0}
      <!-- L11: two columns is the narrow window, where stacking is the only honest layout; from three
           per row the window has the room the wider board draws, and the two sections share one band. -->
      <div class="band" class:wide={layout !== "columns-2"}>
        {#if continuing !== null}
          {@const work = continuing}
          {@const author = describeAuthors(work.entry.authors, t)}
          {@const heroCover = covers[work.entry.id]}
          <section class="continue" aria-labelledby="library-continue">
            <h2 class="eyebrow" id="library-continue">{t("library.continue")}</h2>
            <div class="hero">
              <div class="hero-main">
                <!-- The cover's space, reserved the way the grid reserves it: the same 9/11 ratio,
                     so the document's real cover takes this rectangle without moving the text beside
                     it (S12). While the cover is on its way — and when the application answers "none"
                     or fails — the stand-in is what stays here: it carries no text, so it is hidden
                     from assistive technology, and the title beside it already names the work. A real
                     cover gets an empty `alt` for the same reason, and the same rectangle: the rules
                     below size and round both, so an arriving image cannot shift the layout. -->
                {#if heroCover !== undefined}
                  <img class="hero-cover" src={heroCover} alt="" />
                {:else}
                  <div class="hero-cover" aria-hidden="true"></div>
                {/if}
                <div class="hero-meta">
                  <p class="hero-title">{displayTitle(work.entry)}</p>
                  {#if author !== null}
                    <p class="hero-author">{t("library.author", { author })}</p>
                  {/if}
                  {#if work.bar !== null}
                    <!-- The percentage is the bar's own statement and it is visible text: a `role="img"`
                         label would have to invent a sentence the catalogue does not have. -->
                    <div class="hero-progress">
                      <span class="track" aria-hidden="true">
                        <span
                          class="fill"
                          style="width: {work.bar.fraction * 100}%; background: {work.bar.color}"
                        ></span>
                      </span>
                      <span class="percent">{work.bar.percent}</span>
                    </div>
                  {/if}
                  <!-- The position in the book, and only that: where the number came from is stated on
                       the card below, and the board keeps this line to the page. -->
                  <p class="position">{work.position}</p>
                </div>
              </div>
              <!-- The one control with a voice on this screen, and it names the document it resumes: on
                   a screen full of titles, "Keep reading" alone says nothing about which one. -->
              <button
                type="button"
                class="resume"
                aria-label="{t("library.continueResume")} {displayTitle(work.entry)}"
                onclick={() => onOpenDocument(work.entry)}
              >{t("library.continueResume")}</button>
            </div>
          </section>
        {/if}

        {#if recent.length > 0}
          <section class="recent" aria-labelledby="library-recent">
            <h2 class="eyebrow" id="library-recent">{t("library.recent")}</h2>
            <ul class="recent-list">
              {#each recent as item (item.id)}
                {@const view = describeProgressView(item, t)}
                {@const thumbnail = covers[item.id]}
                <li>
                  <!-- The same accessible name the grid's cards use for opening a document, so the two
                       ways into one work say the same thing to a screen reader. -->
                  <button
                    type="button"
                    class="recent-row"
                    aria-label={t("card.openDocument", { title: displayTitle(item) })}
                    onclick={() => onOpenDocument(item)}
                  >
                    <!-- S12: one rectangle per tile, filled with this work's own cover when the
                         application has one and left as the stand-in when it does not. -->
                    {#if thumbnail !== undefined}
                      <img class="thumb" src={thumbnail} alt="" />
                    {:else}
                      <span class="thumb" aria-hidden="true"></span>
                    {/if}
                    <span class="recent-meta">
                      <span class="recent-title">{displayTitle(item)}</span>
                    </span>
                    <span class="recent-state">
                      <span class="recent-percent">{view.marker}</span>
                      <span class="micro" aria-hidden="true">
                        <span
                          class="micro-fill"
                          style="width: {view.fraction * 100}%; background: {view.color}"
                        ></span>
                      </span>
                    </span>
                  </button>
                </li>
              {/each}
            </ul>
          </section>
        {/if}
      </div>
    {/if}

    {#if visible.length === 0}
      {#if noMatches !== null}
        <p class="state">{noMatches}</p>
      {/if}
    {:else}
      <!-- Responsive columns: two at phone width (the shell is 390 px) and more if the window ever grows.
   The later phone-shape request wins over the earlier three-column one here, deliberately (S2). Each card reserves its cover space without pretending to have one. -->
      <!-- R10 (L22, L27): the page controls sit above the grid as well as below it, because otherwise
           reaching them costs a page of scrolling — the opposite of what pagination is for. They are one
           snippet rendered twice, so the two copies cannot drift apart. -->
      {@render pager()}

      <BookGrid
        entries={paged.items}
        authors={authorSuggestions}
        {t}
        {onOpenFolder}
        {onOpenDocument}
      />

      {@render pager()}
    {/if}
  {/if}
  <!-- One definition of the page controls, rendered above and below the grid (R10, L27). The buttons
       move the window over the same filtered, sorted listing, so turning a page keeps the filters. -->
  {#snippet pager()}
    <!-- A pager with nothing to turn is not a control, it is noise: with one page the arrows are
         already disabled, and `< 1 >` above the grid still claims there is more to see. The snippet
         carries the condition itself rather than its two call sites, so the copies cannot disagree. -->
    {#if paged.pageCount > 1}
    <!-- R15: the reader asked for the familiar strip — arrows at the ends and the pages in between —
         instead of two sentences ("previous page", "next page") that made pagination the ugliest part
         of the screen. The numbers come from `pageWindow`, which decides which pages are worth
         showing; this snippet only draws what it decides. -->
    <nav
      class="pager"
      class:right={layout !== "columns-2"}
      class:large={layout === "auto"}
      aria-label={t("library.pagination")}
    >
      <button
        type="button"
        class="step"
        aria-label={t("library.previousPage")}
        disabled={paged.page <= 1}
        onclick={() => turnTo(paged.page - 1)}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor"
          stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M10 3.5 5.5 8l4.5 4.5" />
        </svg>
      </button>

      {#each pageWindow(paged.page, paged.pageCount) as slot, index (index)}
        {#if slot.kind === "gap"}
          <span class="gap" aria-hidden="true">…</span>
        {:else}
          <button
            type="button"
            class:current={slot.page === paged.page}
            aria-current={slot.page === paged.page ? "page" : undefined}
            aria-label={t("library.page", { page: slot.page })}
            onclick={() => turnTo(slot.page)}
          >{slot.page}</button>
        {/if}
      {/each}

      <button
        type="button"
        class="step"
        aria-label={t("library.nextPage")}
        disabled={paged.page >= paged.pageCount}
        onclick={() => turnTo(paged.page + 1)}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor"
          stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M6 3.5 10.5 8 6 12.5" />
        </svg>
      </button>
    </nav>
    {/if}
  {/snippet}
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

  .state {
    margin: 0;
    color: var(--fg-muted);
  }

  .lede {
    margin: -0.35rem 0 0;
    color: var(--fg-muted);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
  }

  .state.error {
    color: var(--danger);
  }

  /* S9: the two opening sections. They are compact on purpose — two blocks, then the library — and the
     band is what keeps them from being two full-width walls stacked on a narrow window. */
  .band {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
    min-width: 0;
  }

  /* L11: from three per row the window has the room the wider board draws, so the work in progress and
     the recent row share one band instead of stacking two more blocks above the grid. */
  .band.wide {
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
    /* S16: the two columns end on one line — the card exactly as tall as the recent rows beside it.
       The row's height is the TALLER column's, and `stretch` hands that height to both; `start` was here
       before, and it let the shorter column end where its own content ended. Written out although it is
       the grid's own default: it is the whole rule, and it is the line the defect lived on. */
    align-items: stretch;
  }

  .continue,
  .recent {
    min-width: 0;
  }

  /* A column is a stack whose last piece takes what its name line leaves, so the card and the recent
     panel are the two boxes that share the line — the board's own composition (`design/library/
     03-library-4.html`: `.col { display: flex; flex-direction: column }`, `.hero { flex: 1 }`, the list
     `flex: 1` as well). It carries no number of rows: three recent works, one, or however many
     `recentWorks` decided to draw, the taller column sets the height and the other follows it. */
  .band.wide .continue,
  .band.wide .recent {
    display: flex;
    flex-direction: column;
  }

  .band.wide .hero,
  .band.wide .recent-list {
    flex: 1;
  }

  /* A stretched card is taller than its own content, so where that content sits is a decision: the cover
     and the text keep the top, and the action sits on the card's baseline instead of floating in the
     middle of the box. Both are wide-only — stacked, there is no row to share, so the card keeps its own
     height with its action beside the text, exactly as before. */
  .band.wide .hero {
    align-items: flex-start;
  }

  .band.wide .resume {
    align-self: flex-end;
  }

  /* The block's name, as an eyebrow: small caps is what tells a reader this line names the section
     below it rather than starting a paragraph. */
  .eyebrow {
    margin: 0;
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    text-transform: uppercase;
    letter-spacing: var(--tracking-wide);
    color: var(--fg);
  }

  .hero {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-2);
    padding: 0.6rem 0.7rem;
    border: 1px solid var(--glass-border);
    border-radius: var(--r-lg);
    background: var(--surface-1);
  }

  .hero-main {
    display: flex;
    flex: 1;
    align-items: flex-start;
    gap: var(--space-3);
    min-width: 0;
  }

  /* The cover's space, reserved the way the grid reserves it: the same 9/11 ratio, so a real cover could
     take this rectangle without moving the text beside it. No text of its own — a fixed-size corner
     cannot hold the catalogue's “no cover yet” sentence, and a stand-in that pretends to be a cover is
     exactly what the grid's placeholder refuses to be.

     The real cover (an `img`) and the stand-in (a `div`) are drawn by this ONE rule, so the arriving
     image occupies exactly the rectangle that was already reserved — the ratio fixes the height from
     the width, and `object-fit` fills it without distortion or overflow. `cover`, not `contain`,
     because the library's cards, the grid's editor and the reader's bar already crop covers the same
     way: one object, one family. */
  .hero-cover {
    flex: none;
    width: 54px;
    aspect-ratio: 9 / 11;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-sm);
    background-color: var(--surface-2);
    object-fit: cover;
  }

  .hero-meta {
    flex: 1;
    min-width: 0;
  }

  /* A long title is clipped rather than allowed to push the page line out of the block, which is what
     keeps the hero one compact rectangle whatever the title's length. */
  .hero-title {
    margin: 0;
    font-size: var(--text-base);
    font-weight: var(--weight-semibold);
    line-height: 1.25;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .hero-author,
  .position {
    margin: 1px 0 0;
    font-size: var(--text-xs);
    color: var(--fg-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .hero-progress {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: 0.4rem;
    font-variant-numeric: tabular-nums;
  }

  /* The bar is the card's own piece at the hero's scale: a neutral track with the reading's colour in
     it (R38), and the number in text beside it so the hue is never the only channel. */
  .track {
    display: block;
    flex: 1;
    min-width: 0;
    height: 4px;
    border-radius: var(--r-full);
    background: var(--surface-3);
    overflow: hidden;
  }

  .fill {
    display: block;
    height: 100%;
    border-radius: inherit;
  }

  .percent {
    flex: none;
    font-size: var(--text-xs);
    color: var(--fg);
  }

  .position {
    font-variant-numeric: tabular-nums;
  }

  /* The one loud control on this screen — white fill, dark text, the reference's own idiom — because
     continuing is the action a library exists to offer. */
  .resume {
    flex: none;
    align-self: center;
    min-height: 2.2rem;
    padding: 0 0.8rem;
    border: 0;
    border-radius: var(--r-full);
    background: var(--fg);
    color: var(--fg-on-loud);
    font: inherit;
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    white-space: nowrap;
    cursor: pointer;
    transition: background var(--fast) var(--ease);
  }

  .resume:hover {
    background: rgba(255, 255, 255, 0.88);
  }

  /* Recientes: compact rows in one panel, with the hairline between them belonging to the list rather
     than to each tile. */
  .recent-list {
    list-style: none;
    margin: var(--space-2) 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    background: var(--surface);
    overflow: hidden;
  }

  .recent-list li + li {
    border-top: 1px solid var(--line);
  }

  .recent-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: 0.35rem 0.5rem;
    border: 0;
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--fast) var(--ease);
  }

  .recent-row:hover {
    background: var(--surface-1);
  }

  .thumb {
    flex: none;
    width: 22px;
    aspect-ratio: 9 / 11;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-xs);
    background-color: var(--surface-2);
    /* The tile's real cover and its stand-in are one rectangle, exactly as the hero's are. */
    object-fit: cover;
  }

  .recent-meta {
    flex: 1;
    min-width: 0;
  }

  .recent-title {
    display: block;
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    line-height: 1.3;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .recent-state {
    flex: none;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 3px;
  }

  .recent-percent {
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }

  .micro {
    width: 34px;
    height: 3px;
    border-radius: var(--r-full);
    background: var(--surface-3);
    overflow: hidden;
  }

  .micro-fill {
    display: block;
    height: 100%;
  }

  /* The controls sit on the canvas rather than in a panel of their own, and they arrange themselves in
     three rows without the markup saying so: the text filter is the whole first row, the author and the
     order share the second, and the count is a line of its own under them. `align-items: flex-end` keeps
     the two selects on the same baseline as the search field above them. */
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--space-2);
  }

  .controls label {
    display: flex;
    flex: 1 1 0;
    min-width: 0;
    flex-direction: column;
    gap: 0.25rem;
    font-size: var(--text-xs);
    color: var(--fg-subtle);
  }

  /* The search label owns its row: a query is a sentence, and half a window is not enough to type one. */
  .controls > label:first-of-type {
    flex: 1 0 100%;
  }

  /* L11: full screen has the width for the three filters side by side, which saves the two extra rows
     the stacked layout costs — the height a maximised listing would rather give to documents. The query
     keeps twice the room of each selector, because it is the one a reader types into. */
  .controls.row {
    flex-wrap: nowrap;
  }

  .controls.row > label:first-of-type {
    flex: 2 1 0;
  }

  /* L17: one control height for the whole application, tall enough to read and to hit. It is a single
     value because the search field and the two selectors are one row of one toolbar. */
  input,
  select {
    height: 2.5rem;
    padding: 0 0.55rem;
    border: 1px solid var(--line-strong);
    border-radius: var(--r-sm);
    background-color: rgba(255, 255, 255, 0.06);
    font: inherit;
    font-size: var(--text-sm);
    color: var(--fg);
    box-sizing: border-box;
    max-width: 100%;
  }

  input::placeholder {
    color: var(--fg-subtle);
  }

  input:focus-visible,
  select:focus-visible {
    outline: none;
    border-color: var(--line-focus);
    box-shadow: 0 0 0 3px rgba(169, 184, 240, 0.16);
  }

  input {
    width: 100%;
    min-width: 0;
  }

  .title-row {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 0.75rem;
  }

  /* A long title wraps instead of pushing the action out of the row. */
  .title-text {
    min-width: 0;
  }

  .suggestions-entry {
    flex: none;
    margin: 0;
    padding: 0.4rem 0.7rem;
    border: 0;
    border-radius: var(--r-sm);
    background: var(--surface-2);
    color: var(--fg);
    font: inherit;
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    cursor: pointer;
    transition: background var(--fast) var(--ease), color var(--fast) var(--ease);
  }

  .suggestions-entry:hover {
    background: var(--brand-mid);
    color: var(--fg-on-loud);
  }

  .pager {
    /* R16: a little air above and below the strip. Without it the page numbers were glued to the
       grid above and to the bottom edge of the screen. */
    margin: 0.4rem 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.15rem;
    font-size: var(--text-sm);
    color: var(--fg-muted);
    font-variant-numeric: tabular-nums;
  }

  /* L11: from three per row the grid fills the window, so the strip follows the content and ends at the
     right edge instead of floating in the middle of a wide screen. */
  .pager.right {
    justify-content: flex-end;
  }

  /* Full screen's controls are read from farther away, so its page numbers and arrows are larger. */
  .pager.large {
    gap: 0.25rem;
    font-size: var(--text-base);
  }

  .pager.large button {
    min-width: 2.4rem;
    height: 2.4rem;
    padding: 0 0.5rem;
    font-size: var(--text-sm);
  }

  .pager.large .gap {
    min-width: 1.4rem;
  }

  /* A page number is a quiet button until it is the page you are on; the current one is a filled
     pill, which is the only thing in the strip that carries weight. */
  .pager button {
    min-width: 1.9rem;
    height: 1.9rem;
    padding: 0 0.4rem;
    border: 1px solid transparent;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--fg-muted);
    font: inherit;
    font-size: var(--text-xs);
    cursor: pointer;
    transition: background var(--fast) var(--ease), color var(--fast) var(--ease);
  }

  .pager button:hover:not(:disabled) {
    background: var(--surface-2);
    color: var(--fg);
  }

  .pager button.current {
    background: var(--brand-mid);
    color: var(--fg-on-loud);
    font-weight: var(--weight-semibold);
    box-shadow: 0 0 16px rgba(196, 122, 168, 0.22);
  }

  .pager button.step {
    color: var(--fg-subtle);
  }

  .pager .gap {
    min-width: 1.1rem;
    text-align: center;
    color: var(--fg-subtle);
  }

  .pager button:disabled {
    color: var(--fg-subtle);
    opacity: 0.45;
    cursor: default;
  }
</style>
