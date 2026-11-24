import { flushSync, mount, unmount } from "svelte";
import { createRawSnippet } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import WindowBar from "./WindowBar.svelte";
import type { ReaderBar, WindowControl, WindowLayout } from "../lib/window";
// @ts-expect-error the component's own source text, which carries the stylesheet it ships with
import barSource from "./WindowBar.svelte?raw";
import { translate } from "../lib/i18n";

const english = translate("en");

/**
 * The component's own stylesheet, installed where the cascade can see it.
 *
 * The Svelte plugin emits a component's CSS as a separate module and this project's test setup stubs CSS
 * modules, so there is no stylesheet behind `getComputedStyle` in a `.dom.test.ts`: a geometry assertion
 * would read the inherited value and pass over a bar drawn wrong. The stylesheet the webview loads is the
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

installStyles(barSource);

/**
 * R5 of `odd/tasks/desktop-chrome.md`: a press on a control must not become a window drag.
 *
 * The user's report: *"los botones de control de ventana siguen sin funcionar del todo bien. En
 * ocasiones funcionan pero hay que darle varios clic hasta que hagan algo"*. The bar starts the move
 * gesture on every press that is not on a button — and the target of a press on a control is normally
 * the `<svg>` or one of its `<path>`s. The guard asked for an `HTMLElement`, which an SVG element is
 * not, so the press fell through to `start_dragging`: the drag took the pointer, the click never
 * completed, and the control only answered on the presses that landed on its padding.
 *
 * Only a simulated browser can see this: the server render produces the markup and runs no handler.
 * The test presses the drawing itself, which is where a person aims.
 */

const bar = {
  mount(props: {
    maximized?: boolean | null;
    inTauri?: boolean;
    reader?: ReaderBar | null;
    onAction?: (control: WindowControl) => void;
    onDrag?: () => void;
    onToggle?: () => void;
  } = {}): { actions: string[]; drags: number; toggles: number; destroy: () => void } {
    const actions: string[] = [];
    const calls = { drags: 0, toggles: 0 };
    const component = mount(WindowBar, {
      target: window.document.body,
      props: {
        t: english,
        inTauri: props.inTauri ?? true,
        maximized: props.maximized === undefined ? false : props.maximized,
        reader: props.reader ?? null,
        onAction: (control: WindowControl) => {
          actions.push(control.action);
          props.onAction?.(control);
        },
        onDrag: () => {
          calls.drags += 1;
          props.onDrag?.();
        },
        onToggle: () => {
          calls.toggles += 1;
          props.onToggle?.();
        },
      },
    });
    flushSync();
    return {
      actions,
      get drags() {
        return calls.drags;
      },
      get toggles() {
        return calls.toggles;
      },
      destroy: () => unmount(component),
    };
  },
};

afterEach(() => {
  window.document.body.innerHTML = "";
});

function controls(): HTMLButtonElement[] {
  return Array.from(window.document.querySelectorAll("header button"));
}

/** A press on the bar, with the click count a browser reports — which is how a double click says so. */
function press(
  detail: number,
  target: Element | null = window.document.querySelector("header"),
): void {
  if (target === null) {
    throw new Error("the bar is the drag handle");
  }
  target.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0, detail }));
  flushSync();
}

