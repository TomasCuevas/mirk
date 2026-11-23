import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import LibraryScreen from "./LibraryScreen.svelte";
// @ts-expect-error the component's own source text, which carries the stylesheet it ships with
import screenSource from "./LibraryScreen.svelte?raw";
import { translate } from "../lib/i18n";
import type { LibraryEntry } from "../lib/library";
import { libraryPageSize, type WindowLayout } from "../lib/window";

/**
 * The component's own stylesheet, installed where the cascade can see it.
 *
 * The Svelte plugin emits a component's CSS as a separate module and this project's test setup stubs CSS
 * modules, so there is no stylesheet behind `getComputedStyle` in a `.dom.test.ts`: a geometry assertion
 * would read the inherited value and pass over a screen drawn wrong. The stylesheet the webview loads is
 * the one in the component file, so installing exactly that text makes the cascade answer here the way it
 * does in the application.
 */
function installStyles(source: string): void {
  const block = /<style>([\s\S]*?)<\/style>/.exec(source);
  if (block === null) {
    throw new Error("the component's styles live in its <style> block");
  }
  const sheet = window.document.createElement("style");
  sheet.textContent = block[1];
  window.document.head.append(sheet);
}

installStyles(screenSource);

/**
 * The IPC surface, replaced so a test can answer the cover command per document.
 *
 * The sections ask for a cover through the very call a grid card makes (S12), and the cards below them
 * ask too, so this fake has to serve both: answering `null` for everything is the library with no
 * covers at all, which is what every other test in this file renders.
 */
const ipc = vi.hoisted(() => ({
  invoke: vi.fn(async (_command: string, _args?: unknown): Promise<unknown> => null),
}));

vi.mock("../lib/tauri", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/tauri")>();
  return { ...actual, invoke: ipc.invoke };
});

/**
 * Choosing an author, in a simulated browser (R39, S1 and S3).
 *
 * Every other test of this screen renders it server-side, which produces the HTML and runs nothing: it
 * can see that the selector was drawn, never that choosing an author does anything. The one link
 * nobody could fail — the change that has to reach the listing — would stay unchecked, and a future
 * edit could drop the handler, or wire it to the sort, with the whole suite green. This file closes
 * that hole with the same simulated browser the card's click and the editor's save use (L64).
 *
 * Everything asserted here is what the reader sees: which cards remain, the author line on them, and
 * the count sentence underneath. Nothing reaches into the component's state.
 */

const english = translate("en");

