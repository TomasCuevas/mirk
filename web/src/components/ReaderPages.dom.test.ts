import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import ReaderPages from "./ReaderPages.svelte";
// @ts-expect-error the component's own source text, which carries the stylesheet it ships with
import pagesSource from "./ReaderPages.svelte?raw";
import {
  PAGE_STACK_PADDING,
  ReaderPagesError,
  type ReaderDocument,
  type ReaderPage,
  type ReaderRenderOptions,
} from "../lib/reader-pages";
import type { WindowLayout } from "../lib/window";
/**
 * The continuous page view, in a simulated browser.
 *
 * The arithmetic — which pages a window names, what a zoom does to it, when a canvas is released — is
 * pinned without a DOM in `web/src/lib/reader-pages.test.ts`. What only a mounted component can answer
 * is asked here: does a canvas exist for exactly those pages, does a scroll cancel the render that left
 * the window, does a zoom press redraw at the new size, and does the interface state its loading and its
 * failures instead of showing an empty page.
 *
 * The document is a fake with pdf.js's three behaviours, so nothing here loads a PDF, starts a worker or
 * paints anything: a test that needed a real PDF would be testing pdf.js, not this component.
 */

const SIZE = { width: 300, height: 400 };

/**
 * The component's own stylesheet, installed where the cascade can see it.
 *
 * The Svelte plugin emits a component's CSS as a separate module and this project's test setup stubs CSS
 * modules, so there is no stylesheet behind `getComputedStyle` in a `.dom.test.ts`: a geometry assertion
 * would read the inherited value and pass over a page drawn wrong. The stylesheet the webview loads is the
 * one in the component file, so installing exactly that text makes the cascade answer here the way it does
 * in the application.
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

installStyles(pagesSource);

/**
 * The computed style of one element the page view drew.
 *
 * It needs the stylesheet installed above: the Svelte plugin emits the component's CSS as a module this
 * harness stubs, so without that text a geometry assertion would read the inherited value and pass over an
 * element drawn wrong.
 */
function styleOf(element: Element | null): CSSStyleDeclaration {
  if (element === null) {
    throw new Error("the page view draws it");
  }
  return window.getComputedStyle(element);
}

/** One rule of the component's own stylesheet, as written. */
interface StyleRule {
  readonly selector: string;
  readonly body: string;
}

/**
 * Every rule in the component's `<style>` block whose selector names `name`.
 *
 * The stylesheet is read as text on purpose, for the rules no simulated browser can answer: happy-dom lays
 * nothing out, has no user-agent outline and does not resolve `inset`, so the look of the surface would pass
 * over the ring the webview draws and over the box the reading area claims.
 */
function rulesFor(source: string, name: string): StyleRule[] {
  const block = /<style>([\s\S]*?)<\/style>/.exec(source);
  if (block === null) {
    throw new Error("the component's styles live in its <style> block");
  }
  const rules: StyleRule[] = [];
  const text = block[1].replace(/\/\*[\s\S]*?\*\//g, "");
  for (const match of text.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const selector = match[1].trim();
    if (selector.includes(name)) rules.push({ selector, body: match[2].trim() });
  }
  return rules;
}

/** One rule's declarations, by property. */
function declarationsOf(body: string): Record<string, string> {
  const declarations: Record<string, string> = {};
  for (const part of body.split(";")) {
    const [property, ...value] = part.split(":");
    if (property === undefined || value.length === 0) continue;
    const name = property.trim();
    if (name === "") continue;
    declarations[name] = value.join(":").trim();
  }
  return declarations;
}

interface RenderCall {
  readonly page: number;
  /** The scale pdf.js was asked to draw at, after the device pixel ratio. */
  readonly scale: number;
  readonly client: HTMLCanvasElement | null | undefined;
  readonly canvasWidth: number;
  readonly canvasHeight: number;
  cancelled: boolean;
}

interface WaitingRender {
  readonly page: number;
  readonly finish: (error?: Error) => void;
}

interface FakeWorld {
  readonly document: ReaderDocument;
  readonly renders: RenderCall[];
  readonly cleanups: number[];
  /** Every page the component asked for, in order: measurement and rendering both. */
  readonly asked: number[];
  /** The most renders that were running at the same time. */
  mostActive(): number;
  /** Pages that were asked to draw while a render for the same page was still running. */
  readonly overlaps: number[];
  /** How many renders are still waiting for the test to end them. */
  waiting(): number;
  /** Ends every render that is waiting. */
  finish(): void;
  /** Ends the first waiting render of one page. */
  finishPage(page: number): void;
}

/**
 * A document of equal pages, with the three behaviours the reader uses.
 *
 * `pending` keeps every render unfinished until the test ends it, which is how a cancellation can be
 * observed: `cancel()` only marks the render, exactly as pdf.js does, because a render task that is asked
 * to stop keeps running for a while and settles its promise later. `failOnce` makes one page refuse its
 * first draw; `badSize` makes one page report a zero width; `gate` holds every `getPage` until it is
 * opened, so the measuring state is observable.
 *
 * It records the two facts a canvas handover can violate: how many renders ran at once, and whether a
 * page was asked to draw while its previous render was still running (a reused canvas).
 */
function fakeDocument(
  options: {
    pages?: number;
    pending?: boolean;
    failOnce?: number;
    badSize?: number;
    gate?: Promise<void>;
    /** Only pages at or after this number wait for `gate`; earlier ones answer at once. */
    gateFrom?: number;
    /** One page's real size; every other page is the default 300x400 portrait. */
    sizeFor?: (page: number) => { width: number; height: number };
  } = {},
): FakeWorld {
  const pageCount = options.pages ?? 4;
  const renders: RenderCall[] = [];
  const cleanups: number[] = [];
  const asked: number[] = [];
  const waiting: WaitingRender[] = [];
  const overlaps: number[] = [];
  const activePages = new Set<number>();
  const attempts = new Map<number, number>();
  let active = 0;
  let mostActive = 0;

  const sizeOf = (pageNumber: number): { width: number; height: number } => {
    if (pageNumber === options.badSize) return { width: 0, height: SIZE.height };
    return options.sizeFor?.(pageNumber) ?? SIZE;
  };

  // pdf.js answers the SAME page object for repeated `getPage` calls; a fake that returns a new one per
  // call cannot see an ownership bug where two documents' pages for one number are confused.
  const pageObjects = new Map<number, ReaderPage>();

  const pageFor = (pageNumber: number): ReaderPage => {
    const cached = pageObjects.get(pageNumber);
    if (cached !== undefined) return cached;

    const page: ReaderPage = {
      getViewport: ({ scale }) => {
        const size = sizeOf(pageNumber);
        return { width: size.width * scale, height: size.height * scale };
      },
      render: (request: ReaderRenderOptions) => {
        const attempt = (attempts.get(pageNumber) ?? 0) + 1;
        attempts.set(pageNumber, attempt);
        if (activePages.has(pageNumber)) overlaps.push(pageNumber);
        activePages.add(pageNumber);
        active += 1;
        mostActive = Math.max(mostActive, active);

        const call: RenderCall = {
          page: pageNumber,
          scale: request.viewport.width / sizeOf(pageNumber).width,
          client: request.canvas,
          canvasWidth: request.canvas?.width ?? 0,
          canvasHeight: request.canvas?.height ?? 0,
          cancelled: false,
        };
        renders.push(call);

        let settleDraw: ((error: Error | null) => void) | null = null;
        const promise = new Promise<void>((resolve, reject) => {
          settleDraw = (error) => (error === null ? resolve() : reject(error));
        });
        let finished = false;
        const finish = (error?: Error): void => {
          if (finished) return;
          finished = true;
          active -= 1;
          activePages.delete(pageNumber);
          settleDraw?.(error ?? null);
        };

        if (options.failOnce === pageNumber && attempt === 1) {
          finish(new ReaderPagesError("the page stream is broken"));
        } else if (options.pending === true) {
          waiting.push({ page: pageNumber, finish });
        } else {
          // A real render settles on a later turn, never inside `render()`. Keeping that shape here is what
          // stops this suite from proving anything with a synchronously-finished fake.
          queueMicrotask(() => finish());
        }

        return {
          promise,
          // Only asks the render to stop. The promise settles when the render actually ends.
          cancel: () => {
            call.cancelled = true;
          },
        };
      },
      cleanup: () => {
        cleanups.push(pageNumber);
      },
    };

    pageObjects.set(pageNumber, page);
    return page;
  };

  return {
    document: {
      numPages: pageCount,
      getPage: async (pageNumber: number) => {
        asked.push(pageNumber);
        if (options.gateFrom === undefined || pageNumber >= options.gateFrom) await options.gate;
        return pageFor(pageNumber);
      },
    },
    renders,
    cleanups,
    asked,
    mostActive: () => mostActive,
    overlaps,
    waiting: () => waiting.length,
    finish: () => {
      for (const entry of waiting.splice(0)) entry.finish();
    },
    finishPage: (page: number) => {
      const index = waiting.findIndex((entry) => entry.page === page);
      if (index === -1) throw new Error(`page ${page} has no render waiting`);
      const [entry] = waiting.splice(index, 1);
      entry.finish();
    },
  };
}

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (component !== null) {
    unmount(component);
    component = null;
  }
  window.document.body.innerHTML = "";
});

