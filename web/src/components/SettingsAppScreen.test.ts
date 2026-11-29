import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import SettingsAppScreen from "./SettingsAppScreen.svelte";
import { translate } from "../lib/i18n";
import { settingsSectionTitle } from "../lib/screens";
import type { UpdateState } from "../lib/update";

const english = translate("en");
const spanish = translate("es");

function screenProps(
  locale: "en" | "es" = "en",
  update: UpdateState = { kind: "idle" },
  version: string | null = "0.3.0",
) {
  return {
    locale,
    t: translate(locale),
    onLocale: () => {},
    onBack: () => {},
    version,
    update,
    onCheck: () => {},
    onInstall: () => {},
  };
}

/**
 * Every button of a rendering whose only content is its label, exactly as written.
 *
 * The back control is deliberately not in the list: it carries an icon as well as its words, so it is
 * asserted by its own class instead of being parsed as an action.
 */
function labelButtons(body: string): string[] {
  return [...body.matchAll(/<button[^>]*>[^<]+<\/button>/g)].map((match) => match[0]);
}

/** The one button that carries `label`, when the screen drew it. */
function buttonWith(body: string, label: string): string | undefined {
  return labelButtons(body).find((tag) => tag.includes(`>${label}<`));
}

/**
 * S6 of `odd/tasks/ui-0.3.0.md`. The Aplicación sub-screen: ONE card, three rows.
 *
 * The rows are language, installed version and updates, each stating the setting on the left and what
 * it is worth on the right, in that order. What is pinned here is that the card holds those three rows
 * and nothing else — no heading per row, no second card, no paragraph — and that the language row is
 * still a segmented control with the current half pressed.
 */