describe("pressing a window control", () => {
  // S20 of `odd/tasks/ui-0.3.0.md`: the state is the WINDOW's, and until the desktop process says what
  // the window is, the control says neither. It is still the control — pressing it reports the action —
  // and it is not pressed, nor announced as a toggle whose state is "false", which would be the same
  // offline guess in the other direction.
  it("draws itself neither pressed nor guessed while the window's state is unknown", () => {
    const mounted = bar.mount({ maximized: null });

    const maximize = controls()[2];
    expect(maximize.getAttribute("aria-pressed")).toBeNull();
    expect(maximize.getAttribute("aria-label")).toBe(english("window.maximize"));
    expect(maximize.className).not.toContain("pressed");

    maximize.click();
    flushSync();

    expect(mounted.actions).toEqual(["maximize"]);
    mounted.destroy();
  });

  it("acts on the control and never starts a drag, even on the drawing itself", () => {
    const mounted = bar.mount();
    // R6: the tray control moved beside minimise, so it is the second button.
    const hide = controls()[1];
    const glyph = hide.querySelector("svg path");
    if (glyph === null) {
      throw new Error("every control draws a glyph");
    }

    glyph.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0 }));
    hide.click();
    flushSync();

    expect(mounted.drags).toBe(0);
    expect(mounted.actions).toEqual(["hide"]);
    mounted.destroy();
  });

  it("still lets the bar itself be the window's drag handle", () => {
    const mounted = bar.mount();

    press(1);

    expect(mounted.drags).toBe(1);
    expect(mounted.toggles).toBe(0);
    expect(mounted.actions).toEqual([]);
    mounted.destroy();
  });

  // S4: the first press of a double click already handed the window to the compositor's drag loop, and
  // that loop is what would swallow the second one — so the second press asks for the toggle instead of
  // dragging again. The bar only reports the gesture; the parent decides what it means.
  it("asks for the toggle on the second press of a double click instead of dragging", () => {
    const mounted = bar.mount();

    press(2);

    expect(mounted.toggles).toBe(1);
    expect(mounted.drags).toBe(0);
    expect(mounted.actions).toEqual([]);
    mounted.destroy();
  });

  // S5: the controls keep their meaning. A second press aimed at one of them is still a press on a
  // control, so it neither drags nor toggles.
  it("neither drags nor toggles on a second press aimed at a control", () => {
    const mounted = bar.mount();
    const glyph = controls()[1].querySelector("svg path");
    if (glyph === null) {
      throw new Error("every control draws a glyph");
    }

    press(2, glyph);

    expect(mounted.drags).toBe(0);
    expect(mounted.toggles).toBe(0);
    expect(mounted.actions).toEqual([]);
    mounted.destroy();
  });

  it("leaves the press alone outside the desktop shell, where there is no window to move", () => {
    const mounted = bar.mount({ inTauri: false });
    const header = window.document.querySelector("header");
    if (header === null) {
      throw new Error("the bar is the drag handle");
    }

    header.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0 }));
    flushSync();

    expect(mounted.drags).toBe(0);
    mounted.destroy();
  });
});

/**
 * S7–S9 of `odd/tasks/reader.md`: while a reader has the window, the bar carries the work.
 *
 * The title, the author and the cover replace the product's name — the bar is the one strip the window
 * has, so the paper gains the height the reader's own second strip used to take. The controls that act
 * on the document travel with them: the way back, the page field, the zoom and the way into
 * concentration. Every one of them is a real `<button>` (or the field's own `<input>`), because the bar
 * is the window's drag handle and anything else would hand the press to `start_dragging`.
 *
 * What this file asserts is the bar half: the work is drawn, and a press reports the action it stands
 * for. The state behind each control — the zoom rule, the page the reader typed, the concentration it
 * enters — belongs to the reader screen and is asserted there.
 */
