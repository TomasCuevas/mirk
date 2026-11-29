import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import LibraryScreen from "./LibraryScreen.svelte";
import { translate } from "../lib/i18n";
import type { FailureReason, LibraryEntry } from "../lib/library";
import type { WindowLayout } from "../lib/window";

const english = translate("en");

function libraryProps(
  overrides: {
    entries?: LibraryEntry[];
    inFlight?: boolean;
    layout?: WindowLayout;
    suggestionsCount?: number | null;
    error?: FailureReason | null;
  } = {},
) {
  return {
    entries: [] as LibraryEntry[],
    layout: "columns-2" as WindowLayout,
    inFlight: false,
    error: null as FailureReason | null,
    locale: "en",
    t: english,
    onOpenFolder: () => {},
    onOpenDocument: () => {},
    onResetScroll: () => {},
    suggestionsCount: null as number | null,
    onOpenSuggestions: () => {},
    ...overrides,
  };
}

/**
 * S8 of `odd/tasks/suggestions-screen.md`: the queue is reached from Biblioteca, and the access carries
 * how much is waiting. Three states, three sentences — `null` is "the queue has not answered yet", and
 * telling the reader there is nothing to review before the answer arrives is claiming something the
 * screen does not know.
 */
describe("the way to the suggestions queue (S8)", () => {
  it("claims nothing while the queue has not answered", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ suggestionsCount: null }) });

    expect(body).toContain(english("library.suggestions"));
    expect(body).not.toContain(english("library.suggestionsNone"));
  });

  it("says there is nothing to review when the queue is empty", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ suggestionsCount: 0 }) });

    expect(body).toContain(english("library.suggestionsNone"));
  });

  it("carries the count when there is something to decide, as a real button", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ suggestionsCount: 3 }) });

    expect(body).toContain(english("library.suggestionsPending", { count: 3 }));
    // A button, so the keyboard reaches the same action the pointer does.
    expect(body).toMatch(/<button[^>]*class="suggestions-entry\b/);
  });

  // L10, the reader's report: "No me gusta que ocupe toda una fila el solo". The screen is a flex column,
  // so a bare button stretches to the full width; inside the title row it keeps its own size. This is a
  // structural assertion on purpose — the defect WAS structural, and no text change could have shown it.
  it("keeps the action inside the title row, never on a row of its own", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ suggestionsCount: 2 }) });

    expect(body).toMatch(/class="title-row[\s\S]*suggestions-entry/);
    // The heading and the count stay in the same row, on the other side of the action.
    expect(body).toMatch(/class="title-text[\s\S]*<h1/);
  });
});

/** One document with a recorded reading, which is what puts a card in the grid. */
function entry(overrides: Partial<LibraryEntry> = {}): LibraryEntry {
  return {
    id: 1,
    path: "/library/a.pdf",
    title: "A",
    userTitle: null,
    authors: [],
    readerAuthors: [],
    pages: 10,
    progress: {
      page: 0,
      total: 10,
      source: "native",
      confidence: "exact",
      recordedAt: null,
      readAt: null,
    },
    ...overrides,
  };
}

/**
 * Biblioteca, and the proof that the folder-action outcome chain is gone rather than half-removed.
 *
 * The screen used to take a `folderStatus` prop and thread it into the grid on behalf of the card —
 * whose two sentences that rendered the outcome had already been removed at the user's request (L27,
 * L30). The prop is gone with the chain now, so rendering this screen with no `folderStatus` among its
 * props is what says the removal is complete: a required prop left unsupplied would start out
 * `undefined`, the grid forward would be the only consumer, and this render is the one thing that
 * would not draw. The screen's own decisions (empty vs loading vs content) are pinned in
 * `library.test.ts`; what is pinned here is that the screen still draws at all without the chain.
 */
describe("Biblioteca without the folder-action outcome", () => {
  it("renders its heading and empty state with no folder status prop", () => {
    const { body } = render(LibraryScreen, { props: libraryProps() });

    expect(body).toContain(english("library.heading"));
    expect(body).toContain(english("library.empty"));
  });

  it("renders a card and the controls when the listing has documents", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ entries: [entry()] }) });

    // A real card, drawn through the shared grid, with no status passed down to it.
    expect(body).toMatch(/<article/g);
    expect(body).toContain(english("library.countAll", { total: 1 }));
  });

  it("shows the loader, not the empty sentence, while work is in flight (L47)", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ entries: [], inFlight: true }) });

    expect(body).toContain(english("library.loading"));
    expect(body).not.toContain(english("library.empty"));
  });
});

