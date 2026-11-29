import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import HomeScreen from "./HomeScreen.svelte";
import { translate } from "../lib/i18n";
import { homeCategories, type FailureReason, type LibraryEntry } from "../lib/library";
import { categoryTitle } from "../lib/screens";
import { windowLayouts, type WindowLayout } from "../lib/window";

const english = translate("en");

/**
 * The tile width each Inicio board measures (T12, S13), layout by layout.
 *
 * These are the boards' own numbers, copied from `design/inicio/`, and that is the point of pinning
 * them here: the tiles are deliberately SMALLER than Biblioteca's cards, because a strip lives inside
 * a panel and needs air on both sides. Full screen measures its tile against the board's seven-column
 * cadence instead — the 65.4 rem column, minus the panel's two side paddings and six gaps, over seven.
 */
const boardTile: Record<WindowLayout, string> = {
  "columns-2": "7.75rem",
  "columns-3": "8.5rem",
  "columns-4": "8.75rem",
  auto: "calc((65.4rem - 2 * 0.75rem - 6 * 0.6rem) / 7)",
};

/**
 * The air between a panel's head row and what it heads (S15), taken from the boards' own rhythm.
 *
 * The window boards join the row to its strip at 8 px and separate two panels at 14 px; the owner
 * asked for more air inside the panel, so the join becomes the 12 px those boards use for the head
 * row and their side padding — still less than the 14 px between panels, which keeps a section one
 * block. Full screen is the compressed board: its own 8 px join is the smallest measure any board
 * gives this edge, and it is still almost three times the 0.18 rem the app drew before.
 */
const boardHeadGap: Record<WindowLayout, string> = {
  "columns-2": "0.75rem",
  "columns-3": "0.75rem",
  "columns-4": "0.75rem",
  auto: "0.5rem",
};

/** The panel's two inline measures, in the order the component declares them. */
function panelStyle(layout: WindowLayout): string {
  return `--tile: ${boardTile[layout]}; --head-gap: ${boardHeadGap[layout]}`;
}

function homeProps(
  overrides: {
    entries?: LibraryEntry[];
    inFlight?: boolean;
    layout?: WindowLayout;
    error?: FailureReason | null;
  } = {},
) {
  return {
    entries: [] as LibraryEntry[],
    inFlight: false,
    error: null as FailureReason | null,
    locale: "en",
    layout: "columns-2" as WindowLayout,
    t: english,
    onOpenFolder: () => {},
    onOpenDocument: () => {},
    onOpenCategory: () => {},
    onNavigate: () => {},
    ...overrides,
  };
}

/** A document with no reading record: the state that makes Inicio's carousels empty. */
function entry(overrides: Partial<LibraryEntry> = {}): LibraryEntry {
  return withProgress(overrides, null);
}

/** The same document WITH a recorded reading, which is what puts a card in a carousel. */
function read(overrides: Partial<LibraryEntry> = {}): LibraryEntry {
  return withProgress(overrides, {
    page: 0,
    total: 10,
    source: "native",
    confidence: "exact",
    recordedAt: null,
    readAt: null,
  });
}

function withProgress(
  overrides: Partial<LibraryEntry>,
  progress: LibraryEntry["progress"],
): LibraryEntry {
  return {
    id: 1,
    path: "/library/a.pdf",
    title: "A",
    userTitle: null,
    authors: [],
    readerAuthors: [],
    pages: 10,
    progress,
    ...overrides,
  };
}

/**
 * R2 and R4 (B1–B4). The carousel decisions are pure and tested in `library.test.ts`; what this pins
 * is the screen itself — that nothing explanatory is left in the header, that all three categories
 * are present with their definitions, that an empty carousel says so, and that each one carries the
 * button that opens its full list.
 */