/**
 * Mounts the reader with a one-device-pixel ratio and no overscan, so the arithmetic in the assertions is
 * the arithmetic of the test and not of the machine it runs on.
 */
/** Every zoom level the page view reported, newest last. The controls live in the reader's bar. */
let zooms: number[] = [];

/** Zooms through the component's own handle, which is what the reader's bar calls. */
function zoom(direction: "in" | "out"): void {
  (component as unknown as { zoomBy: (d: "in" | "out") => void }).zoomBy(direction);
  flushSync();
}

/** Applies a fit rule through the handle the footer's zoom control calls. */
function fit(rule: "page" | "width" | "auto"): void {
  (component as unknown as { fitTo: (r: "page" | "width" | "auto") => void }).fitTo(rule);
  flushSync();
}

/** Names an absolute zoom through the handle the percentage ladder calls. */
function zoomTo(percent: number): void {
  (component as unknown as { setScale: (value: number) => void }).setScale(percent / 100);
  flushSync();
}

function mountReader(
  document: ReaderDocument,
  props: {
    maxWindowPages?: number;
    overscan?: number;
    onPageChange?: (page: number) => void;
    jumpToPage?: number | null;
    initialPage?: number;
    /** The zoom the view was told to start at, and whether it may fit itself to the area (S17). */
    initialScale?: number;
    initialFit?: "page" | "width" | "auto" | null;
    /** The window's mode, which `auto` resolves against (S11). */
    windowLayout?: WindowLayout;
  } = {},
): HTMLElement {
  zooms = [];
  const target = window.document.createElement("div");
  window.document.body.appendChild(target);
  component = mount(ReaderPages, {
    target,
    props: {
      document,
      pixelRatio: 1,
      overscan: props.overscan ?? 0,
      maxWindowPages: props.maxWindowPages ?? 2,
      onPageChange: props.onPageChange,
      jumpToPage: props.jumpToPage ?? null,
      initialPage: props.initialPage ?? 0,
      initialScale: props.initialScale,
      initialFit: props.initialFit,
      windowLayout: props.windowLayout ?? "auto",
      onScaleChange: (value: number) => zooms.push(value),
      },
  });
  flushSync();
  return target;
}