/**
 * S1 (R39): the screen gains an author selector beside the text filter and the sort.
 *
 * The render is server-side, so this cannot choose an author — the choices are pinned in
 * `library.test.ts`, and the act of choosing in `LibraryScreen.dom.test.ts`. What is drawn here is the
 * control itself: its label, an "all" entry, and one entry per author the cards show. Rendering it is
 * the only thing that says the selector was added to the screen at all rather than only to the module
 * behind it, and it is also what fails if the third control ever replaces one of the other two — the
 * text box's placeholder and the sort's labels are asserted beside it.
 */
describe("Biblioteca's author selector (R39)", () => {
  const entries = [
    entry({ id: 1, title: "Cosmos", authors: ["Carl Sagan"] }),
    entry({ id: 2, title: "Ficciones", authors: ["Jorge Luis Borges"] }),
  ];

  it("draws the selector with the authors the cards show and an 'all' entry", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ entries }) });

    expect(body).toContain(english("library.authorLabel"));
    expect(body).toContain(english("library.authorAll"));
    // S1: "all" is what it starts on, and the render says so by selecting that option.
    expect(body).toContain(`<option value="" selected="">${english("library.authorAll")}</option>`);
    expect(body).toContain('value="Carl Sagan"');
    expect(body).toContain('value="Jorge Luis Borges"');
  });

  it("keeps the text filter and the sort beside it, so the three compose", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ entries }) });

    expect(body).toContain(english("library.filterLabel"));
    expect(body).toContain(english("library.sortLabel"));
    expect(body).toContain('type="search"');
  });

  it("offers no author when no card has one, and still offers 'all'", () => {
    const { body } = render(LibraryScreen, {
      props: libraryProps({ entries: [entry({ id: 3, authors: [] })] }),
    });

    expect(body).toContain(english("library.authorAll"));
    expect(body.match(/<option/g)?.length).toBe(4); // three sorts and the one "all"
    // A shelf where no card has an author is the boundary that would empty the selector if the
    // "all" entry were not drawn unconditionally.
    expect(body).toContain('value=""');
  });
});

/** `count` documents with distinct ids, which is what a page is cut from. */
function entries(count: number): LibraryEntry[] {
  return Array.from({ length: count }, (_, index) =>
    entry({ id: index + 1, path: `/library/${index}.pdf`, title: `Document ${index}` }),
  );
}

/**
 * L11. The listing's controls and pages follow the window's layout: how many documents a page holds, how
 * the pager is aligned and, in full screen, how large it is and whether the filters share one row.
 */
describe("Biblioteca follows the window layout", () => {
  function drawn(entriesOnScreen: number, layout: WindowLayout): number {
    const { body } = render(LibraryScreen, {
      props: libraryProps({ entries: entries(entriesOnScreen), layout }),
    });
    return (body.match(/<article/g) ?? []).length;
  }

  it("cuts a page at the size the row needs", () => {
    expect(drawn(14, "columns-2")).toBe(10);
    expect(drawn(14, "columns-3")).toBe(12);
    expect(drawn(14, "columns-4")).toBe(12);
    expect(drawn(20, "auto")).toBe(14);
  });

  it("aligns the pager to the right from three per row", () => {
    for (const layout of ["columns-2", "columns-3", "columns-4", "auto"] as const) {
      const { body } = render(LibraryScreen, {
        props: libraryProps({ entries: entries(20), layout }),
      });
      const right = /<nav[^>]*class="pager[^"]*right/.test(body);
      expect(right, layout).toBe(layout !== "columns-2");
    }
  });

  it("draws a larger pager only in full screen", () => {
    for (const layout of ["columns-2", "columns-3", "columns-4", "auto"] as const) {
      const { body } = render(LibraryScreen, {
        props: libraryProps({ entries: entries(20), layout }),
      });
      const large = /<nav[^>]*class="pager[^"]*large/.test(body);
      expect(large, layout).toBe(layout === "auto");
    }
  });

  it("puts the three filters on one row only in full screen", () => {
    for (const layout of ["columns-2", "columns-3", "columns-4", "auto"] as const) {
      const { body } = render(LibraryScreen, {
        props: libraryProps({ entries: entries(3), layout }),
      });
      const single = /<div[^>]*class="controls[^"]*row/.test(body);
      expect(single, layout).toBe(layout === "auto");
    }
  });
});

/**
 * S9 of `odd/tasks/ui-0.3.0.md`: the two sections the approved board draws above the grid.
 *
 * The owner's words were *"Falto agregarle la seccion continuar viendo y las obras recientes"*, and the
 * board (`design/library/01-library-2.html`) puts them above the whole library — the work in progress
 * with one way to continue, then a short row of what was opened, then the grid with its filters and its
 * pager untouched. The selections themselves are pinned in `library.test.ts`; what is pinned here is
 * that the screen draws what they decide, in that order, in the catalogue's words.
 */
