import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import WindowBar from "./WindowBar.svelte";
import { translate } from "../lib/i18n";
import type { ReaderBar } from "../lib/window";

const english = translate("en");
const spanish = translate("es");

function barProps(maximized: boolean | null, locale: "en" | "es" = "en") {
  return {
    t: translate(locale),
    inTauri: true,
    maximized,
    onAction: () => {},
    onDrag: () => {},
  };
}

/**
 * S4 of `odd/tasks/desktop-chrome.md`: the bar's four controls, and the one whose words and drawing
 * depend on the window's state.
 *
 * The maximise control is a toggle: it says "maximise" while a windowed layout is in force and
 * "restore" while full screen is, and it stays marked while the window is maximised so the state is
 * visible without pressing it.
 */
describe("the top bar's controls", () => {
  it("draws the four controls with their drawings", () => {
    const { body } = render(WindowBar, { props: barProps(false) });

    expect((body.match(/<button/g) ?? []).length).toBe(4);
    expect((body.match(/<svg/g) ?? []).length).toBe(4);
    for (const label of [
      english("window.minimize"),
      english("window.maximize"),
      english("window.hide"),
      english("window.close"),
    ]) {
      expect(body).toContain(label);
    }
  });

  it("asks to maximise while a window is in force", () => {
    const { body } = render(WindowBar, { props: barProps(false) });

    expect(body).toContain(english("window.maximize"));
    expect(body).not.toContain(english("window.restore"));
    expect(body).toMatch(/aria-pressed="false"/);
  });

  it("offers to restore, and stays marked, while the window is maximised", () => {
    const { body } = render(WindowBar, { props: barProps(true) });

    expect(body).toContain(english("window.restore"));
    expect(body).not.toContain(english("window.maximize"));
    expect(body).toMatch(/aria-pressed="true"/);
    expect(body).toMatch(/class="[^"]*\bpressed\b/);
  });

  it("says it in Spanish too", () => {
    const { body } = render(WindowBar, { props: barProps(true, "es") });

    expect(body).toContain(spanish("window.restore"));
    expect(body).toContain(spanish("window.minimize"));
    expect(body).not.toContain(english("window.restore"));
  });

  // S20 of `odd/tasks/ui-0.3.0.md`: the control is drawn from the WINDOW, and while nobody has said what
  // the window is, it is drawn neither pressed nor guessed. Its words and its drawing stay the unpressed
  // pair rather than claiming the window is windowed, and the toggle state is left unsaid instead of
  // being reported as `false`.
  it("draws it neither pressed nor guessed before the window's state is known", () => {
    const { body } = render(WindowBar, { props: barProps(null) });

    expect(body).toContain(english("window.maximize"));
    expect(body).not.toContain(english("window.restore"));
    expect(body).not.toMatch(/aria-pressed/);
    expect(body).not.toMatch(/class="[^"]*\bpressed\b/);
  });
});

/**
 * S10 of `odd/tasks/ui-0.3.0.md`: while a document is open the same strip carries the work.
 *
 * Back, the cover, the title and author, the page chip — and then the window's own controls. S17 adds the
 * view's controls, and they are the READER's: the bar renders the snippet it is handed, in the two modes
 * whose boards draw them there, and nothing at all in the narrow ones. A bar that drew its own would be a
 * second reader, with a second zoom and a second concentration.
 */
describe("the reader's bar", () => {
  const reader: ReaderBar = {
    onBack: () => {},
    cover: null,
    title: "Ficciones",
    byline: "Jorge Luis Borges",
    page: 256,
    total: 624,
    onJump: () => {},
    layout: "columns-3",
    concentrating: false,
    viewControls: null,
  };

  it("draws the work, the page chip and the four window controls, and nothing else", () => {
    const { body } = render(WindowBar, { props: { ...barProps(false), reader } });

    // Back, the chip, and the four window controls.
    expect((body.match(/<button/g) ?? []).length).toBe(6);
    expect(body).toContain("Ficciones");
    expect(body).toContain("Jorge Luis Borges");
    expect(body).toContain("256");
    expect(body).toContain("624");
    expect(body).toContain(english("reader.jump"));
    // S17: in the narrow drawing the view controls are the footer's, not the bar's.
    expect(body).not.toContain(english("reader.zoom"));
    expect(body).not.toContain(english("reader.concentrate"));
  });

  it("says the work in Spanish too", () => {
    const { body } = render(WindowBar, {
      props: { ...barProps(false, "es"), reader },
    });

    expect(body).toContain(spanish("reader.jump"));
    expect(body).toContain(spanish("reader.back"));
  });
});