describe("Inicio", () => {
  it("keeps its header to what names the screen, and nothing else (R2)", () => {

    // A library that already shows something, because an EMPTY one now legitimately carries a first-run
    // note under the heading (R34) — and R2's rule is about the header itself: the heading names the
    // screen and no prose is added to it. Everything before the first carousel is that header.
    const { body } = render(HomeScreen, { props: homeProps({ entries: [read()] }) });
    const header = body.slice(body.indexOf("<h1"), body.indexOf('class="carousel'));
    expect(header).toContain(">Home<");
    expect(header).not.toContain("<p");
  });

  it("shows all three carousels, and no definition under their headings (B1, L70)", () => {
    // The user asked for the definition sentences to go: a heading that already says "En curso" or
    // "Terminados" does not need a line explaining the words, and three of them read like a manual.
    // The guard is the absence itself, so the sentences cannot quietly come back.
    const { body } = render(HomeScreen, { props: homeProps() });

    for (const category of homeCategories) {
      expect(body).toContain(categoryTitle(category, english));
    }
    expect(body).not.toContain('class="definition');
    expect(body).not.toContain("Documents whose recorded position");
    expect(body).not.toContain("Documentos cuya posición registrada");
  });

  it("explains an empty first run, and offers the one action that fills it (R34)", () => {
    // Nothing has been found yet. The person has just installed this, lands on Inicio, and sees three
    // empty carousels: the missing fact is a folder being watched, and that is what the note says.
    const { body } = render(HomeScreen, { props: homeProps() });

    expect(body).toContain(english("home.firstRun.emptyLibrary.title"));
    expect(body).toContain(english("home.firstRun.emptyLibrary.body"));
    expect(body).toContain(english("home.firstRun.emptyLibrary.action"));
    // And NOT the other reason: two sentences for one state would be the screen guessing at a cause.
    expect(body).not.toContain(english("home.firstRun.noRecords.title"));
  });

  it("shows the loader, not the empty note, while a reload is in flight (L47)", () => {
    // The defect the user found: after removing and re-adding a watched folder the listing is
    // momentarily empty while the scan runs, and the screen rendered its empty state — the note that
    // says there is no watched folder at all. Nothing is missing; the work is in progress. An empty
    // listing may only be presented AS empty while nothing is in flight.
    const { body } = render(HomeScreen, { props: homeProps({ entries: [], inFlight: true }) });

    expect(body).toContain(english("library.loading"));
    expect(body).not.toContain(english("home.firstRun.emptyLibrary.title"));
    expect(body).not.toContain(english("home.firstRun.emptyLibrary.body"));
    // The three carousels would each say they are empty, which is the same false sentence.
    expect(body).not.toContain(english("home.categoryEmpty"));
  });

  it("never covers a listing that already has content with a loader (L47)", () => {
    // The fifteen-second re-read and a scan of a second folder both run while documents are already
    // on screen. Content wins over the loader: no spinner, no flash, no empty grid.
    const { body } = render(HomeScreen, { props: homeProps({ entries: [read()], inFlight: true }) });

    expect(body).not.toContain(english("library.loading"));
    expect(body).toMatch(/<article/g);
  });

  it("names the OTHER reason an empty Inicio can have: documents and no reading recorded (R34)", () => {
    // This is the state the user actually found themselves in, and the one that made them doubt the
    // carousels worked at all: the documents are there, and nothing has ever recorded a reading, because
    // this application never opens a document by itself — it observes reading done elsewhere.
    const { body } = render(HomeScreen, { props: homeProps({ entries: [entry()] }) });

    expect(body).toContain(english("home.firstRun.noRecords.title"));
    expect(body).toContain(english("home.firstRun.noRecords.body"));
    expect(body).toContain(english("home.firstRun.noRecords.action"));
    expect(body).not.toContain(english("home.firstRun.emptyLibrary.title"));
  });

  it("says nothing about a first run once a carousel has something in it (R34)", () => {
    // The note belongs to an empty screen only. Leaving it on a screen that already shows a document
    // would be the application explaining itself to somebody who is using it.
    const { body } = render(HomeScreen, { props: homeProps({ entries: [read()] }) });

    expect(body).not.toContain(english("home.firstRun.emptyLibrary.title"));
    expect(body).not.toContain(english("home.firstRun.noRecords.title"));
  });

  it("gives an empty carousel the card's cover shape without reserving its text block (B1)", () => {
    // One in-progress document fills the first carousel, so this render holds a real card and the two
    // empty slots at once — which is what makes the shapes directly comparable.
    const entry: LibraryEntry = {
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
    };
    const { body } = render(HomeScreen, { props: homeProps({ entries: [entry] }) });

    // A real card is drawn once and the other two carousels state they are empty...
    expect(body.match(/<article/g)).toHaveLength(1);
    expect(body.split(english("home.categoryEmpty")).length - 1).toBe(homeCategories.length - 1);

    const styleOfClass = (name: string): string | null => {
      for (const tag of body.match(/<[^>]*>/g) ?? []) {
        const classes = tag.match(/class="([^"]*)"/)?.[1]?.split(/\s+/) ?? [];
        if (classes.includes(name)) {
          return tag.match(/style="([^"]*)"/)?.[1] ?? null;
        }
      }
      return null;
    };

    // ...and each empty slot carries the card's cover shape, not a second design. The text block below
    // is deliberately NOT reserved at a fixed height: reserving it was what made the card look
    // stretched and left the message floating in the emptiness it created, so an empty carousel is
    // now shorter than one holding cards (L31).
    expect(body.split('class="empty-cover').length - 1).toBe(homeCategories.length - 1);
    expect(styleOfClass("empty-cover")).toBe(styleOfClass("cover"));
    expect(styleOfClass("empty-cover")).toBe("aspect-ratio: 9 / 11");
    expect(styleOfClass("empty-body")).toBe(styleOfClass("body"));
    expect(styleOfClass("empty-body")).toBeNull();
    // The tile width is one value, declared on each panel and read by both the real card's strip and
    // the empty slot — which is what keeps three empty categories lined up (S13).
    expect(body.split(`style="${panelStyle("columns-2")}"`).length - 1).toBe(
      homeCategories.length,
    );
  });

  it("draws every category as a panel of its own, at every layout the window can take (S13)", () => {
    // The owner's report: *"falta colocar bien el contenedor de cada seccion y la UI correcta"*. A
    // heading floating on the page is not the board: each category is one surface with its own border,
    // radius, padding and tile, and the four boards measure four of them. What the render can prove is
    // that the panel exists once per category at each layout and that it carries that layout's tile.
    for (const layout of windowLayouts) {
      const { body } = render(HomeScreen, { props: homeProps({ entries: [read()], layout }) });

      const panels = body.match(/<section class="carousel[^"]*"/g) ?? [];
      expect(panels, layout).toHaveLength(homeCategories.length);

      // ONE tile value, declared once per panel: the strip inherits it and the empty slot reads it.
      expect(
        body.split(`style="${panelStyle(layout)}"`).length - 1,
        layout,
      ).toBe(homeCategories.length);
      // And no second, hardcoded size is left anywhere on the screen.
      expect(body, layout).not.toContain("13rem");
    }
  });

  it("measures the panel in three variants: the narrow window, the wide windows and full screen (S13)", () => {
    // The boards draw three paddings and two between-panel gaps, not four of each: 430 gives the strip
    // 11 px of side padding and lets the heading's row wrap, 634 and 838 give it 12 px on one row, and
    // full screen trades padding for the height three panels need in 1080 px. The modifier is what
    // states that in the panel's own rule.
    const panelClasses = (layout: WindowLayout): string[][] => {
      const { body } = render(HomeScreen, { props: homeProps({ entries: [read()], layout }) });
      return [...body.matchAll(/<section class="carousel([^"]*)"/g)].map((match) => [
        "carousel",
        ...match[1].split(/\s+/).filter((name) => name !== "" && !name.startsWith("svelte-")),
      ]);
    };

    expect(panelClasses("columns-2")).toEqual(
      Array.from({ length: homeCategories.length }, () => ["carousel", "narrow"]),
    );
    expect(panelClasses("columns-3")).toEqual(
      Array.from({ length: homeCategories.length }, () => ["carousel"]),
    );
    expect(panelClasses("columns-4")).toEqual(
      Array.from({ length: homeCategories.length }, () => ["carousel"]),
    );
    expect(panelClasses("auto")).toEqual(
      Array.from({ length: homeCategories.length }, () => ["carousel", "full"]),
    );
  });

  it("draws the way to a full list as the board's pill, not as a bare word (S13)", () => {
    // The board's correction of the previous screen: the control is a compact pill with the arrow, so
    // it reads as touchable without competing with the heading for the same glance. The catalogue's
    // own string stays inside it — the pill is a container, not new copy.
    const { body } = render(HomeScreen, { props: homeProps({ entries: [read()] }) });

    const pills = body.match(/<button[^>]*class="more[^"]*"[^>]*>[\s\S]*?<\/button>/g) ?? [];
    expect(pills).toHaveLength(homeCategories.length);

    for (const [index, category] of homeCategories.entries()) {
      expect(pills[index]).toContain(english("home.openCategory"));
      expect(pills[index]).toContain(
        english("home.openCategoryLabel", { category: categoryTitle(category, english) }),
      );
      // The arrow is the board's, and it is the one gesture on the control.
      expect(pills[index]).toContain("<svg");
    }
  });

  it("draws the way to a full list as a control with a label and an arrow (S15)", () => {
    // S15's change of shape: the pill stops being one loose run of text and becomes a control with
    // two boxes — the catalogue's words and the arrow — so the component can give the target a weight
    // and a hit area of its own. The words and the accessible name do not change (S3).
    const { body } = render(HomeScreen, { props: homeProps({ entries: [read()] }) });

    const pills = body.match(/<button[^>]*class="more[^"]*"[^>]*>[\s\S]*?<\/button>/g) ?? [];
    expect(pills).toHaveLength(homeCategories.length);

    for (const [index, category] of homeCategories.entries()) {
      expect(pills[index], category).toMatch(
        new RegExp(`<span class="more-label[^"]*">${english("home.openCategory")}</span>`),
      );
      expect(pills[index], category).toMatch(/<svg class="more-arrow[^"]*"/);
      // The accessible name is still the category's, not the control's shape.
      expect(pills[index], category).toContain(
        english("home.openCategoryLabel", { category: categoryTitle(category, english) }),
      );
    }
  });

  it("gives the head row air before its strip, with the boards' own rhythm at every layout (S15)", () => {
    // The owner: *"Agrega mas separacion entre los elementos del carrusel y la parte superior"*. The
    // value is declared inline beside `--tile` so the render can pin it at each layout, and it is the
    // panel's single gap: a strip and an empty slot are both separated from the head by the same
    // measure, so an empty section does not fall back to the tight join.
    for (const layout of windowLayouts) {
      const filled = render(HomeScreen, { props: homeProps({ entries: [read()], layout }) }).body;
      expect(
        filled.split(`--head-gap: ${boardHeadGap[layout]}`).length - 1,
        layout,
      ).toBe(homeCategories.length);

      const empty = render(HomeScreen, { props: homeProps({ entries: [], layout }) }).body;
      expect(
        empty.split(`--head-gap: ${boardHeadGap[layout]}`).length - 1,
        layout,
      ).toBe(homeCategories.length);
      // And the empty slot is still what follows the head, not a second layout that could take its
      // own gap.
      expect((empty.match(/class="empty(?:[\s"]|$)/g) ?? []).length, layout).toBe(
        homeCategories.length,
      );
    }
  });

  it("puts a full-list button at the top of every carousel (B2)", () => {
    const { body } = render(HomeScreen, { props: homeProps() });

    expect(body.split(english("home.openCategory")).length - 1).toBe(homeCategories.length);
    for (const category of homeCategories) {
      expect(body).toContain(
        english("home.openCategoryLabel", { category: categoryTitle(category, english) }),
      );
    }
  });

  it("lays a carousel out as a sideways-scrolling strip (B1)", () => {
    const entry: LibraryEntry = {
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
    };

    const { body } = render(HomeScreen, { props: homeProps({ entries: [entry] }) });

    expect(body).toMatch(/class="grid [^"]*strip"/);
  });
});


/**
 * S1/S2 of `odd/tasks/error-phrases.md`: the listing's failure comes from the code the store
 * classified, and the raw reason the desktop kept is for the log — never for this sentence.
 */
describe("the listing's failure speaks the catalogue", () => {
  it("translates the cause by code, and never shows the raw reason", () => {
    const { body } = render(HomeScreen, {
      props: homeProps({
        error: { reason: "storage error: database is locked", reasonCode: "store-locked" },
      }),
    });

    expect(body).toContain(
      english("library.error", { message: english("error.store-locked") }),
    );
    expect(body).not.toContain("database is locked");
  });

  it("says the unknown sentence when the failure carries no code", () => {
    const { body } = render(HomeScreen, {
      props: homeProps({
        error: { reason: "storage error: disk I/O error" },
      }),
    });

    expect(body).toContain(
      english("library.error", { message: english("error.unknown") }),
    );
    expect(body).not.toContain("disk I/O error");
  });
});