function entry(overrides: Partial<LibraryEntry> = {}): LibraryEntry {
  return {
    id: 1,
    path: "/library/document.pdf",
    title: "document",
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
 * The library this file filters: two authors, a document with no author at all, and page counts chosen
 * so the pages order differs from the title order — which is what makes the sort's share of S3 visible.
 */
const shelf: LibraryEntry[] = [
  entry({ id: 1, path: "/library/cosmos.pdf", title: "Cosmos", authors: ["Carl Sagan"], pages: 10 }),
  entry({ id: 2, path: "/library/contact.pdf", title: "Contact", authors: ["Carl Sagan"], pages: 300 }),
  entry({
    id: 3,
    path: "/library/ficciones.pdf",
    title: "Ficciones",
    authors: ["Jorge Luis Borges"],
    pages: 200,
  }),
  entry({ id: 4, path: "/library/anonymous.pdf", title: "Anónimo", authors: [], pages: 40 }),
];

/** The titles the grid is actually drawing, in order. */
function titles(): string[] {
  return [...window.document.querySelectorAll("article .title-text")].map(
    (node) => node.textContent?.trim() ?? "",
  );
}

/** The author lines the cards are drawing, which is where an author's name is really on the screen. */
function authorLines(): string[] {
  return [...window.document.querySelectorAll("article .author")].map(
    (node) => node.textContent?.trim() ?? "",
  );
}

/**
 * The author selector, found the way a reader would: by the names among its options.
 *
 * The screen draws two selects (the sort and this one), so the authors themselves identify it — which
 * also means this test fails if the selector stops offering them rather than quietly finding the sort.
 */
function authorSelect(): HTMLSelectElement | undefined {
  return [...window.document.querySelectorAll("select")].find(
    (select) => select.querySelector('option[value="Jorge Luis Borges"]') !== null,
  );
}

/** The screen's count sentence, which is one of the pieces of text that follows the narrowing. */
function count(): string {
  // R15: the count is the line under the title now, not the tail of the controls row.
  return window.document.querySelector(".lede")?.textContent?.trim() ?? "";
}

function searchBox(): HTMLInputElement {
  const box = window.document.querySelector('input[type="search"]');
  if (box === null) {
    throw new Error("the library screen draws its text filter");
  }
  return box as HTMLInputElement;
}

/** Picks an option the way the browser does when the reader picks one: set the value, then `change`. */
function choose(select: HTMLSelectElement | undefined, value: string): void {
  if (select === undefined) {
    throw new Error("the screen draws the control this test needs");
  }
  select.value = value;
  // `bubbles: true` because that is what a browser sends: Svelte delegates these listeners to the
  // root, so an event that does not travel up reaches nobody — an earlier version of this helper sent
  // a plain `new Event("change")` and silently tested nothing.
  select.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}

/** Types into the text filter, which a browser reports as an `input` event. */
function type(query: string): void {
  const box = searchBox();
  box.value = query;
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

describe("choosing an author in Biblioteca", () => {
  let component: ReturnType<typeof mount> | null = null;

  function render(): void {
    component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: shelf,
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
    onResetScroll: () => {},
    suggestionsCount: null,
    onOpenSuggestions: () => {},
      },
    });
    flushSync();
  }

  afterEach(() => {
    if (component !== null) {
      unmount(component);
      component = null;
    }
    window.document.body.innerHTML = "";
  });

  it("starts on 'all', with every card on screen", () => {
    render();
    const select = authorSelect();
    expect(select, "the screen draws an author selector").toBeDefined();

    // S1: "all" is where it starts, and it means what a blank text box means — the whole listing, in
    // the order the sort already chose for it.
    expect(select?.value).toBe("");
    expect(titles()).toEqual(["Anónimo", "Contact", "Cosmos", "Ficciones"]);
    expect(count()).toBe(english("library.countAll", { total: 4 }));
  });

  it("leaves only the chosen author's cards, and states the narrowed count", () => {
    render();

    choose(authorSelect(), "Jorge Luis Borges");

    // Only that author's card remains: the other author's two documents and the authorless one are
    // gone, because a list under one name cannot hold a document that carries another.
    expect(titles()).toEqual(["Ficciones"]);
    expect(authorLines()).toEqual([english("library.author", { author: "Jorge Luis Borges" })]);
    expect(count()).toBe(english("library.count", { shown: 1, total: 4 }));

    // And back to the whole shelf, so the selector is not a one-way door.
    choose(authorSelect(), "");
    expect(titles()).toEqual(["Anónimo", "Contact", "Cosmos", "Ficciones"]);
  });

  it("composes with the text filter, so both narrow the same grid", () => {
    render();

    choose(authorSelect(), "Carl Sagan");
    type("con");

    // Not the union of the two controls: "Cosmos" matches the box but not what is left after the
    // author, and only "Contact" survives both.
    expect(titles()).toEqual(["Contact"]);
    expect(count()).toBe(english("library.count", { shown: 1, total: 4 }));

    // Clearing the text box keeps the author, which is what "the three compose" means.
    type("");
    expect(titles()).toEqual(["Contact", "Cosmos"]);
  });

  it("shows the narrowed listing in the sort's order, so the third control still applies", () => {
    render();
    choose(authorSelect(), "Carl Sagan");

    // Title order over the narrowed listing: "Contact" before "Cosmos", which is not the order the
    // rows arrived in, so the author narrowed the listing and the sort still decided what it looks
    // like. The sort control itself is not pressed here: Svelte reads a select's value with
    // `querySelector(":checked")`, which this simulated browser answers with `null` even when an
    // option is selected, so a change dispatched at the sort would be read back as the first option.
    // The sort's share of S3 is pinned in `library.test.ts`, over the real functions.
    expect(titles()).toEqual(["Contact", "Cosmos"]);
  });
});