describe("Biblioteca's opening sections (S9)", () => {
  const now = 1_700_000_000;

  /** A document with a recorded reading: the field these sections are selected from. */
  function read(
    id: number,
    title: string,
    page: number,
    total: number | null,
    readAt: number | null,
    overrides: Partial<LibraryEntry> = {},
  ): LibraryEntry {
    return entry({
      id,
      path: `/library/${id}.pdf`,
      title,
      progress: {
        page,
        total,
        source: "native",
        confidence: "exact",
        recordedAt: null,
        readAt,
      },
      ...overrides,
    });
  }

  const current = read(1, "Rayuela", 255, 624, now - 60, { authors: ["Julio Cortázar"] });
  const older = read(2, "Ficciones", 61, 100, now - 900, { authors: ["Jorge Luis Borges"] });
  const finished = read(3, "El Aleph", 79, 80, now - 10);

  /** Where the section's heading starts, or -1 when the screen does not draw it. */
  function headingAt(body: string, heading: string): number {
    return body.indexOf(`>${heading}</h2>`);
  }

  it("draws the work in progress above the grid: title, author, page and percentage", () => {
    const { body } = render(LibraryScreen, {
      props: libraryProps({ entries: [current, older, finished] }),
    });

    expect(headingAt(body, english("library.continue"))).toBeGreaterThan(-1);
    expect(body).toContain("Rayuela");
    expect(body).toContain(english("library.author", { author: "Julio Cortázar" }));
    // 256 of 624 read: the position sentence and the percentage are both catalogued and both stated.
    expect(body).toContain(english("library.pagePosition", { page: 256, pages: 624 }));
    expect(body).toContain(english("card.progressPercent", { percent: 41 }));
    // Its ONE way to continue, in the board's words for the action.
    expect(body).toContain(english("library.continueResume"));
  });

  it("labels each section as a region, and names the document in its continue action", () => {
    const { body } = render(LibraryScreen, { props: libraryProps({ entries: [current, older] }) });

    // Each section points at its own heading, which is what makes it a region a reader can jump to.
    expect(body).toMatch(
      new RegExp(`<section[^>]*aria-labelledby="[^"]+"[\\s\\S]*?<h2[^>]*id="([^"]+)"`),
    );
    // The action says which document it resumes: on a screen full of titles, "Keep reading" alone
    // names nothing.
    const resume = /<button[^>]*aria-label="([^"]*Keep reading[^"]*)"/.exec(body);
    expect(resume?.[1]).toContain("Rayuela");
  });

  it("puts the two sections above the grid and leaves the grid's own controls alone", () => {
    const { body } = render(LibraryScreen, {
      props: libraryProps({ entries: [current, older, finished] }),
    });

    const continueAt = headingAt(body, english("library.continue"));
    const recentAt = headingAt(body, english("library.recent"));
    const gridAt = body.indexOf("<article");

    expect(continueAt).toBeGreaterThan(-1);
    expect(recentAt).toBeGreaterThan(continueAt);
    expect(gridAt).toBeGreaterThan(recentAt);
    // The filters still belong to the whole library and sit above the sections, as the board draws
    // them.
    expect(body.indexOf(english("library.sortLabel"))).toBeLessThan(continueAt);
  });

  it("draws no continue block when nothing is in progress, and no empty box either", () => {
    // Nothing read yet: this file's `entry` helper carries a recorded position by default, so the
    // absence of a reading has to be stated. There is no work to continue.
    const none = render(LibraryScreen, {
      props: libraryProps({ entries: [entry({ id: 9, progress: null })] }),
    });
    expect(headingAt(none.body, english("library.continue"))).toBe(-1);

    // And one document read to the end is not a work in progress either, so the block stays away while
    // the recent row still names it.
    const done = render(LibraryScreen, { props: libraryProps({ entries: [finished] }) });
    expect(headingAt(done.body, english("library.continue"))).toBe(-1);
    expect(headingAt(done.body, english("library.recent"))).toBeGreaterThan(-1);
  });

  it("draws no recent row when nothing has been opened, and no empty row either", () => {
    const { body } = render(LibraryScreen, {
      props: libraryProps({
        entries: [entry({ id: 9, title: "Nunca abierto", progress: null })],
      }),
    });

    expect(headingAt(body, english("library.recent"))).toBe(-1);
    expect(headingAt(body, english("library.continue"))).toBe(-1);
    // Neither section has anything to say, so the band is not drawn around two absences.
    expect(body).not.toMatch(/class="band[ "]/);
    // The library itself is still drawn: the sections are an opening, not a replacement.
    expect(body).toContain("Nunca abierto");
  });

  it("draws the recent works as compact actions that name their document", () => {
    const { body } = render(LibraryScreen, {
      props: libraryProps({ entries: [current, older, finished] }),
    });

    // Scoped to the row: the grid below draws the same works, so an unscoped assertion would pass on
    // the cards and say nothing about this section.
    const row = /<section class="recent[\s\S]*?<\/section>/.exec(body)?.[0] ?? "";

    // Most recent first, and the work in progress is not repeated in the row below itself.
    expect(row.indexOf("El Aleph")).toBeGreaterThan(-1);
    expect(row.indexOf("El Aleph")).toBeLessThan(row.indexOf("Ficciones"));
    expect(row).not.toContain("Rayuela");
    // The accessible name is the one a card's open action uses, and the number is the card's own.
    expect(row).toContain(english("card.openDocument", { title: "El Aleph" }));
    expect(body).toContain(english("card.progressPercent", { percent: 100 }));
  });

  it("puts the sections side by side once the window has the room", () => {
    const drawn = (layout: WindowLayout): string =>
      render(LibraryScreen, { props: libraryProps({ entries: [current, older], layout }) }).body;

    // L11: two columns is the narrow window, where a stack is the only honest layout; from three per
    // row there is room for the band the wider board draws.
    expect(drawn("columns-2")).toMatch(/class="band[^" ]*[ "]/);
    expect(drawn("columns-2")).not.toMatch(/class="band[^"]*wide/);
    for (const layout of ["columns-3", "columns-4", "auto"] as const) {
      expect(drawn(layout), layout).toMatch(/class="band[^"]*wide/);
    }
  });

  // S16 of `odd/tasks/ui-0.3.0.md`: the two columns end on one line, and the height they share is the
  // band's own — a grid row handed to its two items. That only reaches the card if the sections ARE
  // those items: a wrapper element between them would be the thing that stretches, while the card
  // inside it kept its own height again, which is the report this fixes.
  it("draws the band's two columns as its own children, so one height can reach both", () => {
    const { body } = render(LibraryScreen, {
      props: libraryProps({ entries: [current, older], layout: "columns-3" }),
    });

    const bandAt = body.indexOf('class="band');
    expect(bandAt).toBeGreaterThan(-1);
    // From the band's opening tag to its first child: the section itself, with nothing around it. (The
    // class list carries Svelte's scoping class after the component's own name.)
    const inside = body
      .slice(body.indexOf(">", bandAt) + 1)
      .replace(/<!--[\s\S]*?-->/g, "");
    expect(inside).toMatch(/^\s*<section[^>]*class="continue[ "]/);
  });

  // S12: the two sections reserve the cover's rectangle, and a server render draws no cover at all —
  // the command is asked on mount, which a server render never runs. Filling that rectangle here would
  // mean claiming an answer nobody received, so the placeholder is what one render honestly produces.
  it("reserves the covers' space without drawing one before the application answers", () => {    const { body } = render(LibraryScreen, {
      props: libraryProps({ entries: [current, older, finished] }),
    });

    // The work in progress keeps its one rectangle, hidden from assistive technology because the title
    // beside it already names the work…
    expect(body).toMatch(/<div class="hero-cover[^"]*"[^>]*aria-hidden="true"><\/div>/);
    // …and the recent row keeps one per tile: `finished` and `older`, most recent first.
    expect(body.match(/<span class="thumb[^"]*"/g)).toHaveLength(2);
    // Not one image anywhere on the screen: the grid's cards are placeholders too until they ask.
    expect(body).not.toContain("<img");
  });
});


/**
 * S1/S2 of `odd/tasks/error-phrases.md`: the listing's failure comes from the code the store
 * classified, and the raw reason the desktop kept is for the log — never for this sentence.
 */
describe("the listing's failure speaks the catalogue", () => {
  it("translates the cause by code, and never shows the raw reason", () => {
    const { body } = render(LibraryScreen, {
      props: libraryProps({
        error: { reason: "storage error: database is locked", reasonCode: "store-locked" },
      }),
    });

    expect(body).toContain(
      english("library.error", { message: english("error.store-locked") }),
    );
    expect(body).not.toContain("database is locked");
  });

  it("says the unknown sentence when the failure carries no code", () => {
    const { body } = render(LibraryScreen, {
      props: libraryProps({
        error: { reason: "storage error: disk I/O error" },
      }),
    });

    expect(body).toContain(
      english("library.error", { message: english("error.unknown") }),
    );
    expect(body).not.toContain("disk I/O error");
  });
});