describe("the work in the window's bar", () => {
  /** Every bar these tests mount, so the next one starts from an empty document. */
  const live: { destroy: () => void }[] = [];

  function mountBar(
    props: { reader?: ReaderBar | null; inTauri?: boolean } = {},
  ): ReturnType<typeof bar.mount> {
    const mounted = bar.mount(props);
    live.push(mounted);
    return mounted;
  }

  afterEach(() => {
    for (const mounted of live.splice(0)) {
      mounted.destroy();
    }
  });

  /** The bar state a reader publishes, with the actions recorded. */
  function readerBar(overrides: Partial<ReaderBar> = {}): ReaderBar {
    return {
      onBack: vi.fn(),
      title: "Ficciones",
      byline: "Jorge Luis Borges",
      cover: "asset://localhost/ficciones.png",
      page: 256,
      total: 624,
      onJump: vi.fn(),
      concentrating: false,
      layout: "columns-3",
      viewControls: null,
      ...overrides,
    };
  }

  function header(): HTMLElement {
    const element = window.document.querySelector("header");
    if (element === null) {
      throw new Error("the bar renders");
    }
    return element as HTMLElement;
  }

  it("draws the cover, the title, the author and the page chip instead of the wordmark", () => {
    mountBar({ reader: readerBar() });

    expect(header().querySelector(".brand")).toBeNull();
    expect(header().querySelector<HTMLImageElement>("img.cover")?.getAttribute("src")).toBe(
      "asset://localhost/ficciones.png",
    );
    expect(header().querySelector(".title")?.textContent).toBe("Ficciones");
    expect(header().querySelector(".byline")?.textContent).toBe("Jorge Luis Borges");
    // S10: the page control is the data — `256 / 624` — and it opens the field rather than asking for a
    // turn. Tabular figures are the chip's own class, and the numbers arrive already separated.
    const chip = header().querySelector(".jump");
    expect(chip?.querySelector(".jump-now")?.textContent).toBe("256");
    expect(chip?.querySelector(".jump-sep")?.textContent).toBe("/");
    expect(chip?.querySelector(".jump-of")?.textContent).toBe("624");
    expect(chip?.getAttribute("aria-label")).toContain("256 / 624");
  });

  // A document whose page count the library does not know still has a page to show: the chip says where the
  // reader is and claims nothing about how long the book is.
  it("shows the page alone when the document's length is unknown", () => {
    mountBar({ reader: readerBar({ total: null }) });

    expect(header().querySelector(".jump-now")?.textContent).toBe("256");
    expect(header().querySelector(".jump-of")).toBeNull();
  });

  // S10: zoom and full screen are the footer's. The bar keeps the work, the page and the window's own
  // controls, so a second set of view controls here would be exactly the second strip the board removed.
  it("draws no view control of its own when the reader keeps them in its footer", () => {
    // S17: two and three per row are the narrow drawing, and the reader hands `null` — the bar adds nothing.
    mountBar({ reader: readerBar() });

    expect(header().querySelector(".zoom")).toBeNull();
    expect(header().querySelector(".zoom-button")).toBeNull();
    expect(header().querySelector(".concentrate")).toBeNull();
  });

  it("keeps the wordmark for every screen that is not a reader", () => {
    // PRESERVE: the library's bar is exactly what it was.
    mountBar();

    expect(header().querySelector(".brand")?.textContent).toBe(english("app.name"));
    expect(header().querySelector("img.cover")).toBeNull();
    expect(header().querySelector(".jump")).toBeNull();
  });

  it("falls back to the mark when the work has no cover", () => {
    // The same fallback a card uses: a cover that could not be rendered is a pink mark, not a broken image.
    mountBar({ reader: readerBar({ cover: null }) });

    expect(header().querySelector("img.cover")).toBeNull();
    expect(header().querySelector(".mark")).not.toBeNull();
  });

  it("leaves the reader from the back control", () => {
    const reader = readerBar();
    mountBar({ reader });

    header().querySelector<HTMLButtonElement>(".back")?.click();

    expect(reader.onBack).toHaveBeenCalledTimes(1);
  });

  it("hands the page the reader typed to the reader, which owns the conversion", () => {
    // S9: the bar collects the number; the one-based-to-zero-based conversion and the clamp to the
    // document stay in the reader, where they already were. A second copy here would be the second place
    // a page number is interpreted.
    const reader = readerBar();
    mountBar({ reader });

    header().querySelector<HTMLButtonElement>(".jump")?.click();
    flushSync();

    const input = header().querySelector<HTMLInputElement>(".ask-input");
    if (input === null) {
      throw new Error("the page field opens");
    }
    input.value = "21";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    header()
      .querySelector("form.ask")
      ?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    flushSync();

    const jump = vi.mocked(reader.onJump);
    expect(jump).toHaveBeenCalledTimes(1);
    expect(String(jump.mock.calls[0]?.[0])).toBe("21");
    // The field closes only if the handler ran to the end: a throw would leave it open.
    expect(header().querySelector(".ask-input")).toBeNull();
  });

  it("does not hand a press inside the page field to the drag loop", () => {
    // The field is the one control in the bar that is not a button. The bar moves the window on every
    // press that is not a control, so a press on the field would start the drag and the reader could
    // never type in it.
    const mounted = mountBar({ reader: readerBar() });
    header().querySelector<HTMLButtonElement>(".jump")?.click();
    flushSync();

    press(1, header().querySelector(".ask-input"));

    expect(mounted.drags).toBe(0);
    mounted.destroy();
  });

  it("keeps the window's own control group the only group in the bar", () => {
    // S10/S17: the bar holds the work and the window's four controls, and the view controls it renders are
    // the reader's markup in its own box — still one group, still four buttons, in every mode.
    mountBar({ reader: readerBar() });

    const controls = header().querySelector('[role="group"]');
    expect(controls?.getAttribute("aria-label")).toBe(english("window.controls"));
    expect(controls?.querySelectorAll("button")).toHaveLength(4);
  });

  it("keeps the work, the page and the window controls in ONE strip", () => {
    // S10: back, cover, title/author, page chip, then the window's own controls — no second row, and no
    // view control between them.
    mountBar({ reader: readerBar() });

    const order = Array.from(header().querySelectorAll("button")).map(
      (button) => button.className.split(" ")[0],
    );
    expect(order[0]).toBe("back");
    expect(order[1]).toBe("jump");
    expect(order).toHaveLength(6);
  });

  it("keeps the four window controls reachable while a reader has the window", () => {
    const mounted = mountBar({ reader: readerBar() });
    const group = header().querySelector('[role="group"]');

    group?.querySelectorAll("button")[0]?.click();

    expect(mounted.actions).toEqual(["minimize"]);
  });

  it("draws the view's controls the reader published, right after the page chip", () => {
    // S17: at four per row and in full screen the boards put the zoom and the way into concentration in the
    // bar, immediately after the page chip. The bar does not own them — it renders the snippet the reader
    // handed it, which is the reader's own markup and handlers.
    mountBar({
      reader: readerBar({
        layout: "columns-4",
        viewControls: createRawSnippet(() => ({
          render: () => '<span class="from-the-reader"></span>',
        })),
      }),
    });

    const order = Array.from(header().querySelectorAll("button, .from-the-reader")).map((element) =>
      element.className.split(" ")[0],
    );
    expect(order[0]).toBe("back");
    expect(order[1]).toBe("jump");
    expect(order[2]).toBe("from-the-reader");
    // …and still before the window's own controls, which it must not displace.
    expect(header().querySelector('[role="group"]')?.querySelectorAll("button")).toHaveLength(4);
  });

  it("draws no view control when the reader keeps them in its own footer", () => {
    // The narrow modes: two and three per row hand `null`, and the bar is exactly what it always was.
    mountBar({ reader: readerBar({ layout: "columns-3" }) });

    expect(header().querySelector(".from-the-reader")).toBeNull();
    expect(Array.from(header().querySelectorAll("button"))).toHaveLength(6);
  });
});