/**
 * R40 / S1: the editor's author list comes from the WHOLE library, not from the page it was opened on.
 *
 * This is the user's own report — *"solo aparecen los autores que esten en los libros de la pagina
 * actual y no de todos los PDF disponibles y cargados"* — and the defect was a scope bug: the editor
 * lives in the grid, the grid derived its list from the `entries` it was handed, and the library screen
 * hands it ONE PAGE of ten. An author whose only document sat on page two did not exist.
 */
describe("the editor's author list on a paged library", () => {
  let component: ReturnType<typeof mount> | null = null;

  afterEach(() => {
    if (component !== null) {
      unmount(component);
      component = null;
    }
    window.document.body.innerHTML = "";
  });

  // Eleven documents so the listing really has two pages: the first ten fill page one in title order
  // (`page-01`…`page-10`), and the eleventh — the only one by this author — lands on page two.
  const ONLY_ON_PAGE_TWO = "Only On Page Two";
  const paged: LibraryEntry[] = [
    ...Array.from({ length: 10 }, (_, index) =>
      entry({
        id: index + 1,
        path: `/library/page-${index + 1}.pdf`,
        title: `page-${String(index + 1).padStart(2, "0")}`,
        authors: ["Page One Author"],
      }),
    ),
    entry({
      id: 11,
      path: "/library/last.pdf",
      title: "page-11",
      authors: [ONLY_ON_PAGE_TWO],
    }),
  ];

  function renderPaged(): void {
    component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: paged,
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
    onResetScroll: () => {},
    suggestionsCount: null,
    onOpenSuggestions: () => {},
      },
    });
    flushSync();
  }

  /** A card's pencil, found the way the reader finds it: by the document it edits. */
  function editButton(title: string): HTMLButtonElement | undefined {
    return [
      ...window.document.querySelectorAll<HTMLButtonElement>("article button.edit-document"),
    ].find(
      (button) =>
        button.getAttribute("aria-label") === english("card.editDocument", { title }),
    );
  }

  /** The values the editor's author list is offering. */
  /** R16: the field is a combobox now, so the list it opens is the dialog's own listbox. */
  function offeredAuthors(): string[] {
    const field = window.document.querySelector<HTMLInputElement>(
      '[role="dialog"] input[role="combobox"]',
    );
    field?.dispatchEvent(new FocusEvent("focus"));
    flushSync();
    return [
      ...window.document.querySelectorAll<HTMLButtonElement>(
        '[role="dialog"] #author-choices button[role="option"]',
      ),
    ].map((option) => option.textContent?.trim() ?? "");
  }

  it("offers the author of a document that sits on another page", () => {
    renderPaged();

    // The page really hides that document: ten cards are drawn and none of them is by that author.
    expect(titles()).toHaveLength(10);
    expect(authorLines()).not.toContain(
      english("library.author", { author: ONLY_ON_PAGE_TWO }),
    );

    // The editor is opened from a card that IS on page one…
    editButton("page-01")?.click();
    flushSync();

    // …and the list offers the author whose only document is on page two, because the screen computed
    // it from the whole listing (S1).
    expect(offeredAuthors()).toContain(ONLY_ON_PAGE_TWO);
  });
});

/**
 * R42/S7: a document can be written by several people, and the selector and the search read the
 * DISPLAYED list — the one the core resolved — so a co-author is as findable as the first name.
 *
 * Both names of the co-authored document are offered by the selector, choosing either of them leaves
 * that document, and the free-text box finds it by either name too. What the reader sees is what is
 * asserted: the options, the cards that remain, and the sentence on the card.
 */