describe("the Aplicación sub-screen", () => {
  it("names itself after its section and offers the way back", () => {
    const { body } = render(SettingsAppScreen, { props: screenProps() });

    expect(body).toContain(settingsSectionTitle("app", english));
    // R43/S2: the back control is named after the screen it returns to, not "Back".
    expect(body).toContain(english("settings.back"));
    expect(body).toMatch(/<button[^>]*class="back/);
  });

  it("draws the three settings as rows, in the order they read", () => {
    const { body } = render(SettingsAppScreen, { props: screenProps() });

    // S6: one card with three rows, not three panels with three headings.
    expect(body.match(/class="row\b/g)).toHaveLength(3);
    expect(body).not.toContain("<h2");
    // Nothing else on the card: no paragraph of explanation, no release notes.
    expect(body).not.toContain("<p>");
    expect(body).not.toContain("<p ");

    const at = (text: string) => body.indexOf(text);
    const language = at(english("settings.language.heading"));
    const version = at(english("settings.app.versionLabel"));
    const updates = at(english("settings.update.heading"));

    // Each row exists, and the setting on the left comes before what it is worth on the right.
    expect(language).toBeGreaterThan(-1);
    expect(language).toBeLessThan(at("English"));
    expect(version).toBeGreaterThan(language);
    expect(version).toBeLessThan(at("0.3.0"));
    expect(updates).toBeGreaterThan(at("0.3.0"));
    expect(updates).toBeLessThan(at(english("settings.update.idle")));
  });

  it("offers both languages, and marks the one the interface is in", () => {
    const { body } = render(SettingsAppScreen, { props: screenProps("es") });

    // R15: the two languages are a segmented control, not a dropdown — both are on screen, and the
    // current one is pressed. Exactly one button may be pressed, and it must be the Spanish one.
    expect(body).toContain('role="group"');
    expect(body).toContain(">English<");
    expect(body).toContain(">Español<");
    expect(body).toMatch(/<button[^>]*aria-pressed="true"[^>]*>Español<\/button>/);
    expect(body).not.toMatch(/<button[^>]*aria-pressed="true"[^>]*>English<\/button>/);
  });

  it("holds this section's three settings and nothing from the other sections", () => {
    const { body } = render(SettingsAppScreen, { props: screenProps() });

    expect(body).toContain(english("settings.language.heading"));
    expect(body).not.toContain(english("provider.heading"));
    expect(body).not.toContain(english("settings.folders.heading"));
    expect(body).not.toContain(english("scan.heading"));
    expect(body).not.toContain("<form");
  });

  it("says all of it in Spanish too", () => {
    const { body } = render(SettingsAppScreen, { props: screenProps("es") });

    expect(body).toContain(settingsSectionTitle("app", spanish));
    expect(body).toContain(spanish("settings.back"));
    expect(body).toContain(spanish("settings.language.heading"));
    expect(body).toContain(spanish("settings.app.versionLabel"));
    expect(body).toContain(spanish("settings.update.heading"));
    // The catalogue's words are the Spanish ones, not the English strings left behind.
    expect(body).not.toContain(english("settings.language.heading"));
  });
});

/**
 * S7 of `odd/tasks/ci-and-release.md`. The update row: the state the check came back with, and the ONE
 * action that matches it — in the same row, because the state and what may be done about it are one
 * subject.
 *
 * What is pinned here is that the action follows the state rather than standing there as a button that
 * may or may not work, and that an action already running is inert instead of pressable.
 */
describe("the Aplicación screen's update row", () => {
  const offer = { version: "0.2.0", notes: "Covers are faster.\nAnd the pager is hidden." };

  it("says nothing has been checked yet, and offers to check", () => {
    const { body } = render(SettingsAppScreen, { props: screenProps() });

    expect(body).toContain(english("settings.update.heading"));
    expect(body).toContain(english("settings.update.idle"));
    expect(body).toContain(english("settings.update.check"));
    // Nothing to install yet, so an install control would be a promise with no version behind it.
    expect(body).not.toContain(english("settings.update.install"));
  });

  it("names the newer version and offers to install it, and only that", () => {
    const { body } = render(SettingsAppScreen, {
      props: screenProps("en", { kind: "available", offer }),
    });

    expect(body).toContain(english("settings.update.available", { version: "0.2.0" }));
    expect(body).toContain(english("settings.update.install"));
    expect(body).not.toContain(english("settings.update.check"));
    // The card is three rows and nothing else, so the release's own notes are not drawn here.
    expect(body).not.toContain("Covers are faster.");
  });

  // The named rule of S6: a button that starts a download must not stay enabled while the download runs.
  it("keeps the action that matches the state, inert while the work runs", () => {
    const downloading = render(SettingsAppScreen, {
      props: screenProps("en", { kind: "installing", offer, percent: 42 }),
    }).body;

    expect(downloading).toContain(english("settings.update.installing", { percent: 42 }));
    const install = buttonWith(downloading, english("settings.update.install"));
    expect(install).toBeDefined();
    expect(install).toContain("disabled");

    // The same rule covers the other action in flight: a check already asked cannot be asked twice.
    const asking = render(SettingsAppScreen, {
      props: screenProps("en", { kind: "checking" }),
    }).body;

    expect(asking).toContain(english("settings.update.checking"));
    const check = buttonWith(asking, english("settings.update.check"));
    expect(check).toBeDefined();
    expect(check).toContain("disabled");
  });

  it("reports a download whose total is unknown without inventing a percentage", () => {
    const { body } = render(SettingsAppScreen, {
      props: screenProps("en", { kind: "installing", offer, percent: null }),
    });

    expect(body).toContain(english("settings.update.installingUnknown"));
    expect(body).not.toContain("%");
  });

  // The distinction the whole row exists for: "could not ask" is not "up to date". S1 of
  // `odd/tasks/error-phrases.md` adds the other half: the plugin's own words stay in the log, and the
  // person reads the catalogue's sentence for the cause.
  it("says a failed check failed, and never shows the plugin's own words", () => {
    const raw = "the endpoint answered 404";
    const { body } = render(SettingsAppScreen, {
      props: screenProps("en", { kind: "failed", reason: raw }),
    });

    expect(body).toContain(
      english("settings.update.failed", { reason: english("error.unknown") }),
    );
    expect(body).not.toContain(raw);
    expect(body).not.toContain(english("settings.update.current"));
    expect(body).toContain(english("settings.update.check"));
  });

  // The channel exposes no cause today, so this is the plumbing a typed failure would land on: a state
  // that carries a code says that code's sentence, and an unlisted one degrades (S3).
  it("translates a failure that carries a code, in both languages", () => {
    const offline = render(SettingsAppScreen, {
      props: screenProps("es", { kind: "failed", reason: "network unreachable", reasonCode: "update-offline" }),
    });
    expect(offline.body).toContain(
      spanish("settings.update.failed", { reason: spanish("error.update-offline") }),
    );
    expect(offline.body).not.toContain("network unreachable");

    const unlisted = render(SettingsAppScreen, {
      props: screenProps("en", { kind: "failed", reason: "raw", reasonCode: "update-invented" }),
    });
    expect(unlisted.body).toContain(
      english("settings.update.failed", { reason: english("error.unknown") }),
    );
    expect(unlisted.body).not.toContain("raw");
  });

  it("says the state in Spanish too", () => {
    const { body } = render(SettingsAppScreen, {
      props: screenProps("es", { kind: "available", offer }),
    });

    expect(body).toContain(spanish("settings.update.heading"));
    expect(body).toContain(spanish("settings.update.available", { version: "0.2.0" }));
    expect(body).toContain(spanish("settings.update.install"));
    expect(body).not.toContain(english("settings.update.install"));
  });
});