/**
 * S14 of `odd/tasks/ui-0.3.0.md`: the bar measures what each board measures, mode by mode.
 *
 * The four artboards are the SAME strip — 44 px tall, 28 px controls, a 26 px chip — and the one part that
 * changes with the width is the title: board 01 (two per row, the 430 px window) drops the author and
 * draws the title at 12 px over two lines; boards 02–04 keep the author under a 13 px title on one line.
 * Full screen draws the interface on a larger root (L15), which is exactly why the reader's bar is pinned in
 * pixels: a strip that grew with the root would stop being 44 px, and the chip inside it would stop being
 * 26.
 *
 * The values are read from the computed style rather than from the stylesheet's text: what the reader sees
 * is the cascade's answer, and a number moved into another rule is the same number only if it computes the
 * same.
 */
describe("the bar at each window mode", () => {
  /** Every bar these tests mount, so the next one starts from an empty document. */
  const live: { destroy: () => void }[] = [];

  afterEach(() => {
    for (const mounted of live.splice(0)) {
      mounted.destroy();
    }
    // The shell owns the root; the tests that change it put the shipped one back.
    window.document.documentElement.style.fontSize = "";
  });

  /** The work's bar state for a mode, with the actions it carries stubbed. */
  function reading(layout: WindowLayout): ReaderBar {
    return {
      onBack: vi.fn(),
      cover: "asset://localhost/ficciones.png",
      title: "Ficciones",
      byline: "Jorge Luis Borges",
      page: 256,
      total: 624,
      onJump: vi.fn(),
      concentrating: false,
      layout,
      viewControls: null,
    };
  }

  /** Mounts the bar for a mode, on the root the shell draws that mode on (L15). */
  function barAt(layout: WindowLayout): void {
    window.document.documentElement.style.fontSize = layout === "auto" ? "18px" : "16px";
    live.push(bar.mount({ reader: reading(layout) }));
  }

  /** The computed values of one element inside the bar. */
  function styleOf(selector: string): CSSStyleDeclaration {
    const element = window.document.querySelector(selector);
    if (element === null) {
      throw new Error(`the bar draws ${selector}`);
    }
    return window.getComputedStyle(element);
  }

  it("draws the two-per-row title at the board's 12 px on two lines and drops the author", () => {
    barAt("columns-2");

    const title = styleOf("header .title");
    expect(title.fontSize).toBe("12px");
    expect(title.lineHeight).toBe("1.12");
    expect(styleOf("header .byline").display).toBe("none");
  });

  it("keeps the three-per-row bar at the board's 44 px, 13 px title and 24 × 30 cover", () => {
    // PRESERVE: the strip and the work's block are the same in the three roomy modes.
    barAt("columns-3");

    expect(styleOf("header").height).toBe("44px");
    expect(styleOf("header .title").fontSize).toBe("13px");
    expect(styleOf("header .byline").display).not.toBe("none");
    expect(styleOf("header img.cover").width).toBe("24px");
    expect(styleOf("header img.cover").height).toBe("30px");
  });

  it("keeps the page chip at the board's 26 px in full screen, on the larger root", () => {
    barAt("auto");

    const chip = styleOf("header .jump");
    expect(chip.height).toBe("26px");
    expect(chip.fontSize).toBe("12px");
    expect(chip.paddingLeft).toBe("9px");
    // The strip is the window's frame and does not grow with the document beside it.
    expect(styleOf("header").height).toBe("44px");
  });

  it("keeps the page chip the same in a windowed mode, on the shipped root", () => {
    // PRESERVE: what the chip measures in full screen it measures everywhere.
    barAt("columns-4");

    const chip = styleOf("header .jump");
    expect(chip.height).toBe("26px");
    expect(chip.fontSize).toBe("12px");
    expect(chip.paddingLeft).toBe("9px");
  });
});