describe("a co-authored document in Biblioteca (R42/S7)", () => {
  let component: ReturnType<typeof mount> | null = null;

  const coauthored: LibraryEntry[] = [
    entry({
      id: 1,
      path: "/library/cosmos.pdf",
      title: "Cosmos",
      authors: ["Carl Sagan", "Ann Druyan"],
      pages: 10,
    }),
    entry({
      id: 2,
      path: "/library/contact.pdf",
      title: "Contact",
      authors: ["Carl Sagan"],
      pages: 300,
    }),
    entry({
      id: 3,
      path: "/library/ficciones.pdf",
      title: "Ficciones",
      authors: ["Jorge Luis Borges"],
      pages: 200,
    }),
  ];

  function render(): void {
    component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: coauthored,
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
    onResetScroll: () => {},
    suggestionsCount: null,
    onOpenSuggestions: () => {},
      },
    });
    flushSync();
  }

  afterEach(() => {
    if (component !== null) {
      unmount(component);
      component = null;
    }
    window.document.body.innerHTML = "";
  });

  it("offers both co-authors, and draws the joined sentence on the card", () => {
    render();
    const options = [...(authorSelect()?.querySelectorAll("option") ?? [])].map(
      (option) => option.value,
    );

    // Every displayed author is offered, the second name of a document included.
    expect(options).toContain("Carl Sagan");
    expect(options).toContain("Ann Druyan");
    expect(authorLines()).toContain(
      english("library.author", { author: "Carl Sagan and Ann Druyan" }),
    );
  });

  it("narrows to the same document through either co-author", () => {
    render();

    choose(authorSelect(), "Ann Druyan");
    expect(titles()).toEqual(["Cosmos"]);

    choose(authorSelect(), "Carl Sagan");
    expect(titles()).toEqual(["Contact", "Cosmos"]);
  });

  it("finds the document by a co-author in the free-text search", () => {
    render();

    type("druyan");
    expect(titles()).toEqual(["Cosmos"]);
  });
});

/**
 * Turning a page is new content, so it asks the shell to start at the top (L73).
 *
 * The user's report, after the navigation reset had already landed: *"cuando hago la paginacion en la
 * seccion biblioteca, el scroll no se resetea al top"*. Pagination is not navigation — `view` does not
 * change — so the reset that answers navigation never fires, and page two opened wherever page one was
 * scrolled to. The screen cannot reach the shell's scrolling container, so it asks through the prop it
 * is given; this file proves the ask happens, on both pager buttons, once per click.
 */
describe("a page turn asks the shell for the top", () => {
  let component: ReturnType<typeof mount> | null = null;

  afterEach(() => {
    if (component !== null) {
      unmount(component);
      component = null;
    }
    window.document.body.innerHTML = "";
  });

  /** Twenty documents at ten per page: exactly two pages, so both buttons are reachable. */
  function shelf(): LibraryEntry[] {
    return Array.from({ length: 20 }, (_, index) =>
      entry({ id: index + 1, title: `Document ${String(index + 1).padStart(2, "0")}` }),
    );
  }

  /** R15: the pager's arrows carry no text any more, so the accessible name is what finds them. */
  function pagerButton(label: string): HTMLButtonElement {
    const button = [...window.document.querySelectorAll("button")].find(
      (candidate) => candidate.getAttribute("aria-label") === label,
    );
    if (button === undefined) {
      throw new Error(`the screen draws its "${label}" control`);
    }
    return button as HTMLButtonElement;
  }

  it("asks once when the reader goes to the next page", () => {
    const onResetScroll = vi.fn();
    component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: shelf(),
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
        onResetScroll,
        suggestionsCount: null,
        onOpenSuggestions: () => {},
      },
    });
    flushSync();

    expect(onResetScroll).not.toHaveBeenCalled();
    pagerButton(english("library.nextPage")).click();
    flushSync();

    expect(onResetScroll).toHaveBeenCalledTimes(1);
  });

  it("asks once when the reader goes back to the previous page", () => {
    const onResetScroll = vi.fn();
    component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: shelf(),
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
        onResetScroll,
        suggestionsCount: null,
        onOpenSuggestions: () => {},
      },
    });
    flushSync();

    pagerButton(english("library.nextPage")).click();
    flushSync();
    onResetScroll.mockClear();

    pagerButton(english("library.previousPage")).click();
    flushSync();

    expect(onResetScroll).toHaveBeenCalledTimes(1);
  });
});

/**
 * A pager that cannot move is a control with no meaning.
 *
 * The library in this file is four documents at ten per page: one page. Both arrows are already
 * disabled, but drawing `< 1 >` still tells the reader there is something to turn to, and it does so
 * above the grid, where it holds the space a filter row would use. The pager stays exactly where it
 * is whenever there IS a page to turn — that placement was the reader's own request (L22, L27) — so
 * what this proves is the single-page case only.
 */
describe("a single page draws no pager", () => {
  it("draws no page controls when every document fits on one page", () => {
    const component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: shelf,
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
        onResetScroll: () => {},
        suggestionsCount: null,
        onOpenSuggestions: () => {},
      },
    });
    flushSync();

    const pager = window.document.querySelector(
      `nav[aria-label="${english("library.pagination")}"]`,
    );

    expect(pager).toBeNull();
    unmount(component);
  });
});

