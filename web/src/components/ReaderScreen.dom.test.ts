import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import ReaderScreen from "./ReaderScreen.svelte";
// @ts-expect-error the component's own source text, which carries the stylesheet it ships with
import screenSource from "./ReaderScreen.svelte?raw";
import type { LibraryEntry } from "../lib/library";
import type { ReaderOrigin } from "../lib/screens";
import type { ReaderBar, ReaderZoom, WindowLayout } from "../lib/window";

/**
 * The screen that opens a document, mounted.
 *
 * What it has to prove is the wiring around `reader-pages` and `reader-source`, because those two are
 * tested where they live: this component is the only place a document is opened for the reader, the
 * only place its failure becomes a sentence and a way out, and the only owner of the loader's lifetime.
 *
 * The page view is replaced by a stub: it needs a real pdf.js document, and what this file asks is not
 * what the page view draws but whether the screen hands it a document at all. `reader-source` is
 * replaced by a promise the test settles, so no file, worker or protocol is involved.
 */

/**
 * What the page view stub was handed, and what its handle was asked to do.
 *
 * A mocked legacy component is called with the anchor first and the props second, and what it RETURNS is
 * the instance `bind:this` receives — which is how the screen's imperative calls can be observed at all.
 */
const view = vi.hoisted(() => ({
  props: null as Record<string, unknown> | null,
  /** How many times the page view was mounted: a re-created one is a re-created session. */
  mounts: 0,
  setScale: vi.fn(),
  fitTo: vi.fn(),
}));
vi.mock("./ReaderPages.svelte", () => ({
  default: (_anchor: unknown, props: Record<string, unknown>) => {
    view.props = props;
    view.mounts += 1;
    return { zoomBy: () => {}, setScale: view.setScale, fitTo: view.fitTo };
  },
}));

/**
 * The fullscreen call, recorded instead of performed (S8).
 *
 * The project module is replaced rather than Tauri's window API: that wrapper is the one thing that
 * touches the window, and `window.test.ts` proves it reaches `setFullscreen`. Here what matters is WHEN
 * the reader asks for fullscreen and when it gives it back.
 */
const fullscreen = vi.hoisted(() => ({ set: vi.fn(async (_value: boolean) => {}) }));
vi.mock("../lib/window", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/window")>()),
  setWindowFullscreen: fullscreen.set,
}));

/** The IPC surface, so a test can read what the screen asked the application to record. */
const ipc = vi.hoisted(() => ({
  invoke: vi.fn(async (_name: string, _args?: unknown) => null as unknown),
  /** Whether the screen believes it is inside the desktop shell; a mutable flag so a test can say so. */
  inTauri: false,
}));
vi.mock("../lib/tauri", () => ({
  invoke: ipc.invoke,
  runningInTauri: () => ipc.inTauri,
}));

const source = vi.hoisted(() => ({
  openReaderDocument: vi.fn(),
}));
vi.mock("../lib/reader-source", () => ({
  openReaderDocument: source.openReaderDocument,
}));

/** A library entry: the only thing the open action needs, and one path it must pass through. */
const entry: LibraryEntry = {
  id: 7,
  path: "/home/somebody/Libros/Learning Patterns.pdf",
  title: "Learning Patterns",
  userTitle: null,
  authors: ["Lydia Hallie"],
  readerAuthors: [],
  pages: 436,
  progress: null,
};

/** The catalogue, replaced by the keys themselves: this file asserts which words are chosen, not what. */
const t = (key: string, params?: Record<string, string | number>): string =>
  params === undefined ? key : `${key} ${Object.values(params).join(" ")}`;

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

let mounted: Record<string, unknown> | null = null;

afterEach(() => {
  if (mounted !== null) unmount(mounted);
  mounted = null;
  source.openReaderDocument.mockReset();
  ipc.invoke.mockClear();
  ipc.invoke.mockImplementation(async () => null);
  view.props = null;
  view.mounts = 0;
  view.setScale.mockClear();
  view.fitTo.mockClear();
  fullscreen.set.mockClear();
  ipc.inTauri = false;
});

function render(
  overrides: Partial<LibraryEntry> = {},
  reader: {
    /** The screen the shell says requested this document (S17). */
    origin?: ReaderOrigin;
    /** The zoom the work was given, and nothing when it has none (S17, S18). */
    initialZoom?: ReaderZoom | null;
  } = {},
): {
  onClose: () => void;
  onFallback: () => void;
  target: HTMLElement;
  /** The bar the screen published, which is what `App` hands to the window's bar. */
  bar: () => ReaderBar | null;
} {
  const onClose = vi.fn();
  const onFallback = vi.fn();
  let published: ReaderBar | null = null;
  const target = document.createElement("div");
  document.body.append(target);
  const props = {
    entry: { ...entry, ...overrides },
    t,
    origin: reader.origin ?? "library",
    initialZoom: reader.initialZoom ?? null,
    onClose,
    onFallback,
    onBar: (bar: ReaderBar) => {
      published = bar;
    },
  };
  mounted = mount(ReaderScreen, { target, props }) as never;
  flushSync();
  return { onClose, onFallback, target, bar: () => published };
}

