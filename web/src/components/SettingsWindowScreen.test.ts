import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import SettingsWindowScreen from "./SettingsWindowScreen.svelte";
import { translate } from "../lib/i18n";
import { settingsSectionTitle } from "../lib/screens";
import { layoutLabelKey, windowLayouts, type WindowLayout } from "../lib/window";

const english = translate("en");
const spanish = translate("es");

function screenProps(layout: WindowLayout = "columns-2", locale: "en" | "es" = "en") {
  return {
    layout,
    t: translate(locale),
    onLayout: () => {},
    onBack: () => {},
  };
}

/** The markup of the button whose text carries `label`: its opening tag through its closing tag. */
function buttonLabelled(body: string, label: string): string {
  const buttons = body.match(/<button[\s\S]*?<\/button>/g) ?? [];
  const found = buttons.find((button) => button.includes(label));
  if (found === undefined) {
    throw new Error(`no button carrying "${label}"`);
  }
  return found;
}

/** The drawing above an option's label, as markup. The preview holds no `span`, so it ends at its own. */
function previewIn(button: string): string {
  const match = button.match(/<span class="preview[^"]*"[\s\S]*?<\/span>/);
  if (match === null) {
    throw new Error("the option carries no drawing");
  }
  return match[0];
}

/**
 * S5 of `odd/tasks/ui-0.3.0.md`. Ajustes → Ventana: how many documents a row holds, and with it how the
 * window is used.
 *
 * What is pinned here is the board's contract, not the wording of the old rows: the four options exist
 * and are DRAWN — each with the window it produces above its name — exactly one of them is pressed and
 * says so, the note line closes the screen, and the way back is a control. The drawing is decoration,
 * so the accessible name is still the label plus `aria-pressed`; a screen reader is told the state once,
 * not twice.
 */
describe("the Ventana sub-screen", () => {
  it("names itself after its section and offers the way back", () => {
    const { body } = render(SettingsWindowScreen, { props: screenProps() });

    expect(body).toContain(settingsSectionTitle("window", english));

    const back = buttonLabelled(body, english("settings.back"));
    expect(back).toMatch(/class="back[ "]/);
    expect(back).toContain(`aria-label="${english("settings.backLabel")}"`);
  });

  it("offers the four layouts by name, in the order the spec names", () => {
    const { body } = render(SettingsWindowScreen, { props: screenProps() });

    expect(body).toContain('role="group"');
    expect(body).toContain(`aria-label="${english("settings.window.label")}"`);
    for (const layout of windowLayouts) {
      expect(body, layout).toContain(english(layoutLabelKey(layout)));
    }
    // Four choices and no fifth: the group holds the layouts and nothing else.
    expect((body.match(/aria-pressed=/g) ?? []).length).toBe(windowLayouts.length);

    const positions = windowLayouts.map((layout) =>
      body.indexOf(`>${english(layoutLabelKey(layout))}<`),
    );
    expect(positions).toEqual([...positions].sort((left, right) => left - right));
  });

  it("draws each option as the window it produces", () => {
    const { body } = render(SettingsWindowScreen, { props: screenProps() });

    const barsPerLayout: Record<WindowLayout, number> = {
      "columns-2": 2,
      "columns-3": 3,
      "columns-4": 4,
      auto: 4,
    };

    for (const layout of windowLayouts) {
      const button = buttonLabelled(body, english(layoutLabelKey(layout)));
      const preview = previewIn(button);

      // The picture is decoration: the name and the pressed state are what a screen reader reads.
      expect(preview, layout).toContain('aria-hidden="true"');
      // `\b`, because the engine appends the component's own scoping class after this one.
      expect((preview.match(/class="bar\b/g) ?? []).length, layout).toBe(barsPerLayout[layout]);
      // Full screen is the layout that moves the navigation into a rail, so only its picture shows one.
      expect(preview.includes('class="rail'), layout).toBe(layout === "auto");
      // The window is drawn above the option's name, which is what makes the choice a comparison.
      expect(button.indexOf('class="preview'), layout).toBeLessThan(
        button.indexOf('class="name'),
      );
    }
  });

  it("marks exactly the layout in force, and only that one", () => {
    const { body } = render(SettingsWindowScreen, {
      props: screenProps("columns-3"),
    });

    for (const layout of windowLayouts) {
      const button = buttonLabelled(body, english(layoutLabelKey(layout)));
      expect(button.includes('aria-pressed="true"'), layout).toBe(layout === "columns-3");
    }
  });

  it("says which layout is in use, once, with the words the board uses", () => {
    const { body } = render(SettingsWindowScreen, { props: screenProps("columns-4") });

    expect((body.match(new RegExp(english("settings.window.inUse"), "g")) ?? []).length).toBe(1);
    expect(buttonLabelled(body, english(layoutLabelKey("columns-4")))).toContain(
      english("settings.window.inUse"),
    );
  });

  it("closes with one line saying what the choice does", () => {
    const { body } = render(SettingsWindowScreen, { props: screenProps() });

    expect(body).toMatch(/<p class="note[ "]/);
    expect(body).toContain(english("settings.window.note"));
  });

  it("holds the window choice and nothing from the other sections", () => {
    const { body } = render(SettingsWindowScreen, { props: screenProps() });

    expect(body).toContain(english("settings.window.label"));
    expect(body).not.toContain(english("settings.language.heading"));
    expect(body).not.toContain(english("settings.folders.heading"));
    expect(body).not.toContain(english("provider.heading"));
    expect(body).not.toContain("<form");
  });

  it("says all of it in Spanish too", () => {
    const { body } = render(SettingsWindowScreen, {
      props: screenProps("auto", "es"),
    });

    expect(body).toContain(settingsSectionTitle("window", spanish));
    expect(body).toContain(spanish("settings.back"));
    expect(body).toContain(spanish("settings.window.label"));
    expect(body).toContain(spanish(layoutLabelKey("auto")));
    expect(body).toContain(spanish("settings.window.inUse"));
    expect(body).toContain(spanish("settings.window.note"));
    expect(body).not.toContain(english("settings.window.note"));
  });
});