/**
 * S9: the two sections above the grid are ways IN to a document, not decoration.
 *
 * A server-side render proves the block is drawn; it cannot prove the button does anything. This is the
 * one link nobody else could fail — the continue action has to open the work where it was left, and the
 * recent tiles have to open theirs — so it is checked through the real click a reader makes.
 */
describe("opening a document from Biblioteca's opening sections", () => {
  const now = 1_700_000_000;

  function read(id: number, title: string, page: number, total: number, readAt: number): LibraryEntry {
    return entry({
      id,
      path: `/library/${id}.pdf`,
      title,
      pages: total,
      progress: {
        page,
        total,
        source: "native",
        confidence: "exact",
        recordedAt: null,
        readAt,
      },
    });
  }

  const current = read(1, "Rayuela", 255, 624, now - 60);
  const recent = read(2, "Ficciones", 61, 100, now - 900);

  let component: ReturnType<typeof mount> | null = null;

  afterEach(() => {
    if (component !== null) {
      unmount(component);
      component = null;
    }
    window.document.body.innerHTML = "";
  });

  function render(onOpenDocument: (entry: LibraryEntry) => void): void {
    component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: [current, recent],
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument,
        onResetScroll: () => {},
        suggestionsCount: null,
        onOpenSuggestions: () => {},
      },
    });
    flushSync();
  }

  function click(button: Element | null | undefined): void {
    if (button === null || button === undefined) {
      throw new Error("the screen draws the control this test needs");
    }
    (button as HTMLButtonElement).click();
    flushSync();
  }

  it("continues the work in progress, naming it in the action", () => {
    const opened: LibraryEntry[] = [];
    render((entry) => opened.push(entry));

    const resume = window.document.querySelector<HTMLButtonElement>(
      `button[aria-label="${english("library.continueResume")} ${current.title}"]`,
    );
    click(resume);

    // The handler is the same one every card uses: the parent owns resuming, and it resumes at the
    // stored position because that is what the document's own row says.
    expect(opened.map((entry) => entry.id)).toEqual([current.id]);
  });

  it("opens a recent work from its own tile", () => {
    const opened: LibraryEntry[] = [];
    render((entry) => opened.push(entry));

    // Scoped to the row itself: the document's own grid card carries the same accessible name, so an
    // unscoped query would find the card and prove nothing about this tile.
    const tile = window.document.querySelector<HTMLButtonElement>(
      `section.recent button[aria-label="${english("card.openDocument", { title: recent.title })}"]`,
    );
    click(tile);

    expect(opened.map((entry) => entry.id)).toEqual([recent.id]);
  });
});

/**
 * S12 of `odd/tasks/ui-0.3.0.md`: the two opening sections show the document's REAL cover.
 *
 * The owner's report was *"Lo nuevo añadido en biblioteca no esta del todo bien, no muestran las
 * portadas la obra a seguir leyendo y las recientes"*. Both sections reserved the cover's rectangle and
 * never asked for the image, so the space stayed a stand-in for good. This file presses the one link
 * that matters — the command a grid card already uses, asked once per entry — and pins both answers:
 * the image drawn inside the rectangle that was already there, and the rectangle left exactly as it
 * was when the application answers "none" or fails.
 */