/** The published bar, or a failure that says the screen never offered one. */
function publishedBar(bar: () => ReaderBar | null): ReaderBar {
  const state = bar();
  if (state === null) {
    throw new Error("the reader publishes what the window's bar shows");
  }
  return state;
}

/**
 * Answers the stored window layout, which is the MODE the reader draws its chrome from (S17).
 *
 * The reader is given it rather than measuring it, because the mode is the reader's stored choice and not a
 * breakpoint: a wide browser whose layout is three per row must draw the narrow chrome.
 */
function windowMode(layout: WindowLayout): void {
  ipc.invoke.mockImplementation(async (name: string) =>
    name === "get_window_layout" ? layout : null,
  );
}

describe("the reader screen", () => {
  it("asks for the document by the path the entry carries, once", () => {
    source.openReaderDocument.mockReturnValue(new Promise(() => {}));
    render();

    expect(source.openReaderDocument).toHaveBeenCalledTimes(1);
    expect(source.openReaderDocument).toHaveBeenCalledWith(entry.path);
  });

  it("says it is opening until the document is there, and names the work in the bar meanwhile", () => {
    source.openReaderDocument.mockReturnValue(new Promise(() => {}));
    const { target, bar } = render();

    expect(target.textContent).toContain("reader.opening");
    // S7: the work's name lives in the window's bar from the moment the reader opens, not after the
    // document settles — the reader must be able to see what they opened while it opens.
    expect(publishedBar(bar).title).toBe(entry.title);
    expect(publishedBar(bar).byline).toBe("Lydia Hallie");
  });

  it("carries the document's own cover into the bar when the store has one", async () => {
    // The cover is the reader's own read, so the bar does not ask for it a second time.
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "document_cover" ? "asset://localhost/cover.png" : null,
    );
    source.openReaderDocument.mockReturnValue(new Promise(() => {}));
    const { bar } = render();

    await vi.waitFor(() => expect(publishedBar(bar).cover).toBe("asset://localhost/cover.png"));
  });

  it("offers the system viewer, with the catalogue's sentence, when the document cannot be opened", async () => {
    // The failure has to be readable and the reader has to be escapable: a document this reader cannot
    // lay out is not a document the reader may be trapped in. S1 of `odd/tasks/error-phrases.md`: the
    // thrown message is the log's, and the screen shows the sentence for the cause the code names.
    source.openReaderDocument.mockRejectedValue(new Error("the asset protocol answered 200"));
    const { target, onFallback } = render();

    await vi.waitFor(() => expect(target.textContent).toContain("reader.failed"));
    expect(target.textContent).toContain("error.unknown");
    expect(target.textContent).not.toContain("the asset protocol answered 200");

    const fallback = target.querySelector<HTMLButtonElement>(".state button");
    expect(fallback?.textContent).toBe("reader.fallback");
    fallback?.click();
    expect(onFallback).toHaveBeenCalledTimes(1);
  });

  // S2: the reader's causes are pdf.js exception TYPES. A password-protected document is its own
  // sentence, and the library's `PasswordException` text never reaches the screen.
  it("names a password-protected document instead of pasting the parser's message", async () => {
    const locked = new Error("No password given");
    locked.name = "PasswordException";
    source.openReaderDocument.mockRejectedValue(locked);
    const { target } = render();

    await vi.waitFor(() => expect(target.textContent).toContain("reader.failed"));
    expect(target.textContent).toContain("error.document-encrypted");
    expect(target.textContent).not.toContain("No password given");
    expect(target.textContent).not.toContain("error.unknown");
  });

  it("draws the reading position in the margin, with the share of the book beside it", async () => {
    // 03-margins: the page number and the rail live in the gutter, never over the paper. The number is the
    // page the reader sees, which is the zero-based one the page view reports plus one.
    // The page the store remembers is what the margin starts from: this is the resume path.
    ipc.invoke.mockImplementation(async (name: string) => (name === "reader_position" ? 141 : null));
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".page")?.textContent).toBe("142"));
    // The number and its word travel together; the word is hidden by CSS below full width, not removed.
    expect(target.querySelector(".total")?.textContent).toContain("436");
    expect(target.querySelector(".total em")?.textContent).toBe("Páginas");
    expect(target.querySelector(".percent")?.textContent).toBe("33 %");
    expect(target.querySelector<HTMLElement>(".rail i")?.style.height).toBe("33%");
  });

  it("shows no percentage for a document whose page count is unknown", async () => {
    // A rail with no total would be a rail invented from nothing.
    ipc.invoke.mockImplementation(async (name: string) => (name === "reader_position" ? 141 : null));
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render({ pages: null });

    await vi.waitFor(() => expect(target.querySelector(".page")?.textContent).toBe("142"));
    expect(target.querySelector(".percent")).toBeNull();
    expect(target.querySelector(".rail i")).not.toBeNull();
  });

  it("writes the reading session, with the page it opened at, when the screen leaves", async () => {
    // R3b: the session is written once, on the way out, because its page visits name it. A reader that
    // opened the document and closed it again has still read for that long, and the visit says where.
    source.openReaderDocument.mockResolvedValue({
      destroy: vi.fn(),
      stats: {},
      document: {},
    });
    const { target } = render();

    // The page view exists only once the document settled, which is when the session begins.
    await vi.waitFor(() => expect(target.querySelector(".stage")).not.toBeNull());

    unmount(mounted as never);
    mounted = null;
    await vi.waitFor(() =>
      expect(ipc.invoke.mock.calls.some(([name]) => name === "reader_record_session")).toBe(true),
    );

    const call = ipc.invoke.mock.calls.find(([name]) => name === "reader_record_session");
    const args = call?.[1] as { id: number; facts: { activeMs: number; visits: { page: number }[] } };
    expect(args.id).toBe(7);
    expect(args.facts.activeMs).toBeGreaterThanOrEqual(0);
    expect(args.facts.visits.map((visit) => visit.page)).toEqual([0]);
  });

  it("sends the page the bar asks for to the page view, one-based in and zero-based out", async () => {
    // S9: the field moved to the bar; the conversion did not. The number a person types is one-based,
    // the view speaks zero-based offsets, and the document's own ends are the clamp — a page outside it
    // is the nearest real one rather than a refusal.
    //
    // `bind:value` on `<input type="number">` hands back a NUMBER. The reader used to throw on it inside
    // its own handler, which is why the value is stringified before it is parsed.
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target, bar } = render();

    await vi.waitFor(() => expect(target.querySelector(".stage")).not.toBeNull());
    const state = publishedBar(bar);

    state.onJump(21);
    flushSync();
    expect(view.props?.jumpToPage).toBe(20);

    state.onJump("1");
    flushSync();
    expect(view.props?.jumpToPage).toBe(0);

    // 436 pages, so the last one is index 435 whatever the reader typed.
    state.onJump("9999");
    flushSync();
    expect(view.props?.jumpToPage).toBe(435);

    // Not a page at all: the view is left where it was rather than sent to page one.
    state.onJump("twenty");
    flushSync();
    expect(view.props?.jumpToPage).toBe(435);
  });

  it("reports the way out in the bar it publishes", () => {
    // The reader's own close control is gone: leaving is the bar's back control now, and it is the same
    // outcome — the screen asks the shell to close it.
    source.openReaderDocument.mockReturnValue(new Promise(() => {}));
    const { bar, onClose } = render();

    publishedBar(bar).onBack();

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("publishes the page the chip names, and the document's length with it", async () => {
    // S10: the bar's page control is the data, not a word — `256 / 624` — and the numbers are the reader's
    // own: the zero-based page the page view reports, plus one, against the count the listing knows.
    ipc.invoke.mockImplementation(async (name: string) => (name === "reader_position" ? 141 : null));
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target, bar } = render();

    await vi.waitFor(() => expect(target.querySelector(".page")?.textContent).toBe("142"));
    expect(publishedBar(bar).page).toBe(142);
    expect(publishedBar(bar).total).toBe(436);
  });

  it("keeps the view controls in the footer at two and three per row, and up in the bar at four and in full screen", async () => {
    // S17, and the placement the boards draw: 01 and 02 hold the zoom and the concentration control in the
    // footer; 03 and 04 hold them in the bar, right after the page chip. The MODE decides — a wide browser
    // showing three per row draws the narrow chrome — so the reader hands the bar the controls themselves
    // (a snippet it owns) or nothing at all.
    const cases = [
      ["columns-2", false],
      ["columns-3", false],
      ["columns-4", true],
      ["auto", true],
    ] as const;

    for (const [layout, inBar] of cases) {
      windowMode(layout);
      source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
      const { target, bar } = render();

      await vi.waitFor(() => expect(view.props?.windowLayout).toBe(layout));

      expect(publishedBar(bar).viewControls === null, layout).toBe(!inBar);
      expect(target.querySelector(".foot .zoom-button") === null, layout).toBe(inBar);
      expect(target.querySelector(".foot .concentrate") === null, layout).toBe(inBar);
      // The reading progress stays the footer's in both drawings: no board moves it.
      expect(target.querySelector(".foot .progress"), layout).not.toBeNull();

      unmount(mounted as never);
      mounted = null;
    }
  });

  it("publishes the zoom the page view is in, and applies what the control chooses", async () => {
    // Three per row: the narrow drawing, where the controls are the reader's own footer.
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    const zoomButton = (): HTMLButtonElement | null =>
      target.querySelector<HTMLButtonElement>(".foot .zoom-button");
    const options = (): HTMLButtonElement[] =>
      Array.from(target.querySelectorAll<HTMLButtonElement>(".foot .zoom-menu .opt"));

    // S17: a reader that was never given a zoom opens pinned at 100 %, and the control says which.
    expect(zoomButton()?.textContent).toContain("100 %");

    zoomButton()?.click();
    flushSync();
    options()
      .find((option) => option.textContent?.includes("reader.fit.width"))
      ?.click();
    flushSync();

    expect(view.fitTo).toHaveBeenCalledWith("width");
    // The control says which rule is in force (S11): choosing one closes the menu and renames the button.
    expect(zoomButton()?.textContent).toContain("reader.fit.width");
    expect(target.querySelector(".foot .zoom-menu")).toBeNull();

    zoomButton()?.click();
    flushSync();
    options()
      .find((option) => option.textContent?.trim() === "150 %")
      ?.click();
    flushSync();

    // A percentage is an instruction: it reaches the page view as a scale, and the button names it.
    expect(view.setScale).toHaveBeenCalledWith(1.5);
    expect(zoomButton()?.textContent).toContain("150 %");
  });

  it("opens pinned at 100 %, and hands the page view a scale and no rule", async () => {
    // S17: *"La opcion de zoom por defecto debe ser 100% no automatico"*. A rule would re-fit the reader's
    // own zoom away the moment the pages were measured; a scale is a scale.
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    expect(view.props?.initialScale).toBe(1);
    expect(view.props?.initialFit).toBeNull();
    expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("100 %");
  });

  it("opens at the zoom the work was given, because a supplied value wins", async () => {
    // S18 remembers a work's zoom and hands it in here; the reader's default is only what applies when a
    // work has none. Both halves of the vocabulary are supplied the same way, and a supplied value beats
    // whatever the store happens to hold.
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "reader_zoom"
        ? "percent:85"
        : name === "get_window_layout"
          ? "columns-3"
          : null,
    );
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render({}, { initialZoom: { kind: "percent", value: 150 } });

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    expect(view.props?.initialScale).toBe(1.5);
    expect(view.props?.initialFit).toBeNull();
    expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("150 %");
  });

  it("opens under the fit rule the work was given", async () => {
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render({}, { initialZoom: { kind: "fit", rule: "page" } });

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    expect(view.props?.initialFit).toBe("page");
    expect(view.props?.initialScale).toBe(1);
    expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("reader.fit.page");
  });

  it("asks for the work's remembered zoom and mounts the page view at it", async () => {
    // S18, the two halves meeting: the reader asks the store for THIS work's zoom and hands it to the
    // page view before the document is drawn, so the first page does not flash at 100 % and jump.
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "reader_zoom"
        ? "percent:150"
        : name === "get_window_layout"
          ? "columns-3"
          : null,
    );
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    expect(ipc.invoke.mock.calls.some(([name, args]) => name === "reader_zoom" && (args as { id: number }).id === entry.id)).toBe(true);
    expect(view.props?.initialScale).toBe(1.5);
    expect(view.props?.initialFit).toBeNull();
    expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("150 %");
  });

  it("opens under a remembered fit rule, because the fit rules stay available", async () => {
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "reader_zoom"
        ? "rule:page"
        : name === "get_window_layout"
          ? "columns-3"
          : null,
    );
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    expect(view.props?.initialFit).toBe("page");
    expect(view.props?.initialScale).toBe(1);
    expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("reader.fit.page");
  });

  it("opens at 100 % when the remembered value cannot be read", async () => {
    // A preference the store cannot read is not a failed open: the reader's own default is the answer.
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "reader_zoom"
        ? "rule:sideways"
        : name === "get_window_layout"
          ? "columns-3"
          : null,
    );
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    expect(view.props?.initialScale).toBe(1);
    expect(view.props?.initialFit).toBeNull();
    expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("100 %");
  });

  it("opens at 100 % and writes nothing when the work's zoom cannot be read", async () => {
    // S18: a read that failed is not a new zoom. The stored value has to survive for the next open, and
    // the reader is not handed a sentence for a preference the store could not recall.
    ipc.invoke.mockImplementation(async (name: string) => {
      if (name === "reader_zoom") throw new Error("the zoom could not be read");
      return name === "get_window_layout" ? "columns-3" : null;
    });
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() =>
      expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("100 %"),
    );
    expect(target.textContent).not.toContain("reader.failed");

    unmount(mounted as never);
    mounted = null;

    expect(
      ipc.invoke.mock.calls.filter(([name]) => name === "reader_remember_zoom"),
      "a zoom that could not be read is not a zoom to write back",
    ).toHaveLength(0);
  });

  it("publishes no zoom control in the bar while the work's zoom is being read", async () => {
    // S18: the bar must not name 100 % and then switch to the stored value. Until the store answers, the
    // reader publishes no view controls at all; once it answers — value or fallback — it publishes them.
    let answer: (stored: string | null) => void = () => {};
    ipc.invoke.mockImplementation((name: string) => {
      if (name === "reader_zoom") {
        return new Promise<string | null>((resolve) => {
          answer = resolve;
        });
      }
      return Promise.resolve(name === "get_window_layout" ? "columns-4" : null);
    });
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { bar } = render();

    await vi.waitFor(() => expect(publishedBar(bar).layout).toBe("columns-4"));
    await vi.waitFor(() => expect(view.mounts).toBe(1));
    expect(publishedBar(bar).viewControls).toBeNull();

    answer("percent:150");
    await vi.waitFor(() => expect(publishedBar(bar).viewControls).not.toBeNull());
    // The page view was already on screen when the answer arrived, so the stored value is applied through
    // the same handle the zoom control uses rather than waiting for a mount that already happened.
    expect(view.setScale).toHaveBeenCalledWith(1.5);
  });

  it("keeps a zoom chosen while the work's zoom is still being read, and writes the choice", async () => {
    // S18: the choice is the reader's even when the store's older answer arrives afterwards. The answer
    // must not re-adopt the work's zoom or be written back on close as if it were the choice.
    let answer: (stored: string | null) => void = () => {};
    ipc.invoke.mockImplementation((name: string) => {
      if (name === "reader_zoom") {
        return new Promise<string | null>((resolve) => {
          answer = resolve;
        });
      }
      return Promise.resolve(name === "get_window_layout" ? "columns-3" : null);
    });
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    // The document opens while the store is still answering, so the footer's control is usable.
    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    target.querySelector<HTMLButtonElement>(".foot .zoom-button")?.click();
    flushSync();
    Array.from(target.querySelectorAll<HTMLButtonElement>(".foot .zoom-menu .opt"))
      .find((option) => option.textContent?.trim() === "150 %")
      ?.click();
    flushSync();
    expect(view.setScale).toHaveBeenCalledWith(1.5);

    // The older stored answer arrives now.
    answer("percent:85");
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    // The choice wins: the control still names it, the stored value was never adopted, and closing writes
    // the choice rather than the late answer.
    expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("150 %");
    expect(view.setScale).not.toHaveBeenCalledWith(0.85);

    ipc.invoke.mockClear();
    unmount(mounted as never);
    mounted = null;

    await vi.waitFor(() =>
      expect(ipc.invoke.mock.calls.some(([name]) => name === "reader_remember_zoom")).toBe(true),
    );
    const write = ipc.invoke.mock.calls.find(([name]) => name === "reader_remember_zoom");
    expect(write?.[1]).toEqual({ id: entry.id, page: 0, zoom: "percent:150" });
  });

  it("reports a chosen zoom for this work, with the page it was reading, when the zoom changes", async () => {
    // S18: the zoom changes rarely, so it is written then — and never on a page turn, which does not
    // change the zoom at all.
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "reader_position"
        ? 141
        : name === "get_window_layout"
          ? "columns-3"
          : null,
    );
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    target.querySelector<HTMLButtonElement>(".foot .zoom-button")?.click();
    flushSync();
    Array.from(target.querySelectorAll<HTMLButtonElement>(".foot .zoom-menu .opt"))
      .find((option) => option.textContent?.trim() === "150 %")
      ?.click();
    flushSync();

    const write = ipc.invoke.mock.calls.find(([name]) => name === "reader_remember_zoom");
    expect(write?.[1]).toEqual({ id: entry.id, page: 141, zoom: "percent:150" });

    // A page turn is not a zoom change: it must not add a zoom write of its own.
    const writes = ipc.invoke.mock.calls.filter(([name]) => name === "reader_remember_zoom").length;
    const onPageChange = view.props?.onPageChange;
    if (typeof onPageChange !== "function") {
      throw new Error("the reader hands the page view its page-change handler");
    }
    onPageChange(142);
    flushSync();
    expect(
      ipc.invoke.mock.calls.filter(([name]) => name === "reader_remember_zoom").length,
      "a page turn does not change the zoom",
    ).toBe(writes);
  });

  it("closes without writing a zoom the reader did not choose", async () => {
    // S18: opening a work and closing it at the zoom the store already held is not a choice. Writing it
    // back on the way out is how a failed read used to replace the record with the default.
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "reader_zoom"
        ? "percent:150"
        : name === "get_window_layout"
          ? "columns-3"
          : null,
    );
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() =>
      expect(target.querySelector(".foot .zoom-button")?.textContent).toContain("150 %"),
    );
    expect(view.props?.initialScale).toBe(1.5);

    unmount(mounted as never);
    mounted = null;

    expect(
      ipc.invoke.mock.calls.filter(([name]) => name === "reader_remember_zoom"),
      "an untouched zoom is not written back",
    ).toHaveLength(0);
  });

  it("reports the chosen zoom on the way out, so the work opens there next time", async () => {
    // S18: closing is the other moment a CHOSEN zoom is written, so a reader who changed it and left
    // without changing it again still finds the work at that zoom.
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .zoom-button")).not.toBeNull());
    target.querySelector<HTMLButtonElement>(".foot .zoom-button")?.click();
    flushSync();
    Array.from(target.querySelectorAll<HTMLButtonElement>(".foot .zoom-menu .opt"))
      .find((option) => option.textContent?.trim() === "175 %")
      ?.click();
    flushSync();
    // The change itself writes; this test is about the close that follows it.
    ipc.invoke.mockClear();

    unmount(mounted as never);
    mounted = null;

    await vi.waitFor(() =>
      expect(ipc.invoke.mock.calls.some(([name]) => name === "reader_remember_zoom")).toBe(true),
    );
    const write = ipc.invoke.mock.calls.find(([name]) => name === "reader_remember_zoom");
    expect(write?.[1]).toEqual({ id: entry.id, page: 0, zoom: "percent:175" });
  });

  it("leaves the reader with Escape, naming the screen the shell says opened it", () => {
    // S17: *"Al hacer escape, se debe volver a la pagina Biblioteca o Inicio, dependiendo de donde se haya
    // abierto el lector"*. The reader never works the origin out for itself — the shell hands it the screen
    // that requested the document, and the reader reports it back with the way out.
    for (const origin of ["home", "library"] as const) {
      source.openReaderDocument.mockReturnValue(new Promise(() => {}));
      const { onClose } = render({}, { origin });

      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
      flushSync();

      expect(onClose, origin).toHaveBeenCalledWith(origin);
      unmount(mounted as never);
      mounted = null;
    }
  });

  // S10: the boards draw the vertical gutter only at four per row and full screen. At two and three the
  // reading area is the whole width and the paper centres with equal margins, so the number and its rail
  // are gone rather than moved.
  it("draws the vertical page gutter only at four per row and full screen", async () => {
    const cases = [
      ["columns-2", false],
      ["columns-3", false],
      ["columns-4", true],
      ["auto", true],
    ] as const;

    for (const [layout, shown] of cases) {
      ipc.invoke.mockImplementation(async (name: string) =>
        name === "get_window_layout" ? layout : null,
      );
      source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
      const { target } = render();

      await vi.waitFor(() => expect(view.props?.windowLayout).toBe(layout));
      expect(target.querySelector(".gutter") !== null, layout).toBe(shown);

      unmount(mounted as never);
      mounted = null;
    }
  });

  it("hands the page view the window's mode, and follows it when the window changes", async () => {
    // S11: `auto` resolves against the window's mode, which the reader cannot measure — it is the stored
    // choice. A maximise press while reading is a resize, and the mode is re-read rather than kept.
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "get_window_layout" ? "columns-2" : null,
    );
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    render();

    await vi.waitFor(() => expect(view.props?.windowLayout).toBe("columns-2"));

    ipc.invoke.mockImplementation(async (name: string) =>
      name === "get_window_layout" ? "auto" : null,
    );
    window.dispatchEvent(new Event("resize"));

    await vi.waitFor(() => expect(view.props?.windowLayout).toBe("auto"));
  });

  it("enters concentration from the footer's control: no bar, no footer, no gutter, real fullscreen", async () => {
    // S8/S10. The window goes to REAL fullscreen, which is a different state from the stored `auto` layout:
    // nothing here touches `set_window_layout`, and the chrome leaves while it is in force. Three per row is
    // the mode whose controls are the footer's (S17); the wide drawing's entry point is pinned in
    // `App.dom.test.ts`, where the bar that draws it is mounted.
    ipc.inTauri = true;
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target, onClose } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .concentrate")).not.toBeNull());
    // The page view is mounted once, and it is the one the reader keeps: concentration removes chrome, not
    // the page the reader is looking at.
    const pageView = target.querySelector(".stage");
    expect(pageView).not.toBeNull();
    expect(view.mounts).toBe(1);

    target.querySelector<HTMLButtonElement>(".foot .concentrate")?.click();
    flushSync();

    expect(target.querySelector(".gutter")).toBeNull();
    expect(target.querySelector(".foot")).toBeNull();
    expect(target.querySelector(".stage")).not.toBeNull();
    expect(view.mounts, "the page view is not rebuilt when the chrome leaves").toBe(1);
    // The one thing left is the way out, and it names itself.
    expect(target.querySelector(".concentration")?.textContent).toContain("reader.concentration");
    expect(target.querySelector(".concentration kbd")?.textContent).toBe("Esc");
    // The call travels through a dynamic import, so it lands a microtask after the state changes.
    await vi.waitFor(() => expect(fullscreen.set).toHaveBeenLastCalledWith(true));

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    flushSync();

    // The owner's own rule: the FIRST Escape only leaves concentration. The book stays open.
    expect(onClose).not.toHaveBeenCalled();
    expect(target.querySelector(".foot")).not.toBeNull();
    expect(target.querySelector(".concentration")).toBeNull();
    await vi.waitFor(() => expect(fullscreen.set).toHaveBeenLastCalledWith(false));
  });

  it("offers concentration disabled outside the desktop shell, like the window controls", async () => {
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .concentrate")).not.toBeNull());
    expect(target.querySelector<HTMLButtonElement>(".foot .concentrate")?.disabled).toBe(true);
  });

  it("leaves concentration from the pill's own control", async () => {
    ipc.inTauri = true;
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .concentrate")).not.toBeNull());
    target.querySelector<HTMLButtonElement>(".foot .concentrate")?.click();
    flushSync();

    const exit = target.querySelector<HTMLButtonElement>(".concentration button");
    expect(exit?.getAttribute("aria-label")).toBe("reader.exitConcentration");
    exit?.click();
    flushSync();

    expect(target.querySelector(".foot")).not.toBeNull();
    await vi.waitFor(() => expect(fullscreen.set).toHaveBeenLastCalledWith(false));
  });

  it("reveals the way out while the pointer moves and hides it after two still seconds", async () => {
    ipc.inTauri = true;
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .concentrate")).not.toBeNull());
    target.querySelector<HTMLButtonElement>(".foot .concentrate")?.click();
    flushSync();

    const pill = (): Element | null => target.querySelector(".concentration");
    // Entering is a movement of its own: the way out is visible at once.
    expect(pill()?.className).not.toContain("hidden");

    window.dispatchEvent(new Event("pointermove"));
    flushSync();
    expect(pill()?.className).not.toContain("hidden");

    await vi.waitFor(() => expect(pill()?.className).toContain("hidden"), {
      timeout: 3000,
      interval: 100,
    });
  });

  it("leaves fullscreen when the reader closes while concentrated", async () => {
    // D: concentration ends with the reader. A window left in fullscreen after the book closed would
    // hide the shell the reader is returning to.
    ipc.inTauri = true;
    windowMode("columns-3");
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .concentrate")).not.toBeNull());
    target.querySelector<HTMLButtonElement>(".foot .concentrate")?.click();
    flushSync();
    await vi.waitFor(() => expect(fullscreen.set).toHaveBeenLastCalledWith(true));

    unmount(mounted as never);
    mounted = null;

    await vi.waitFor(() => expect(fullscreen.set).toHaveBeenLastCalledWith(false));
  });

  it("lets the document go when the screen leaves, even if it settles afterwards", async () => {
    // The loader owns a worker and a transport. A screen replaced before the document arrived must not
    // keep them, and the answer that arrives late must be destroyed rather than handed to a dead screen.
    const destroy = vi.fn();
    let settle: (value: unknown) => void = () => {};
    source.openReaderDocument.mockReturnValue(
      new Promise((resolve) => {
        settle = resolve;
      }),
    );

    const { target } = render();
    unmount(mounted as never);
    mounted = null;

    settle({ document: {}, stats: { length: 1, requests: 1, bytes: 1 }, failed: () => null, destroy });
    await vi.waitFor(() => expect(destroy).toHaveBeenCalledTimes(1));
    expect(target.textContent).not.toContain("reader.opening");
  });
});