/** Lets the measuring, the layout and the render bookkeeping settle, then flushes the DOM. */
async function settle(): Promise<void> {
  for (let turn = 0; turn < 8; turn += 1) {
    await Promise.resolve();
    flushSync();
  }
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

/** Ends every waiting render, including the ones the model starts as a result, until nothing waits. */
async function finishAll(world: FakeWorld): Promise<void> {
  for (let round = 0; round < 8; round += 1) {
    if (world.waiting() === 0) return;
    world.finish();
    await settle();
  }
}

/**
 * Gives the scroller a viewport height and a scroll offset, then reports a scroll.
 *
 * happy-dom lays nothing out, so `clientHeight` and `scrollTop` are 0 unless the test says otherwise.
 * Both are defined on the element itself, which is also what lets the zoom test read back the offset the
 * component restored.
 */
function scrollTo(target: HTMLElement, scrollTop: number, viewportHeight = 400): HTMLElement {
  const scroller = target.querySelector<HTMLElement>(".scroller");
  if (scroller === null) throw new Error("the reader has no scroller");
  Object.defineProperty(scroller, "clientHeight", { configurable: true, value: viewportHeight });
  Object.defineProperty(scroller, "scrollTop", {
    configurable: true,
    writable: true,
    value: scrollTop,
  });
  scroller.dispatchEvent(new Event("scroll"));
  flushSync();
  return scroller;
}

/**
 * Gives the reading area the size it has on screen, then reports a scroll.
 *
 * happy-dom lays nothing out, and the reading area's size is the whole input of the fit rules: the width the
 * reading column has (the surface is stretched over the whole area, so its own width is the window's) and the
 * height between the bar and the footer. Both are defined on the element that owns them, which is also what
 * lets the assertions read back the scale and the offset the component chose.
 */
function measureColumn(
  target: HTMLElement,
  width: number,
  height: number,
  scrollTop = 0,
): HTMLElement {
  const scroller = target.querySelector<HTMLElement>(".scroller");
  if (scroller === null) throw new Error("the reader has no scroller");
  const column = target.querySelector<HTMLElement>(".column");
  if (column === null) throw new Error("the reader has no reading column");
  Object.defineProperty(column, "clientWidth", { configurable: true, value: width });
  Object.defineProperty(scroller, "clientHeight", { configurable: true, value: height });
  Object.defineProperty(scroller, "scrollTop", {
    configurable: true,
    writable: true,
    value: scrollTop,
  });
  scroller.dispatchEvent(new Event("scroll"));
  flushSync();
  return scroller;
}

function pagesOnScreen(target: HTMLElement): string[] {
  return Array.from(target.querySelectorAll("[data-page]")).map(
    (slot) => slot.getAttribute("data-page") ?? "",
  );
}

function slotOf(target: HTMLElement, page: number): HTMLElement | null {
  return target.querySelector<HTMLElement>(`[data-page="${page}"]`);
}

function button(target: HTMLElement, label: string): HTMLButtonElement {
  const found = target.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);
  if (found === null) throw new Error(`there is no ${label} control`);
  return found;
}