describe("the covers of Biblioteca's opening sections (S12)", () => {
  const now = 1_700_000_000;

  /** A document with a recorded reading, which is the field these two sections select from. */
  function read(
    id: number,
    title: string,
    page: number,
    total: number,
    readAt: number,
  ): LibraryEntry {
    return entry({
      id,
      path: `/library/${id}.pdf`,
      title,
      pages: total,
      progress: {
        page,
        total,
        source: "native",
        confidence: "exact",
        recordedAt: null,
        readAt,
      },
    });
  }

  // One page of documents that own neither section, then the three that do — titled so they sort AFTER
  // the filler and fall on page two. That matters for the count below: the works the sections draw are
  // not cards on this page, so every ask they make is the section's own.
  const filler: LibraryEntry[] = Array.from({ length: libraryPageSize("columns-2") }, (_, index) =>
    entry({
      id: 600 + index,
      path: `/library/alpha-${index + 1}.pdf`,
      title: `Alpha ${String(index + 1).padStart(2, "0")}`,
      progress: null,
    }),
  );
  const continuing = read(501, "Zeta", 40, 100, now - 60);
  const first = read(502, "Yankee", 20, 100, now - 900);
  const second = read(503, "Whisper", 5, 50, now - 1_800);
  const shelf: LibraryEntry[] = [...filler, continuing, first, second];

  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    ipc.invoke.mockClear();
    ipc.invoke.mockImplementation(async () => null);
  });

  afterEach(() => {
    if (component !== null) {
      unmount(component);
      component = null;
    }
    window.document.body.innerHTML = "";
  });

  function render(): void {
    component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: shelf,
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
        onResetScroll: () => {},
        suggestionsCount: null,
        onOpenSuggestions: () => {},
      },
    });
    flushSync();
  }

  /** The cover asks that reached the application, as the document ids they named. */
  function coverAsks(): number[] {
    return ipc.invoke.mock.calls
      .filter((call) => call[0] === "document_cover")
      .map((call) => (call[1] as { id: number }).id);
  }

  /** Lets every answer the application owes settle, so a test can assert that nothing appeared. */
  async function settled(): Promise<void> {
    await new Promise((resolve) => setTimeout(resolve, 0));
  }

  function heroCover(): Element | null {
    return window.document.querySelector("section.continue .hero-cover");
  }

  /** The reserved cover rectangles of the recent row, drawn or filled. */
  function recentCovers(): Element[] {
    return [...window.document.querySelectorAll("section.recent .thumb")];
  }

  it("asks for each section's cover once, naming that work", () => {
    render();

    // The grid is drawing page one, which holds none of these three works: what is asked below can
    // only have come from the sections.
    expect(titles()).not.toContain(continuing.title);
    expect(titles()).not.toContain(first.title);
    expect(titles()).not.toContain(second.title);

    const asked = coverAsks();
    expect(asked.filter((id) => id === continuing.id)).toHaveLength(1);
    expect(asked.filter((id) => id === first.id)).toHaveLength(1);
    expect(asked.filter((id) => id === second.id)).toHaveLength(1);
    // One invocation per entry, not one per render pass: the ten cards on this page and the three
    // works above them, each asked exactly once.
    expect(asked).toHaveLength(shelf.length);
  });

  it("asks nothing again when an unrelated state change re-renders the screen", () => {
    render();
    ipc.invoke.mockClear();

    // A filter that matches nothing: the band above the grid stays drawn, the grid empties.
    type("zzz");

    expect(window.document.querySelector("section.continue")).not.toBeNull();
    expect(coverAsks()).toEqual([]);
  });

  it("draws the work in progress's cover in the space already reserved for it", async () => {
    const hero = "data:image/png;base64,HERO";
    ipc.invoke.mockImplementation(async (command: string, args?: unknown) =>
      command === "document_cover" && (args as { id: number }).id === continuing.id ? hero : null,
    );

    render();

    await vi.waitFor(() => {
      const image = window.document.querySelector<HTMLImageElement>(
        "section.continue img.hero-cover",
      );
      expect(image?.getAttribute("src")).toBe(hero);
    });
    // One rectangle, not an image beside a stand-in, and the text beside it has not moved.
    expect(window.document.querySelectorAll("section.continue .hero-cover")).toHaveLength(1);
    expect(window.document.querySelector("section.continue")?.textContent).toContain(
      continuing.title,
    );
    // The image names nothing of its own: the title beside it already names the work.
    expect(window.document.querySelector("section.continue img")?.getAttribute("alt")).toBe("");
  });

  it("draws each recent work's own cover in its own tile", async () => {
    const thumbnails: Record<number, string> = {
      [first.id]: "data:image/png;base64,YANKEE",
      [second.id]: "data:image/png;base64,WHISPER",
    };
    ipc.invoke.mockImplementation(async (command: string, args?: unknown) =>
      command === "document_cover" ? (thumbnails[(args as { id: number }).id] ?? null) : null,
    );

    render();

    await vi.waitFor(() => {
      expect(recentCovers().filter((node) => node.tagName === "IMG")).toHaveLength(2);
    });
    // Keyed by entry: most recently opened first, and each tile carries the cover asked for ITS work.
    expect(recentCovers().map((node) => node.getAttribute("src"))).toEqual([
      thumbnails[first.id],
      thumbnails[second.id],
    ]);
    // Still one rectangle per tile, so a filled tile did not grow a second box beside itself.
    expect(recentCovers()).toHaveLength(2);
  });

  it("keeps the reserved rectangle when the application answers 'no cover'", async () => {
    render();
    await settled();

    // The ask really happened — a screen that never asked would keep the rectangle for the wrong
    // reason — and the answer was "none" for all three.
    expect(coverAsks()).toEqual(expect.arrayContaining([continuing.id, first.id, second.id]));
    // "No cover" is not an error and must not look like one: nothing is drawn, nothing is said.
    expect(window.document.querySelector("section.continue img")).toBeNull();
    expect(heroCover()).not.toBeNull();
    expect(window.document.querySelectorAll("section.recent img")).toHaveLength(0);
    expect(recentCovers()).toHaveLength(2);
    expect(window.document.querySelector(".state.error")).toBeNull();
    // The stand-in stays hidden from assistive technology, exactly as it was before the ask.
    expect(heroCover()?.getAttribute("aria-hidden")).toBe("true");
  });

  it("keeps the reserved rectangle when the command fails", async () => {
    ipc.invoke.mockImplementation(async (command: string, args?: unknown) => {
      const id = (args as { id: number }).id;
      if (command === "document_cover" && [continuing.id, first.id, second.id].includes(id)) {
        throw new Error("the cover could not be rendered");
      }
      return null;
    });

    render();
    await settled();

    // The command was asked for these works and failed — which is the case that must not reach the
    // reader as anything at all.
    expect(coverAsks()).toEqual(expect.arrayContaining([continuing.id, first.id, second.id]));
    expect(window.document.querySelector("section.continue img")).toBeNull();
    expect(heroCover()).not.toBeNull();
    expect(window.document.querySelectorAll("section.recent img")).toHaveLength(0);
    expect(recentCovers()).toHaveLength(2);
    // A cover that could not be produced is not a sentence the reader has to read (S8, S12).
    expect(window.document.querySelector(".state.error")).toBeNull();
    expect(window.document.body.textContent).not.toContain("the cover could not be rendered");
  });
});

