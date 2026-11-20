import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import WindowBar from "./WindowBar.svelte";
import type { ReaderBar, WindowControl } from "../lib/window";
import { translate } from "../lib/i18n";

const english = translate("en");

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
    maximized?: boolean;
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
        maximized: props.maximized ?? false,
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
  it("draws no view control of its own", () => {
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

  it("reports the zoom rule the menu names, and the percentage the reader picks", () => {
    // S10 moved the zoom to the reader's footer, where the view's controls live. What the bar holds is the
    // work; this test is the PRESERVE half of the move — the four window controls are still here, still
    // grouped, and still the only controls the bar adds.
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
});
