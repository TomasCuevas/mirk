import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import HomeScreen from "./HomeScreen.svelte";
import { translate } from "../lib/i18n";
import { homeCategories, type HomeCategory, type LibraryEntry } from "../lib/library";

/**
 * The pill beside a panel's heading, pressed (S13).
 *
 * `HomeScreen.test.ts` renders the screen server-side, so it can prove the pill is drawn and what it
 * says — never that pressing it opens the category it belongs to. That is the one link of this change
 * nobody could fail, so it is closed here with the same simulated browser the other click tests use
 * (L64). Everything asserted is what a reader can see: three pills, each inside its own panel, each one
 * opening the category whose heading sits above it.
 */

const english = translate("en");

/** One document with a recorded reading, which is what puts a card in the first panel's strip. */
function read(): LibraryEntry {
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
  };
}

describe("the pill that opens a category from Inicio", () => {
  let component: ReturnType<typeof mount> | null = null;

  function render(onOpenCategory: (category: HomeCategory) => void): void {
    component = mount(HomeScreen, {
      target: window.document.body,
      props: {
        entries: [read()],
        inFlight: false,
        error: null,
        locale: "en",
        layout: "columns-2",
        t: english,
        onOpenFolder: () => {},
        onOpenDocument: () => {},
        onOpenCategory,
        onNavigate: () => {},
      },
    });
    flushSync();
  }

  /** The pills, in the order the panels are drawn. */
  function pills(): HTMLButtonElement[] {
    return [...window.document.querySelectorAll<HTMLButtonElement>("button.more")];
  }

  afterEach(() => {
    if (component !== null) {
      unmount(component);
      component = null;
    }
    window.document.body.innerHTML = "";
  });

  it("draws one pill per panel, each inside the panel it opens", () => {
    render(() => {});

    const drawn = pills();
    expect(drawn).toHaveLength(homeCategories.length);

    for (const [index, pill] of drawn.entries()) {
      // The container is the point of the change: the control belongs to a section, not to the page.
      const panel = pill.closest("section.carousel");
      expect(panel, homeCategories[index]).not.toBeNull();
      expect(panel?.querySelector("h2")?.textContent?.trim()).toBe(
        english(`home.${homeCategories[index]}.title`),
      );
    }
  });

  it("opens the category whose heading the pill sits beside", () => {
    const opened: HomeCategory[] = [];
    render((category) => opened.push(category));

    // Nothing opens merely by being drawn: the press is what acts.
    expect(opened).toEqual([]);

    // The third panel, so a handler wired to a fixed category cannot pass this.
    pills()[2].click();
    flushSync();

    expect(opened).toEqual(["stale"]);
  });
});