/**
 * S16 of `odd/tasks/ui-0.3.0.md`: the work in progress and the recent works beside it end on one line.
 *
 * The owner's report was *"El elemento de continuar viendo debe tener la misma altura que los 3 elementos
 * de recientes juntos... es un poco menor actualmente"*, with a screenshot of the card stopping just above
 * the third recent row. The band was a grid with `align-items: start`, so each column took its OWN
 * content's height and the shorter one simply ended early: a rule about one height was written as a rule
 * about two.
 *
 * happy-dom lays nothing out — every box is zero-high and a computed `height` is only the declared one —
 * so no test here can measure two heights and compare them. What it CAN read is the chain that decides
 * the two heights, which is exactly where the defect lived: the band's alignment, both columns being
 * stacks, and the card and the panel filling what their section's name line leaves. Equal pixels are a
 * browser's answer; this pins the rule the browser applies.
 */
describe("one height for the band's two columns (S16)", () => {
  const now = 1_700_000_000;

  /** A document with a recorded reading: the field the two sections are selected from. */
  function read(id: number, title: string, page: number, total: number, readAt: number): LibraryEntry {
    return entry({
      id,
      path: `/library/${id}.pdf`,
      title,
      pages: total,
      progress: {
        page,
        total,
        source: "native",
        confidence: "exact",
        recordedAt: null,
        readAt,
      },
    });
  }

  // The work in progress and three works opened before it: the four the owner counted, newest first.
  const current = read(1, "Rayuela", 255, 624, now - 60);
  const first = read(2, "Ficciones", 61, 100, now - 900);
  const second = read(3, "El Aleph", 79, 80, now - 1_800);
  const third = read(4, "Bestiario", 3, 90, now - 2_700);

  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    ipc.invoke.mockClear();
    ipc.invoke.mockImplementation(async () => null);
  });

  afterEach(() => {
    if (component !== null) {
      unmount(component);
      component = null;
    }
    window.document.body.innerHTML = "";
  });

  function render(works: LibraryEntry[], layout: WindowLayout = "columns-3"): void {
    component = mount(LibraryScreen, {
      target: window.document.body,
      props: {
        entries: works,
        inFlight: false,
        error: null,
        locale: "en",
        layout,
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
        onResetScroll: () => {},
        suggestionsCount: null,
        onOpenSuggestions: () => {},
      },
    });
    flushSync();
  }

  function styleOf(selector: string): CSSStyleDeclaration {
    const node = window.document.querySelector(selector);
    if (node === null) {
      throw new Error(`the screen draws ${selector}`);
    }
    return window.getComputedStyle(node);
  }

  /**
   * Everything the equality rests on, asserted the same way for however many works are in the row: the
   * band hands both columns its row's height, both columns are stacks, and the card and the panel take
   * what the name line above them leaves.
   */
  function expectOneHeight(): void {
    // The band holds the two sections THEMSELVES. A wrapper element would be the thing that stretches,
    // and the card inside it would keep its own height again.
    const band = window.document.querySelector(".band.wide");
    const columns = [...(band?.children ?? [])];
    expect(columns).toHaveLength(2);
    expect(columns[0].matches("section.continue")).toBe(true);
    expect(columns[1].matches("section.recent")).toBe(true);

    // One row, two equal columns: `stretch` is what makes the shorter take the taller one's height
    // instead of ending where its own content ends — which is the reported defect, exactly.
    expect(styleOf(".band.wide").alignItems).toBe("stretch");
    for (const column of ["section.continue", "section.recent"]) {
      expect(styleOf(column).display, column).toBe("flex");
      expect(styleOf(column).flexDirection, column).toBe("column");
    }

    // The card and the panel are the pieces that fill the rest of their column, and they are its own
    // children, so nothing sits between the height and the box that has to end on the line.
    expect(window.document.querySelector("section.continue > .hero")).not.toBeNull();
    expect(window.document.querySelector("section.recent > .recent-list")).not.toBeNull();
    expect(styleOf("section.continue > .hero").flexGrow).toBe("1");
    expect(styleOf("section.recent > .recent-list").flexGrow).toBe("1");

    // No number of rows is written into the rule: neither column declares a height of its own, so the
    // height is the row's, whatever the tallest column turns out to be.
    expect(styleOf("section.continue").height).toBe("");
    expect(styleOf("section.recent").height).toBe("");
    expect(styleOf("section.continue > .hero").height).toBe("");
  }

  it("gives the card and the recent column one height, with three works beside it", () => {
    render([current, first, second, third]);

    expect(window.document.querySelectorAll("section.recent li")).toHaveLength(3);
    expectOneHeight();
  });

  it("gives the card and the recent column one height, with a single work beside it", () => {
    render([current, first]);

    // One row, not three: the rule cannot be a height for three rows, because the row beside the card is
    // whatever `recentWorks` decided to draw.
    expect(window.document.querySelectorAll("section.recent li")).toHaveLength(1);
    expectOneHeight();
  });

  it("keeps the cover and the text at the card's top, and the action on its baseline", () => {
    render([current, first, second, third]);

    // The card is taller than its own content now, so where that content sits is a decision: the cover
    // and the text keep the top they had…
    expect(styleOf(".band.wide .hero").alignItems).toBe("flex-start");
    // …and the one action sits on the card's baseline rather than floating in the middle of the box.
    expect(styleOf(".band.wide .resume").alignSelf).toBe("flex-end");
  });

  it("leaves the stacked band alone: no row, no shared height", () => {
    render([current, first, second, third], "columns-2");

    // One column: the two sections are drawn one above the other, so there is no row to share and no
    // equality to keep.
    expect(styleOf(".band").gridTemplateColumns).toBe("minmax(0, 1fr)");
    expect(styleOf("section.continue").display).toBe("block");
    expect(styleOf("section.recent").display).toBe("block");
    expect(styleOf("section.continue > .hero").flexGrow).toBe("");

    // And the card itself is drawn as it was: content centred in its own height, its action beside the
    // text rather than pushed to a baseline that no column defines.
    expect(styleOf(".hero").alignItems).toBe("center");
    expect(styleOf(".resume").alignSelf).toBe("center");
  });
});