describe("the continuous page view", () => {
  it("says it is measuring before it can draw, then draws the first page", async () => {
    let open: () => void = () => {};
    const gate = new Promise<void>((resolve) => {
      open = resolve;
    });
    const world = fakeDocument({ gate });

    const target = mountReader(world.document);

    expect(target.querySelector("canvas")).toBeNull();
    expect(target.textContent).toContain("Measuring");
    expect(world.renders).toEqual([]);

    open();
    await settle();

    expect(target.querySelectorAll("canvas")).toHaveLength(1);
    expect(pagesOnScreen(target)).toEqual(["1"]);
    expect(world.renders[0]).toMatchObject({ page: 1, scale: 1, canvasWidth: 300, canvasHeight: 400 });
  });

  it("draws the page a resume lands on, whose canvas exists only after the window that names it", async () => {
    // A resume writes its scroll offset from inside an effect, so the slots for the page it lands on are
    // created in the flush AFTER the window that names them. The window is then applied once with no
    // canvas for any of its pages, and the same view is applied a second time once the slots exist.
    // Without that second application the reader resumed on exactly the right page and drew nothing:
    // the page view had asked to draw into a canvas that did not exist yet and remembered it as a
    // failure nothing retried, which no first-open measurement can catch.
    const world = fakeDocument({ pages: 12, pending: true });

    const target = mountReader(world.document, { initialPage: 9 });
    await settle();

    // The resumed page is in the window...
    expect(pagesOnScreen(target)).toContain("10");
    expect(slotOf(target, 10)?.querySelector("canvas")).not.toBeNull();

    // ...and it was asked to draw into a real canvas. A call carrying no canvas is the failure the
    // second application exists to cure, and the page it belongs to would stay blank forever.
    const resumed = world.renders.filter((call) => call.page === 10);
    expect(resumed.length).toBeGreaterThan(0);
    expect(resumed.filter((call) => call.client === null || call.client === undefined)).toEqual([]);
  });

  it("reports the first page on screen as the reader scrolls, so the margin can follow", async () => {
    // The margin's number is this report. If it stopped arriving at a scroll, the reader would be told they
    // are on page one for the whole book — which is what a number that never changes looked like.
    const world = fakeDocument();
    const seen: number[] = [];
    const target = mountReader(world.document, { onPageChange: (page) => seen.push(page) });
    await settle();

    // Nothing is reported before the reader scrolls: the screen already knows the page it opened at.
    expect(seen).toEqual([]);

    scrollTo(target, 460, 400);
    await settle();

    const first = Number(pagesOnScreen(target)[0]);
    expect(seen.at(-1)).toBe(first - 1);
    expect(seen.at(-1)).toBeGreaterThan(0);
  });

  it("turns one page at a time under Fit Page instead of scrolling through the sheet", async () => {
    // The owner's rule: a fitted page has nowhere to scroll, so a wheel gesture is a page turn. Under the
    // other rules the sheet is taller than the window and scrolling is the only way to read it.
    const world = fakeDocument();
    const seen: number[] = [];
    const target = mountReader(world.document, { onPageChange: (page) => seen.push(page) });
    await settle();

    (component as unknown as { fitTo: (mode: "page") => void }).fitTo("page");
    await settle();

    const scroller = target.querySelector<HTMLElement>(".scroller");
    if (scroller === null) throw new Error("no scroller");
    scroller.dispatchEvent(new WheelEvent("wheel", { deltaY: 120, bubbles: true, cancelable: true }));
    await settle();

    expect(pagesOnScreen(target)[0]).toBe("2");
    expect(seen.at(-1)).toBe(1);

    // The cooldown that keeps one inertial flick from turning three pages also holds for a test: wait it out.
    await new Promise((resolve) => setTimeout(resolve, 220));
    scroller.dispatchEvent(new WheelEvent("wheel", { deltaY: -120, bubbles: true, cancelable: true }));
    await settle();

    expect(pagesOnScreen(target)[0]).toBe("1");
  });

  it("turns one page at a time with the vertical arrows under Fit Page, and scrolls under the others", async () => {
    // S17: the owner's second defect — *"Cuando se esta en modo 'Ajustar a la pagina', al desplazarse con
    // las flechas, se debe pasar entre paginas, no ir haciendo scroll... poco a poco"*. A fitted page has
    // nowhere to scroll, so the arrows do what the wheel already did; under a fit that leaves the sheet
    // taller than the area, scrolling is the honest behaviour and the keys stay the browser's.
    const world = fakeDocument();
    const seen: number[] = [];
    const target = mountReader(world.document, { onPageChange: (page) => seen.push(page) });
    await settle();

    (component as unknown as { fitTo: (mode: "page") => void }).fitTo("page");
    await settle();

    const scroller = target.querySelector<HTMLElement>(".scroller");
    if (scroller === null) throw new Error("no scroller");
    const press = (key: string): boolean => {
      const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
      scroller.dispatchEvent(event);
      return event.defaultPrevented;
    };

    expect(press("ArrowDown"), "the scroller handles it, so the browser does not").toBe(true);
    await settle();
    expect(pagesOnScreen(target)[0]).toBe("2");
    expect(seen.at(-1)).toBe(1);

    expect(press("ArrowUp")).toBe(true);
    await settle();
    expect(pagesOnScreen(target)[0]).toBe("1");

    (component as unknown as { fitTo: (mode: "width") => void }).fitTo("width");
    await settle();

    expect(press("ArrowDown"), "a taller sheet is scrolled, not turned").toBe(false);
    await settle();
    expect(pagesOnScreen(target)[0]).toBe("1");
  });

  it("draws at the scale it was handed, and does not fit a page it was given no rule for", async () => {
    // S17: the reader opens pinned at 100 %, so the page view is handed a scale and no rule — and a fit
    // pass would immediately replace the reader's own choice with whatever the area implies.
    const world = fakeDocument();
    const target = mountReader(world.document, { initialScale: 1.5, initialFit: null });
    await settle();
    measureColumn(target, 300, 400);
    await settle();

    expect(world.renders[0]).toMatchObject({ page: 1, scale: 1.5 });
    expect(world.renders[0].canvasWidth).toBe(450);
    // …and nothing re-fits it once the pages are measured: a pinned scale is the reader's, and a fit pass
    // over it would be the reader's own choice replaced by the area's.
    expect(zooms.at(-1)).toBe(1.5);
    expect(world.renders.every((call) => call.scale === 1.5)).toBe(true);
  });

  it("brings a page to the top of the viewport when the screen asks for it", async () => {
    // Jumping is the only way to move without scrolling, and the control that asks for it sends a
    // zero-based page here: page three is index two.
    const world = fakeDocument();
    const target = mountReader(world.document, { jumpToPage: 2 });
    await settle();

    expect(pagesOnScreen(target)[0]).toBe("3");
  });

  it("holds the focus once the document is on screen, so the keys page it without a click", async () => {
    // S19, the owner's first defect: *"Inmediatamente quiero navegar por las paginas utilizando las flechas
    // del teclado pero nada. Tengo que hacer click sobre la pagina en si y ahi si me deja navegar"*. The
    // scroller is the element with the overflow and the keydown listener, so it has to be the one holding
    // the focus when the document appears — otherwise the keys go to whatever held it before.
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();

    expect(target.querySelector(".scroller")).not.toBeNull();
    expect(document.activeElement).toBe(target.querySelector(".scroller"));

    // And the keys work where the focus is: a fitted page turns for a press at the focused element, with no
    // click on the paper in between.
    fit("page");
    await settle();
    const press = new KeyboardEvent("keydown", {
      key: "ArrowDown",
      bubbles: true,
      cancelable: true,
    });
    (document.activeElement as HTMLElement).dispatchEvent(press);
    await settle();

    expect(press.defaultPrevented).toBe(true);
    expect(pagesOnScreen(target)[0]).toBe("2");
  });

  it("leaves the focus in the field the reader is typing in", async () => {
    // The other half of the rule: the reading area takes the focus when it opens, not when the reader is in
    // the middle of something. The page field is where the keys belong, and a surface that pulled the focus
    // out of it would swallow what the reader types.
    const field = window.document.createElement("input");
    window.document.body.append(field);
    field.focus();

    const world = fakeDocument();
    mountReader(world.document);
    await settle();

    expect(document.activeElement).toBe(field);
  });

  it("leaves the focus in the zoom menu while it is open", async () => {
    // The same rule for the menu: an open control has said the keys are its own, so the surface waits for it
    // to close instead of taking the keys out from under the choice being made.
    const control = window.document.createElement("button");
    control.setAttribute("aria-haspopup", "listbox");
    control.setAttribute("aria-expanded", "true");
    window.document.body.append(control);
    control.focus();

    const world = fakeDocument();
    mountReader(world.document);
    await settle();

    expect(document.activeElement).toBe(control);
  });

  it("names the reader region and every page for assistive technology", async () => {
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();

    expect(target.querySelector(".reader")?.getAttribute("aria-label")).toBe("Document pages");
    expect(target.querySelector(".scroller")?.getAttribute("role")).toBe("region");
    const canvas = target.querySelector("canvas");
    expect(canvas?.getAttribute("role")).toBe("img");
    expect(canvas?.getAttribute("aria-label")).toBe("Page 1");
  });

  it("keeps every page the viewport touches, and queues the draws past the render bound", async () => {
    const world = fakeDocument({ pending: true });

    const target = mountReader(world.document, { maxWindowPages: 2 });
    await settle();
    // The whole document fits the tall viewport; the page budget may not hide any of it.
    scrollTo(target, 0, 1672);
    await settle();

    expect(pagesOnScreen(target)).toEqual(["1", "2", "3", "4"]);
    // Only the render bound runs at once; the rest wait their turn instead of disappearing.
    expect(world.renders.map((call) => call.page)).toEqual([1, 2]);
    expect(world.mostActive()).toBeLessThanOrEqual(2);
    expect(target.textContent).toContain("Waiting to draw page 3");
    expect(target.textContent).toContain("Pages 1–4 of 4");

    await finishAll(world);

    expect(world.renders.map((call) => call.page)).toEqual([1, 2, 3, 4]);
    expect(world.mostActive()).toBeLessThanOrEqual(2);
    expect(world.overlaps).toEqual([]);
    expect(target.textContent).not.toContain("Waiting to draw");
    expect(target.querySelectorAll(".page-loading")).toHaveLength(0);
  });

  it("starts the next page only after the cancelled render has really stopped", async () => {
    const world = fakeDocument({ pending: true });

    const target = mountReader(world.document);
    await settle();
    scrollTo(target, 0, 400);
    await settle();
    expect(world.renders.map((call) => call.page)).toEqual([1]);

    scrollTo(target, 900, 400);
    await settle();

    // Pages 3 and 4 are the window now. Page 1's render was cancelled but has not stopped, so it still
    // holds a slot: only page 3 may start, and page 4 waits its turn.
    expect(pagesOnScreen(target)).toEqual(["3", "4"]);
    expect(world.renders.map((call) => call.page)).toEqual([1, 3]);
    expect(world.renders[0].cancelled).toBe(true);
    expect(target.textContent).toContain("Waiting to draw page 4");

    world.finishPage(1);
    await settle();

    expect(world.renders.map((call) => call.page)).toEqual([1, 3, 4]);
    expect(world.mostActive()).toBeLessThanOrEqual(2);
    expect(world.overlaps).toEqual([]);
  });

  it("does not reuse a page's canvas while its previous render is still settling", async () => {
    const world = fakeDocument({ pending: true });

    mountReader(world.document);
    await settle();
    expect(world.renders).toHaveLength(1);

    zoom("in");
    await settle();

    // The old render is cancelled but still running: the same canvas must not be drawn into again yet.
    expect(world.renders).toHaveLength(1);
    expect(world.renders[0].cancelled).toBe(true);

    world.finishPage(1);
    await settle();

    expect(world.renders).toHaveLength(2);
    expect(world.renders[1]).toMatchObject({ page: 1, scale: 1.25, canvasWidth: 375 });
    // The same canvas element is reused, but only after the old render stopped.
    expect(world.renders[1].client).toBe(world.renders[0].client);
    expect(world.overlaps).toEqual([]);
    expect(world.mostActive()).toBe(1);
  });

  it("releases the canvas and the page resources the evicted page no longer needs", async () => {
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();
    const firstCanvas = target.querySelector<HTMLCanvasElement>('canvas[aria-label="Page 1"]');
    expect(firstCanvas).not.toBeNull();

    scrollTo(target, 900, 400);
    await settle();

    expect(pagesOnScreen(target)).toEqual(["3", "4"]);
    expect(world.cleanups).toContain(1);
    // The canvas left the document with its slot, so the buffer went with it.
    expect(target.querySelector('canvas[aria-label="Page 1"]')).toBeNull();
  });

  it("zooms with accessible controls and redraws the pages at the new scale", async () => {
    const world = fakeDocument();

    mountReader(world.document);
    await settle();
    expect(zooms.at(-1)).toBe(1);

    zoom("in");
    await settle();

    expect(world.renders.map((call) => [call.page, call.scale])).toEqual([
      [1, 1],
      [1, 1.25],
    ]);
    expect(world.renders[1].canvasWidth).toBe(375);
    expect(zooms.at(-1)).toBe(1.25);

    zoom("out");
    zoom("out");
    await settle();

    // 125% back to 100%, then one more step out: 80%.
    expect(world.renders.at(-1)).toMatchObject({ page: 1, scale: 0.8, canvasWidth: 240 });
    expect(zooms.at(-1)).toBeCloseTo(0.8);
  });

  it("stops at the zoom bounds instead of offering a press that does nothing", async () => {
    const world = fakeDocument();

    mountReader(world.document);
    await settle();

    for (let press = 0; press < 12; press += 1) zoom("out");
    await settle();

    expect(zooms.at(-1)).toBeCloseTo(0.5);
    const atFloor = zooms.length;
    zoom("out");
    await settle();
    expect(zooms.length, "a press at the floor does nothing").toBe(atFloor);

    for (let press = 0; press < 20; press += 1) zoom("in");
    await settle();

    expect(zooms.at(-1)).toBeCloseTo(4);
    const atCeiling = zooms.length;
    zoom("in");
    await settle();
    expect(zooms.length, "a press at the ceiling does nothing").toBe(atCeiling);
  });

  it("keeps the reading position when the zoom changes", async () => {
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();
    const scroller = scrollTo(target, 624, 400);
    await settle();

    zoom("in");
    await settle();

    // The stack's 16 px padding is part of the layout, so page 2 runs 440–840 at 100% and 624 is 46% down
    // it. At 125% page 2 starts at 540 and is 500 CSS pixels tall: 540 + 0.46 × 500 = 770.
    expect(scroller.scrollTop).toBe(770);
  });

  it("fills the reading column under Fit Width, and shows the whole page under Fit Page", async () => {
    // S11: the two fitted rules answer two different questions. `width` makes the sheet exactly as wide as
    // the column and lets it be taller than the area; `page` brings both dimensions inside it, padding
    // included, so a fitted page has nothing left to scroll.
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();

    // Full screen's automatic rule is the width: a 300-point page in a 240 px column.
    measureColumn(target, 240, 300);
    await settle();

    expect(zooms.at(-1)).toBeCloseTo(240 / 300, 10);
    expect(Number.parseFloat(slotOf(target, 1)?.style.width ?? "0")).toBeCloseTo(240, 6);

    fit("page");
    await settle();

    // (300 − 2 × the stack's padding) / 400, which is the height's answer, and 300 × it wide.
    const whole = (300 - 2 * PAGE_STACK_PADDING) / 400;
    expect(zooms.at(-1)).toBeCloseTo(whole, 10);
    expect(Number.parseFloat(slotOf(target, 1)?.style.width ?? "0")).toBeCloseTo(
      300 * whole,
      6,
    );
  });

  it("keeps the reading position when the fit rule changes", async () => {
    // The rule is a way of looking at the page, not a jump: a percentage pins the scale here, so the only
    // thing that moves the reader is the rule change — and nothing may move them.
    const world = fakeDocument();

    const target = mountReader(world.document, { windowLayout: "columns-2" });
    await settle();

    zoomTo(100);
    const scroller = scrollTo(target, 624, 400);
    await settle();
    expect(zooms.at(-1)).toBe(1);

    // The column's width arrives with the window's measurement, and the reader picks Fit Page: 240/300 is
    // 0.8. Page 2 was at 46 % of itself at 624; at 0.8 it starts at 360 and is 320 tall, so 360 + 0.46 ×
    // 320 = 507.2.
    measureColumn(target, 240, 400, 624);
    await settle();
    fit("page");
    await settle();

    expect(zooms.at(-1)).toBeCloseTo(0.8, 10);
    expect(scroller.scrollTop).toBeCloseTo(507.2, 6);
  });

  it("re-evaluates the automatic fit when the reading area changes", async () => {
    // The bug the owner felt as "el automático está roto": a scale computed once and kept after the window
    // resized. The rule is the same at both sizes — it is the answer that has to follow the area.
    const world = fakeDocument();

    const target = mountReader(world.document, { windowLayout: "columns-4" });
    await settle();

    measureColumn(target, 240, 300);
    await settle();
    expect(zooms.at(-1)).toBeCloseTo(240 / 300, 10);

    measureColumn(target, 300, 300);
    await settle();
    expect(zooms.at(-1)).toBeCloseTo(300 / 300, 10);
  });

  it("keeps the whole page under the automatic fit of a narrow window", async () => {
    // S11: two and three per row are the narrow modes, so their automatic rule is the whole page — not the
    // column's width with the sheet taller than the area.
    const world = fakeDocument();

    const target = mountReader(world.document, { windowLayout: "columns-2" });
    await settle();

    measureColumn(target, 240, 300);
    await settle();

    const whole = (300 - 2 * PAGE_STACK_PADDING) / 400;
    expect(zooms.at(-1)).toBeCloseTo(whole, 10);
    expect(Number.parseFloat(slotOf(target, 1)?.style.width ?? "0")).toBeCloseTo(
      300 * whole,
      6,
    );
  });

  it("fits the sheet to the reading column, not to the surface stretched over the margins", async () => {
    // The trap this view already paid for, in its second shape. The scroll surface covers the whole reading
    // area now (S19), so its own width is the window's; a fit that read it would draw the sheet as wide as
    // the window — margins included — and the page would grow with the surface that contains it, the fixed
    // point that made a resize change nothing.
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();

    const scroller = target.querySelector<HTMLElement>(".scroller");
    if (scroller === null) throw new Error("the reader has no scroller");
    Object.defineProperty(scroller, "clientWidth", { configurable: true, value: 1600 });
    // The surface is as wide as the window; the column is the reading measure. Only the second may be read.
    measureColumn(target, 240, 300);
    await settle();

    expect(zooms.at(-1)).toBeCloseTo(240 / 300, 10);
  });

  it("owns the reading area's margins, so a wheel beside the page is a wheel on the surface", async () => {
    // S19, the owner's third defect: *"si tengo el cursor por fuera de este recuadro y quiero hacer scroll,
    // el scroll no funciona"*. The margins around the sheet belonged to an element that listens for nothing;
    // they are the surface's own geometry now — the gutter's column as its leading padding, the sheet's
    // margins inside the field it centres — so the box a wheel lands on anywhere in the reading area is the
    // scroller.
    //
    // happy-dom lays nothing out and cannot hit-test, so the rules that make the margin part of the surface
    // are what is pinned here, and the gesture is performed on the box they describe.
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();

    const scroller = styleOf(target.querySelector(".scroller"));
    const field = styleOf(target.querySelector(".field"));
    const column = styleOf(target.querySelector(".column"));

    // The sheet's margins are inside the surface, not outside it…
    expect(column.marginInlineStart).toBe("20px");
    expect(column.marginInlineEnd).toBe("20px");
    // …the field the sheet sits in is capped at the reading measure, never at the surface's width…
    expect(field.maxWidth).toBe("100%");
    // …and the gutter's column, where the screen draws one, is the surface's own leading padding.
    expect(scroller.paddingInlineStart).toBe("0px");

    target.style.setProperty("--gutter", "56px");
    target.style.setProperty("--measure", "1020px");
    target.style.setProperty("--reading-pad-start", "0px");
    expect(scroller.paddingInlineStart).toBe("56px");
    expect(field.maxWidth).toBe("1020px");
    expect(column.marginInlineStart).toBe("0px");

    // The margin is this element's box, so a fitted page turns for a wheel anywhere on it.
    fit("page");
    await settle();
    target
      .querySelector(".scroller")
      ?.dispatchEvent(new WheelEvent("wheel", { deltaY: 120, bubbles: true, cancelable: true }));
    await settle();

    expect(pagesOnScreen(target)[0]).toBe("2");
  });

  it("reports a page that could not be drawn and tries it again on request", async () => {
    const world = fakeDocument({ failOnce: 1 });

    const target = mountReader(world.document);
    await settle();

    const alert = target.querySelector('[role="alert"]');
    expect(alert?.textContent).toContain("the page stream is broken");
    // The slot keeps its canvas — it has the page's size — but nothing was drawn into it, and the scrim
    // says so instead of presenting the paper as a blank page.
    expect(target.querySelector(".page-failure")).not.toBeNull();
    expect(target.textContent).toContain("Page 1");
    // A failed render's resources are released instead of kept for a page that drew nothing.
    expect(world.cleanups).toEqual([1]);

    button(target, "Retry page 1").click();
    await settle();

    expect(target.querySelector('[role="alert"]')).toBeNull();
    expect(target.querySelector(".page-failure")).toBeNull();
    expect(world.renders.map((call) => call.page)).toEqual([1, 1]);
    expect(target.querySelector('canvas[aria-label="Page 1"]')).not.toBeNull();
  });

  it("refuses to lay out a page that reports no size, and names it", async () => {
    const world = fakeDocument({ badSize: 2 });

    const target = mountReader(world.document);
    await settle();

    expect(target.querySelector('[role="alert"]')?.textContent).toContain("page 2");
    expect(target.querySelectorAll("canvas")).toHaveLength(0);
  });

  it("lays an unmeasured page out as a placeholder and corrects it when the page is acquired", async () => {
    // 514 pages: the tail is past the measurement cap, and page 513 is landscape.
    const world = fakeDocument({
      pages: 514,
      sizeFor: (page) => (page === 513 ? { width: 600, height: 200 } : SIZE),
    });

    const target = mountReader(world.document);
    await settle();
    expect(target.querySelector(".estimate")?.textContent).toContain("Pages after 512");

    // Page 513's estimated box: the stack's padding and 512 pages of 400 px with 24 px gaps.
    const page513Top = PAGE_STACK_PADDING + 512 * (400 + 24);
    const scroller = scrollTo(target, page513Top, 400);
    await settle();

    // Drawn at its real size: a 600x200 page is never stretched into the 300x400 estimate, and the layout
    // is corrected rather than the picture.
    expect(slotOf(target, 513)?.style.width).toBe("600px");
    expect(slotOf(target, 513)?.style.height).toBe("200px");
    // The page-513 render used the page's real shape, and the corrected (shorter) box brings 514 into view.
    const page513Render = [...world.renders].reverse().find((call) => call.page === 513);
    expect(page513Render).toMatchObject({
      page: 513,
      canvasWidth: 600,
      canvasHeight: 200,
    });
    expect(world.overlaps).toEqual([]);

    // The correction did not move the reader: the anchor was page 513's top and it is still there.
    expect(scroller.scrollTop).toBe(page513Top);

    // Page 514 now starts after the corrected 200 px, so its box is at the corrected offset.
    scrollTo(target, page513Top + 350, 400);
    await settle();
    expect(slotOf(target, 514)?.style.top).toBe(`${page513Top + 200 + 24}px`);
  });

  it("announces the pages in view, not the overscan pages it keeps ready", async () => {
    const world = fakeDocument();

    const target = mountReader(world.document, { overscan: 600 });
    await settle();
    scrollTo(target, 500, 300);
    await settle();

    // Only page 2 is on screen; page 1 is drawn ahead of it and must not be announced as visible.
    expect(target.textContent).toContain("Page 2 of 4");
    expect(target.textContent).not.toContain("Pages 1–2 of 4");
  });

  it("measures the stack against the scroller, so a note above it does not shift the viewport", async () => {
    const world = fakeDocument({ pages: 520 });

    const target = mountReader(world.document);
    await settle();
    expect(target.querySelector(".estimate")).not.toBeNull();

    // The note is above the stack and its height is whatever the text needs. 48 px stands in for it.
    const stack = target.querySelector<HTMLElement>(".stack");
    if (stack === null) throw new Error("the reader has no stack");
    Object.defineProperty(stack, "offsetTop", { configurable: true, value: 48 });

    // 1300 px of scroller is 1252 px of stack, which is pages 3 and 4. Ignoring the note would say page 4.
    scrollTo(target, 1300, 400);
    await settle();

    expect(target.textContent).toContain("Pages 3–4 of 520");
  });

  it("releases the canvas its own render drew into, even after the slot left and came back", async () => {
    const world = fakeDocument({ pending: true });

    const target = mountReader(world.document);
    await settle();
    scrollTo(target, 0, 400);
    await settle();
    const oldCanvas = target.querySelector<HTMLCanvasElement>('canvas[aria-label="Page 1"]');
    if (oldCanvas === null) throw new Error("page 1 has no canvas");
    expect(oldCanvas.width).toBe(300);

    scrollTo(target, 900, 400); // page 1 leaves; its render is cancelled but still running
    await settle();
    scrollTo(target, 0, 400); // page 1 comes back with a NEW canvas, while the old render still holds it
    await settle();

    const newCanvas = target.querySelector<HTMLCanvasElement>('canvas[aria-label="Page 1"]');
    if (newCanvas === null) throw new Error("page 1 came back without a canvas");
    expect(newCanvas).not.toBe(oldCanvas);
    // Not drawn into yet: the old render for the page has not settled, so this is still a fresh element.
    expect(newCanvas.width).toBe(300);
    expect(newCanvas.height).toBe(150);

    world.finishPage(1);
    await settle();

    // The release went to the canvas that render used (now detached); the slot's new canvas is untouched.
    expect(oldCanvas.width).toBe(0);
    expect(oldCanvas.height).toBe(0);
    expect(world.renders.at(-1)?.client).toBe(newCanvas);
    expect(newCanvas.width).toBe(300);
    expect(newCanvas.height).toBe(400);
  });

  it("does not clean a page another reader of the same document is using", async () => {
    // One document instance, two readers: pdf.js hands both the same page proxies for it.
    const world = fakeDocument();

    const targetA = window.document.createElement("div");
    const targetB = window.document.createElement("div");
    window.document.body.append(targetA, targetB);
    const readerA = mount(ReaderPages, {
      target: targetA,
      props: { document: world.document, pixelRatio: 1, overscan: 0, maxWindowPages: 2 },
    });
    const readerB = mount(ReaderPages, {
      target: targetB,
      props: { document: world.document, pixelRatio: 1, overscan: 0, maxWindowPages: 2 },
    });
    flushSync();
    await settle();

    expect(world.renders.filter((call) => call.page === 1)).toHaveLength(2);

    unmount(readerA);
    flushSync();
    await settle();
    // Reader B still owns every page of this document, so nothing may be cleaned yet.
    expect(world.cleanups).toEqual([]);

    unmount(readerB);
    flushSync();
    await settle();
    // The last owner releases each page, once.
    expect([...world.cleanups].sort((left, right) => left - right)).toEqual([1, 2, 3, 4]);
  });

  it("leaves the reader's own scroll alone when a zoom restore is still pending", async () => {
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();
    const scroller = scrollTo(target, 624, 400);
    await settle();

    zoom("in");
    // The reader scrolls before the deferred DOM write runs; their position is the one that must win.
    scrollTo(target, 900, 400);
    await settle();

    expect(scroller.scrollTop).toBe(900);
  });

  it("applies only the newest of two quick zoom restores", async () => {
    const world = fakeDocument();

    const target = mountReader(world.document);
    await settle();
    const scroller = scrollTo(target, 624, 400);
    await settle();

    zoom("in");
    zoom("in");
    await settle();

    // 100% → 125% → 156.25%, each anchored on page 2 at the same 46% of it. At 156.25% page 2 starts at
    // 665 and is 625 tall, so the position is 665 + 0.46 × 625 = 952.5 — not the first zoom's 770.
    expect(scroller.scrollTop).toBeCloseTo(952.5, 6);
    expect(zooms.at(-1)).toBeCloseTo(1.5625);
  });

  it("stops measuring after the reader leaves and releases the pages it acquired", async () => {
    let open: () => void = () => {};
    const gate = new Promise<void>((resolve) => {
      open = resolve;
    });
    const world = fakeDocument({ pages: 20, gate, gateFrom: 2 });

    const target = mountReader(world.document);
    await settle();
    expect(world.asked).toContain(1);
    expect(world.asked).toContain(2);
    expect(world.asked).not.toContain(3);

    if (component !== null) unmount(component);
    component = null;
    flushSync();

    const askedAtTeardown = [...world.asked];
    open();
    await settle();

    // The pass stopped where it was and did not ask for page 3; the page it had in flight is released.
    expect(world.asked).toEqual(askedAtTeardown);
    expect(world.asked).not.toContain(3);
    expect(world.cleanups).toContain(2);
    expect(target.querySelector("canvas")).toBeNull();
  });

  it("cancels the render it was waiting for and releases it once it stops, even after the reader left", async () => {
    const world = fakeDocument({ pending: true });

    const target = mountReader(world.document);
    await settle();
    expect(world.renders).toHaveLength(1);

    if (component !== null) unmount(component);
    component = null;
    flushSync();

    expect(world.renders[0].cancelled).toBe(true);
    expect(target.querySelector("canvas")).toBeNull();
    // Nothing may be released while the render is still running.
    expect(world.cleanups).toEqual([]);

    world.finishPage(1);
    await settle();

    // The render's page goes back when the cancelled drawing actually stops, and the pages the size
    // measurement acquired are released too: disposal leaked neither.
    expect(world.cleanups).toContain(1);
    expect([...world.cleanups].sort((left, right) => left - right)).toEqual([1, 2, 3, 4]);
    expect(world.renders).toHaveLength(1);
  });
});