/**
 * S14 of `odd/tasks/ui-0.3.0.md`: the reading area and the footer measure what each board measures.
 *
 * The boards draw the page's margin to the window's edge once the gutter takes the left column (03 and 04
 * draw `padding: 16px 20px 16px 0`, because the margin is glued to the sheet), and they keep the footer the
 * same 38 px strip with the same 11 px figures at every width — full screen included, where the interface is
 * drawn on an 18 px root (L15). Those are the values that drift back without a test.
 */
describe("the reading area at each window mode", () => {
  afterEach(() => {
    window.document.documentElement.style.fontSize = "";
    window.document.documentElement.style.removeProperty("--fg-muted");
    window.document.documentElement.style.removeProperty("--fg-subtle");
  });

  /** Renders a reader in one mode, with a document that opened. */
  async function open(layout: WindowLayout): Promise<HTMLElement> {
    ipc.invoke.mockImplementation(async (name: string) =>
      name === "get_window_layout" ? layout : null,
    );
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    const { target } = render();
    await vi.waitFor(() => expect(view.props?.windowLayout).toBe(layout));
    return target;
  }

  /** The computed values of one element the screen drew. */
  function styleOf(element: Element | null): CSSStyleDeclaration {
    if (element === null) {
      throw new Error("the reader draws it");
    }
    return window.getComputedStyle(element);
  }

  it("stretches the pages' scroll surface over the whole reading area, margins included", async () => {
    // S19: the margins around the sheet belonged to the stage, which listens for nothing, so a wheel beside
    // the page did nothing at all. The stage takes the body's whole box now — the reading area, not the
    // reading column — and the page view fills it, so the box a wheel lands on anywhere in the area is the
    // surface. The column the fit measures is drawn inside, and stays the board's measure.
    const target = await open("columns-2");
    const stage = styleOf(target.querySelector(".stage"));

    expect(stage.position).toBe("absolute");
    expect(stage.top).toBe("0px");
    expect(stage.right).toBe("0px");
    expect(stage.bottom).toBe("0px");
    expect(stage.left).toBe("0px");
    // The box it is placed against: the reading area between the bar and the footer.
    expect(styleOf(target.querySelector(".body")).position).toBe("relative");
  });

  it("publishes the reading area's margin per the board: 20 px without a gutter, none beside it", async () => {
    // The board draws the sheet's side margin as 20 px, and none at the leading edge where the gutter's
    // column is glued to the paper (`03` and `04` draw `padding: 16px 20px 16px 0`). The page view turns the
    // values published here into the reading column it centres the sheet in: the measure caps it, the gutter
    // becomes the surface's leading padding, and the leading margin gives way to it.
    const cases: readonly (readonly [WindowLayout, string, string])[] = [
      ["columns-2", "20px", "0px"],
      ["columns-3", "20px", "0px"],
      ["columns-4", "0px", "56px"],
      ["auto", "0px", "88px"],
    ];

    for (const [layout, start, gutter] of cases) {
      const target = await open(layout);
      const frame = styleOf(target.querySelector(".frame"));

      expect(frame.getPropertyValue("--reading-pad-start").trim(), layout).toBe(start);
      expect(frame.getPropertyValue("--gutter").trim(), layout).toBe(gutter);
      // The widest the sheet's area may be: the measure the reading column is computed from.
      expect(frame.getPropertyValue("--measure").trim(), layout).toBe("1020px");

      unmount(mounted as never);
      mounted = null;
    }
  });

  it("draws a gutter column only where the board draws the gutter, and one reading column everywhere else", async () => {
    // S17's third defect. The frame declared a gutter track AND a reading track, so wherever the gutter's
    // element was not drawn — concentration, and also two and three per row — the stage was auto-placed into
    // the emptied first track: the reading column was 0 px wide and the reader drew nothing at all. The
    // owner's report was *"El modo concentracion esta ROTO. No renderiza nada"*, and this is the line.
    const cases: readonly (readonly [WindowLayout, string])[] = [
      ["columns-2", "minmax(0, 1fr)"],
      ["columns-3", "minmax(0, 1fr)"],
      ["columns-4", "56px minmax(0, 1fr)"],
      ["auto", "88px minmax(0, 1fr)"],
    ];

    for (const [layout, tracks] of cases) {
      const target = await open(layout);
      const gutter = target.querySelector(".gutter") !== null;

      expect(styleOf(target.querySelector(".frame")).gridTemplateColumns, layout).toBe(tracks);
      // The two drawings are the same fact seen twice: the column exists exactly where the element does.
      expect(gutter, layout).toBe(layout === "columns-4" || layout === "auto");

      unmount(mounted as never);
      mounted = null;
    }
  });

  it("keeps the page view on screen when concentration removes the gutter's column", async () => {
    // The same defect seen from the state that reported it: concentration stops drawing the gutter, which is
    // the frame's first cell. The page the reader is looking at is not chrome and must survive the change.
    ipc.inTauri = true;
    source.openReaderDocument.mockResolvedValue({ destroy: vi.fn(), stats: {}, document: {} });
    windowMode("columns-3");
    const { target } = render();

    await vi.waitFor(() => expect(target.querySelector(".foot .concentrate")).not.toBeNull());
    const before = styleOf(target.querySelector(".frame")).gridTemplateColumns;

    target.querySelector<HTMLButtonElement>(".foot .concentrate")?.click();
    flushSync();

    // One reading column, and the page view the reader already had is still the one inside it.
    expect(styleOf(target.querySelector(".frame")).gridTemplateColumns).toBe(before);
    expect(styleOf(target.querySelector(".frame")).gridTemplateColumns).toBe("minmax(0, 1fr)");
    expect(target.querySelector(".stage")).not.toBeNull();
    expect(view.mounts).toBe(1);
  });

  it("keeps the footer's strip and its figures at the board's sizes in full screen", async () => {
    // Full screen is read from farther away, so the shell draws the interface on an 18 px root (L15) and
    // every rem in the token layer grows with it. The footer is still the board's 38 px strip, and its
    // percentage is the strip's own 11 px: the board keeps both the same at every width. (The simulated
    // browser collapses a rem that arrives through a custom property, so this pins the figure rather than
    // observing the growth it is there to prevent.)
    window.document.documentElement.style.fontSize = "18px";
    const target = await open("auto");

    const foot = styleOf(target.querySelector(".foot"));
    expect(foot.height).toBe("38px");
    expect(foot.paddingLeft).toBe("14px");
    expect(styleOf(target.querySelector(".percent")).fontSize).toBe("11px");
  });

  it("measures the margin's rail and the footer's meter at the board's numbers", async () => {
    // Boards 03 and 04 draw the margin's rail 4 × 180 at four per row and 5 × 300 in full screen, two
    // pixels of corner each, and the progress meter 100 × 3 and 120 × 4. They are the two things that say
    // how far the reader is, so they grow with the mode rather than with a breakpoint.
    const cases: readonly (readonly [WindowLayout, string, string, string, string])[] = [
      ["columns-4", "4px", "180px", "100px", "3px"],
      ["auto", "5px", "300px", "120px", "4px"],
    ];

    for (const [layout, railWidth, railHeight, meterWidth, meterHeight] of cases) {
      const target = await open(layout);
      const rail = styleOf(target.querySelector(".rail"));

      expect(rail.width, layout).toBe(railWidth);
      expect(rail.height, layout).toBe(railHeight);
      expect(rail.borderRadius, layout).toBe("2px");

      const meter = styleOf(target.querySelector(".foot .meter"));
      expect(meter.width, layout).toBe(meterWidth);
      expect(meter.height, layout).toBe(meterHeight);

      unmount(mounted as never);
      mounted = null;
    }
  });

  it("draws the book's length in the muted tone the board names", async () => {
    // Board 04 puts the word «Páginas» in `--fg-muted` — seven to one over the field — and keeps
    // `--fg-subtle`, four to one, for marks nobody has to read. The token layer is not loaded in this
    // harness, so the two tones are supplied where the shell supplies them and the assertion pins the
    // choice between them.
    window.document.documentElement.style.setProperty("--fg-muted", "#a79fbb");
    window.document.documentElement.style.setProperty("--fg-subtle", "#7b7391");
    const target = await open("auto");

    expect(styleOf(target.querySelector(".total em")).color).toBe("#a79fbb");
  });
});