/**
 * S14 of `odd/tasks/ui-0.3.0.md`: the paper and the air around it, as the boards draw them.
 *
 * The sheet is the same paper in the four boards — three-pixel corners, one shadow, no ring — and the first
 * page starts 16 px into the scroll content, which is the band the board draws between the bar and the
 * sheet. Both decide how the page sits in the window rather than how it is drawn inside, so both are read
 * from the computed style of the slot the layout produced. S19 adds the rule no simulated browser can
 * answer — the ring the webview draws for `:focus-visible` — so that one is read from the stylesheet.
 */
describe("the paper and the stack", () => {
  it("draws no ring around the surface it reads on when it holds the focus", () => {
    // S19, the owner's second defect: *"al navegar se dibuja un borde alrededor de la pagina renderizada, un
    // poco mas ancho inclusive de esta pagina… ahi me doy cuenta que es ancho maximo permitido para la
    // renderizacion"*. The scroller is the surface the reader reads on, not a control: a focus ring around
    // it drew a rectangle at the reading column's size, wider than the sheet it surrounds. The page change
    // is the feedback a sighted keyboard reader gets, and the live region announces the same fact.
    //
    // The RULE is pinned, not the look: happy-dom has no user-agent outline, so a computed style here would
    // pass over the ring the webview draws for `:focus-visible`.
    const rules = rulesFor(pagesSource, ".scroller");
    expect(rules.length).toBeGreaterThan(0);

    const focused = rules.filter((rule) => rule.selector.includes(":focus"));
    expect(focused.map((rule) => rule.selector)).toEqual([".scroller:focus-visible"]);
    expect(declarationsOf(focused[0].body)).toEqual({ outline: "none" });

    // And nothing else may ring it: the theme's outline pulled inside the surface — the rule that was here —
    // is exactly the rectangle the owner saw.
    for (const rule of rules) {
      const declarations = declarationsOf(rule.body);
      expect(declarations.outline ?? "none", rule.selector).toBe("none");
      expect(declarations["outline-offset"], rule.selector).toBeUndefined();
      expect(declarations["box-shadow"], rule.selector).toBeUndefined();
      expect(declarations.border, rule.selector).toBeUndefined();
    }
  });

  it("draws the sheet as the board's paper: 3 px corners, the board's shadow and no ring", async () => {
    const world = fakeDocument({ pages: 2 });
    const target = mountReader(world.document);
    await settle();

    const sheet = styleOf(slotOf(target, 1));
    expect(sheet.borderRadius).toBe("3px");
    expect(sheet.boxShadow).toBe("0 18px 40px rgba(0, 0, 0, 0.45)");
    expect(sheet.backgroundColor).toBe("#f7f4ef");
  });

  it("keeps the board's 16 px above the first page at every mode", async () => {
    // The band belongs to the laid-out stack, so it is the same in every artboard: the boards draw the
    // sheet 16 px below the bar, and each keeps its own paper size.
    for (const layout of ["columns-2", "columns-4", "auto"] as const) {
      const world = fakeDocument({ pages: 2 });
      const target = mountReader(world.document, { windowLayout: layout });
      await settle();

      expect(styleOf(slotOf(target, 1)).top, layout).toBe("16px");

      if (component !== null) unmount(component);
      component = null;
    }
  });
});
