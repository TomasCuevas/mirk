import { describe, expect, it, vi } from "vitest";
import { catalogues } from "./i18n";
import {
  DEFAULT_READER_ZOOM,
  DEFAULT_WINDOW_LAYOUT,
  autoFitRule,
  encodeReaderZoom,
  gridCardMinimum,
  gridColumns,
  interfaceFontSize,
  isWindowLayout,
  layoutLabelKey,
  libraryPageSize,
  fullScreen,
  loadWindowMaximized,
  loadWindowPreset,
  navMode,
  parseReaderZoom,
  readerWideMode,
  readerZoom,
  RESTORE_WINDOW_LAYOUT,
  SIDEBAR_MIN_WIDTH,
  setWindowFullscreen,
  WINDOW_LAYOUT_CHANGED_EVENT,
  windowControls,
  windowLayouts,
  type PresetInvoke,
  type ReaderZoom,
} from "./window";

/**
 * The window API's own fullscreen call, recorded instead of performed.
 *
 * `setWindowFullscreen` reaches `@tauri-apps/api/window` through a dynamic import, exactly as `invoke`
 * reaches its module, so the window is faked here rather than a Tauri global being planted: what the
 * test asks is that the call goes to the WINDOW (`setFullscreen`) and not to the stored layout.
 */
const fullscreen = vi.hoisted(() => ({ set: vi.fn(async (_value: boolean) => {}) }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ label: "main", setFullscreen: fullscreen.set }),
}));

describe("the window controls", () => {
  // S4 of `odd/tasks/desktop-chrome.md` and R6 of the same record: the four controls, minimise first
  // and the tray control beside it, as the user asked.
  it("offers minimise, hide, maximise and close, in that order", () => {
    expect(windowControls.map((control) => control.action)).toEqual([
      "minimize",
      "hide",
      "maximize",
      "close",
    ]);
  });

  it("adds no control besides those four", () => {
    const forbidden = /expand|fullscreen|full-screen|pin|always-on-top/i;
    for (const control of windowControls) {
      expect(control.action).not.toMatch(forbidden);
      expect(control.command).not.toMatch(forbidden);
      expect(control.labelKey).not.toMatch(forbidden);
      expect(control.icon).not.toMatch(forbidden);
    }
  });

  // The maximise control is the only stateful one: its words change with the window, so both keys
  // must exist in both catalogues even though only one is on screen at a time.
  it("names both states of the maximise control", () => {
    for (const key of ["window.maximize", "window.restore"]) {
      expect(catalogues.en[key]?.trim(), key).toBeTruthy();
      expect(catalogues.es[key]?.trim(), key).toBeTruthy();
      expect(catalogues.es[key], key).not.toBe(catalogues.en[key]);
    }
  });

  it("calls a distinct command per control", () => {
    const commands = windowControls.map((control) => control.command);
    expect(new Set(commands).size).toBe(commands.length);
  });

  it("labels every control in both languages", () => {
    for (const control of windowControls) {
      expect(catalogues.en[control.labelKey]?.trim()).toBeTruthy();
      expect(catalogues.es[control.labelKey]?.trim()).toBeTruthy();
      expect(control.icon.trim()).not.toBe("");
    }
  });
});

/**
 * The four layouts the reader can choose (S2, S4).
 *
 * The window's pixel size is the desktop process's business, because it is the process that owns the
 * window; what the interface must get right is the column count, since a preset that widened the window
 * to fit three cards while the grid still auto-filled to two would answer half the request. `auto` is
 * the one layout with no count: full screen shows as many cards as fit at the card's declared minimum.
 */
describe("the window layouts", () => {
  it("offers exactly the four layouts, two per row first and full screen last", () => {
    expect(windowLayouts).toEqual(["columns-2", "columns-3", "columns-4", "auto"]);
  });

  // R7 of `odd/tasks/desktop-chrome.md`: full screen is what a store that has never chosen opens with.
  it("opens on full screen when nothing is stored", () => {
    expect(DEFAULT_WINDOW_LAYOUT).toBe("auto");
  });

  // R7: the default is full screen, so "restore" cannot fall back to it — the window comes back to
  // three per row, which is the layout the user named.
  it("restores to three per row, which is not the default", () => {
    expect(RESTORE_WINDOW_LAYOUT).toBe("columns-3");
    expect(RESTORE_WINDOW_LAYOUT).not.toBe(DEFAULT_WINDOW_LAYOUT);
  });

  it("turns a preset into the exact column count it names", () => {
    expect(gridColumns("columns-2")).toBe("2");
    expect(gridColumns("columns-3")).toBe("3");
    expect(gridColumns("columns-4")).toBe("4");
  });

  // R16's carousel rule and S4: full screen is the one layout that does not count — the grid fills the
  // width with as many tiles as the card's minimum permits.
  it("lets full screen fill the width instead of naming a count", () => {
    expect(gridColumns("auto")).toBe("auto-fill");
  });

  // S5: Ajustes offers the four choices by name, so each one needs words in both catalogues and no two
  // choices may share a label — "Per row" three times would not say which one is which.
  it("labels every layout in both languages, differently", () => {
    const labels = windowLayouts.map((layout) => layoutLabelKey(layout));
    expect(new Set(labels).size).toBe(windowLayouts.length);

    for (const [index, key] of labels.entries()) {
      expect(catalogues.en[key]?.trim(), key).toBeTruthy();
      expect(catalogues.es[key]?.trim(), key).toBeTruthy();
      expect(catalogues.es[key], key).not.toBe(catalogues.en[key]);
      expect(labels.indexOf(key), `"${key}" must be its own layout's label`).toBe(index);
    }
  });

  // L15 of `odd/tasks/responsive.md`: full screen is read from farther away, so the whole interface is
  // drawn on a larger root. Every rem-based token — type, spacing, control heights, the sidebar — follows
  // it, which is the point: a single scale instead of a dozen per-component media queries.
  it("grows the interface only in full screen", () => {
    expect(interfaceFontSize("auto")).toBe(18);
    expect(interfaceFontSize("columns-2")).toBe(16);
    expect(interfaceFontSize("columns-3")).toBe(16);
    expect(interfaceFontSize("columns-4")).toBe(16);
  });

  // L10 of `odd/tasks/window-layout.md`: full screen used to auto-fill at the card's bare 8.5 rem minimum,
  // which fit a dozen tiny cards on a large screen. Its floor is now the width two columns have in the
  // shipped window, so full screen shows cards the size the fixed layouts show — just as many as fit.
  it("gives full screen the fixed cards' floor instead of the bare minimum", () => {
    const fixed = gridCardMinimum("columns-2");
    expect(gridCardMinimum("columns-3")).toBe(fixed);
    expect(gridCardMinimum("columns-4")).toBe(fixed);
    expect(fixed).toBe(136);

    const full = gridCardMinimum("auto");
    expect(full).toBeGreaterThan(fixed);
    // (430 shipped window − 32 padding − 9.6 gap) / 2, scaled by the larger full-screen root (L15): the
    // cards keep their proportion to the text, not only to the window.
    expect(full).toBeCloseTo(((430 - 32 - 9.6) / 2) * (18 / 16), 5);
  });

  // L11: the page size follows the row, because a page that ends mid-row leaves holes a reader reads as
  // missing documents. Two per row keeps the ten the library always had; three and four hold twelve; full
  // screen, with the most room, holds fourteen.
  it("sizes the library page to the row it draws", () => {
    expect(libraryPageSize("columns-2")).toBe(10);
    expect(libraryPageSize("columns-3")).toBe(12);
    expect(libraryPageSize("columns-4")).toBe(12);
    expect(libraryPageSize("auto")).toBe(14);
  });

  // S3 of `odd/tasks/navigation.md`: the navigation follows the window's layout. Full screen is the only
  // layout with the room for the left sidebar; every windowed layout keeps the bottom bar, however wide
  // the window is.
  it("puts the navigation in a sidebar only in full screen", () => {
    for (const layout of ["columns-2", "columns-3", "columns-4"] as const) {
      expect(navMode(layout, 1920)).toBe("bottom");
    }
    expect(navMode("auto", 1920)).toBe("side");
  });

  it("recognises only the layouts it offers", () => {
    for (const layout of windowLayouts) {
      expect(isWindowLayout(layout)).toBe(true);
    }
    expect(isWindowLayout("columns-5")).toBe(false);
    expect(isWindowLayout("grid")).toBe(false);
    expect(isWindowLayout("")).toBe(false);
    expect(isWindowLayout(null)).toBe(false);
    expect(isWindowLayout(3)).toBe(false);
  });

  // T3: the desktop process emits this name and the interface listens for it, so the literal is pinned
  // here — the two halves live in different languages and a rename on one side would be silent.
  it("names the event the desktop process emits when it changes the layout", () => {
    expect(WINDOW_LAYOUT_CHANGED_EVENT).toBe("window-layout-changed");
  });
});

/**
 * S20 of `odd/tasks/ui-0.3.0.md`: the stored layout is what the reader ASKED for, and it is not evidence
 * of what the window is.
 *
 * The owner opened the application on a window the window manager called maximized while the surface was
 * a preset's size, and the shell drew the pressed maximize control and the full-screen sidebar over it.
 * These are the two measurements that answer the question instead: how wide the shell's own window is, and
 * what the desktop process says the window's maximize state is.
 *
 * "Wide enough" is the width the presets already imply. Four per row — the widest preset, the one the
 * desktop process sizes to 838 px — is the last window that calls itself narrow, so the sidebar (which
 * takes its own width out of the screen) appears from 838 px up and nowhere below it.
 */
describe("the window's own size", () => {
  it("draws the sidebar from the widest preset's width up, and not below it", () => {
    expect(SIDEBAR_MIN_WIDTH).toBe(838);
    expect(navMode("auto", SIDEBAR_MIN_WIDTH)).toBe("side");
    expect(navMode("auto", SIDEBAR_MIN_WIDTH - 1)).toBe("bottom");
  });

  // The reported defect, as a rule: full screen stored over a window that is a preset's size is a narrow
  // window, and the sidebar belongs to the arrangement the window can actually hold.
  it("keeps the bottom bar when full screen is stored over a narrow window", () => {
    expect(navMode("auto", 430)).toBe("bottom");
    expect(navMode("auto", 634)).toBe("bottom");
  });

  // Unmeasured is not wide: a shell that has not measured its window yet must not draw a sidebar it
  // cannot justify, because removing it is a visible rearrangement.
  it("keeps the bottom bar rather than guessing a width it has not measured", () => {
    expect(navMode("auto", null)).toBe("bottom");
  });

  it("calls the window full screen only when it is maximized AND wide enough", () => {
    expect(fullScreen(true, 1920)).toBe(true);
    expect(fullScreen(true, SIDEBAR_MIN_WIDTH)).toBe(true);
    expect(fullScreen(false, 1920)).toBe(false);
  });

  // The owner's case, and the third rule of the task: a window the manager calls maximized on a display
  // that cannot hold the full-screen arrangement is not full screen for the interface's purposes.
  it("does not call a maximized window on a narrow surface full screen", () => {
    expect(fullScreen(true, 430)).toBe(false);
    expect(fullScreen(true, SIDEBAR_MIN_WIDTH - 1)).toBe(false);
  });

  // S20: "until the answer arrives, draw it neither pressed nor guessed" — `null` is that state, and it
  // is not the same answer as a window known to be windowed.
  it("draws neither pressed nor guessed before the process answers", () => {
    expect(fullScreen(null, 1920)).toBeNull();
    expect(fullScreen(null, 430)).toBeNull();
    expect(fullScreen(true, null)).toBeNull();
  });
});

/**
 * S20: the maximize state is the window's, so it is asked for rather than remembered.
 *
 * The store holds the reader's choice; only the process knows what the window manager did with it. The
 * read is validated like every other read of this kind: a value that is not a boolean is not an answer,
 * and a failed read is handed on so the caller can report it instead of drawing a state nobody claimed.
 */
describe("the window's real maximize state", () => {
  function stateInvoke(answer: unknown): { invoke: PresetInvoke; commands: string[] } {
    const commands: string[] = [];
    const invoke = (async <T,>(command: string): Promise<T> => {
      commands.push(command);
      return answer as T;
    }) as PresetInvoke;
    return { invoke, commands };
  }

  it("asks the desktop process for the window's state, once", async () => {
    const { invoke, commands } = stateInvoke(true);

    expect(await loadWindowMaximized(invoke)).toBe(true);

    expect(commands).toEqual(["window_maximized"]);
  });

  it("reads both states through", async () => {
    expect(await loadWindowMaximized(stateInvoke(true).invoke)).toBe(true);
    expect(await loadWindowMaximized(stateInvoke(false).invoke)).toBe(false);
  });

  it("takes nothing but a boolean for an answer", async () => {
    for (const answer of ["true", 1, null, undefined, {}]) {
      const { invoke } = stateInvoke(answer);
      expect(await loadWindowMaximized(invoke), String(answer)).toBeNull();
    }
  });

  it("lets a failed read fail instead of passing it off as a state", async () => {
    const invoke = (async () => {
      throw new Error("the window could not be read");
    }) as PresetInvoke;

    await expect(loadWindowMaximized(invoke)).rejects.toThrow("the window could not be read");
  });
});

/**
 * S3: the preset the interface reads at startup, beside the stored layout.
 *
 * The desktop process resolves its own fallback, so a windowed key is the whole answer, and the same key
 * is what its drag gesture uses. `auto` or a word from another build is not a preset this build can
 * come back to: the caller keeps its own fallback rather than adopting a value the two halves disagree
 * about. A failed read is not "nothing remembered" either — it is handed on so the caller can report it.
 */
describe("the remembered window preset", () => {
  function presetInvoke(answer: unknown): { invoke: PresetInvoke; commands: string[] } {
    const commands: string[] = [];
    const invoke = (async <T,>(command: string): Promise<T> => {
      commands.push(command);
      return answer as T;
    }) as PresetInvoke;
    return { invoke, commands };
  }

  it("reads a windowed preset through", async () => {
    for (const layout of ["columns-2", "columns-3", "columns-4"] as const) {
      const { invoke } = presetInvoke(layout);
      expect(await loadWindowPreset(invoke)).toBe(layout);
    }
  });

  it("asks the desktop process for the preset, once", async () => {
    const { invoke, commands } = presetInvoke("columns-4");

    await loadWindowPreset(invoke);

    expect(commands).toEqual(["get_window_preset"]);
  });

  // Full screen is not a preset: the process never stores `auto` here, so an answer of `auto` means the
  // halves have drifted and the interface must not treat it as the rows to come back to.
  it("does not take full screen for a preset", async () => {
    const { invoke } = presetInvoke("auto");

    expect(await loadWindowPreset(invoke)).toBeNull();
  });

  it("does not take an unknown value for a preset", async () => {
    for (const answer of ["columns-9", "", 4, null, undefined]) {
      const { invoke } = presetInvoke(answer);
      expect(await loadWindowPreset(invoke), String(answer)).toBeNull();
    }
  });

  // The same rule the stored layout is read under: a broken store must not look like a reader who never
  // chose a preset, or the interface would silently fall back to three per row over a real answer.
  it("lets a failed read fail instead of passing it off as nothing remembered", async () => {
    const invoke = (async () => {
      throw new Error("the database could not be opened");
    }) as PresetInvoke;

    await expect(loadWindowPreset(invoke)).rejects.toThrow("the database could not be opened");
  });
});

/**
 * S11: `auto` is not a fourth rule of its own — it is the rule the window's mode implies.
 *
 * The narrow presets are the ones where a 210 × 297 sheet is taller than the reading area at the column's
 * width, so the whole page is what the reader gets; four per row and full screen have the width, so the
 * column is filled and the vertical scroll is the reader's. The mapping lives here, beside the layouts,
 * so a new preset cannot be offered without saying what its automatic fit is.
 */
describe("the fit an automatic zoom resolves to", () => {
  it("keeps the whole page in the narrow presets", () => {
    expect(autoFitRule("columns-2")).toBe("page");
    expect(autoFitRule("columns-3")).toBe("page");
  });

  it("fills the column in four per row and in full screen", () => {
    expect(autoFitRule("columns-4")).toBe("width");
    expect(autoFitRule("auto")).toBe("width");
  });

  // A layout this build adds must answer the question; the two rules are the whole vocabulary.
  it("answers one of the two fitted rules for every layout there is", () => {
    for (const layout of windowLayouts) {
      expect(["page", "width"]).toContain(autoFitRule(layout));
    }
  });
});

/**
 * S17 of `odd/tasks/ui-0.3.0.md`: two of the four modes are the reader's wide drawing.
 *
 * Boards 03 and 04 — four per row and full screen — draw the page's gutter against the sheet and keep the
 * zoom and the concentration control up in the window's bar. Boards 01 and 02, the narrow ones, draw
 * neither. The line is the MODE rather than a breakpoint, so the reader's own drawing follows the window
 * the reader chose: a wide browser showing three per row must not draw the wide chrome.
 */
describe("the reader's wide modes", () => {
  it("draws the wide chrome at four per row and in full screen", () => {
    expect(readerWideMode("columns-4")).toBe(true);
    expect(readerWideMode("auto")).toBe(true);
  });

  it("keeps the narrow chrome at two and three per row", () => {
    expect(readerWideMode("columns-2")).toBe(false);
    expect(readerWideMode("columns-3")).toBe(false);
  });

  // The two drawings are one line, not two: a layout this build adds must answer it, or half the reader
  // would follow a mode nobody classified.
  it("answers with a boolean for every layout there is", () => {
    for (const layout of windowLayouts) {
      expect(typeof readerWideMode(layout), layout).toBe("boolean");
    }
  });
});

/**
 * S17: the zoom a reader that was never given one opens at is 100 %, not a fit rule.
 *
 * The owner's report: *"La opcion de zoom por defecto debe ser 100% no automatico"*. "Automático" resized
 * the sheet to whatever the window implied, so the same book opened at a different size in another
 * window; a pinned percentage is the same size everywhere. S18 will remember a work's zoom and hand it in
 * here — the supplied value wins, and this default is only what applies when there is none.
 */
describe("the zoom a reader opens at", () => {
  it("opens pinned at 100 % when nothing was supplied", () => {
    expect(DEFAULT_READER_ZOOM).toEqual({ kind: "percent", value: 100 });
    expect(readerZoom(null)).toEqual({ kind: "percent", value: 100 });
    expect(readerZoom(undefined)).toEqual({ kind: "percent", value: 100 });
  });

  it("keeps the percentage a work was given", () => {
    const stored: ReaderZoom = { kind: "percent", value: 150 };
    expect(readerZoom(stored)).toBe(stored);
  });

  it("keeps a fit rule a work was given, automatic included", () => {
    for (const rule of ["page", "width", "auto"] as const) {
      const stored: ReaderZoom = { kind: "fit", rule };
      expect(readerZoom(stored)).toBe(stored);
    }
  });

  // A stored 0, a negative or a NaN is not a zoom: `clampScale` would have to invent one, so the default
  // is what opens instead of a book at nothing.
  it("falls back to the default for a percentage that is not a zoom", () => {
    for (const value of [0, -120, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(readerZoom({ kind: "percent", value }), String(value)).toBe(DEFAULT_READER_ZOOM);
    }
  });
});

/**
 * S18: a work remembers the zoom it was last read at.
 *
 * The store keeps one small text value, so the reader's two shapes are written and read here rather
 * than in a column per shape. A value this build cannot read is answered with `null`, which lets the
 * reader fall back to its default instead of failing an open over a preference.
 */
describe("the zoom a work remembers", () => {
  it("writes each shape in the small text the store keeps", () => {
    expect(encodeReaderZoom({ kind: "percent", value: 150 })).toBe("percent:150");
    expect(encodeReaderZoom({ kind: "percent", value: 100 })).toBe("percent:100");
    for (const rule of ["page", "width", "auto"] as const) {
      expect(encodeReaderZoom({ kind: "fit", rule }), rule).toBe(`rule:${rule}`);
    }
  });

  it("reads both shapes back", () => {
    expect(parseReaderZoom("percent:150")).toEqual({ kind: "percent", value: 150 });
    for (const rule of ["page", "width", "auto"] as const) {
      expect(parseReaderZoom(`rule:${rule}`), rule).toEqual({ kind: "fit", rule });
    }
  });

  it("answers nothing for a value it cannot read, so the reader keeps its default", () => {
    for (const stored of [
      null,
      undefined,
      "",
      "150",
      "page",
      "rule:",
      "rule:sideways",
      "percent:",
      "percent:soon",
      "percent:0",
      "percent:-120",
      "percent:Infinity",
    ]) {
      expect(parseReaderZoom(stored), String(stored)).toBeNull();
    }

    // The two rules meet here: an unreadable value is no stored zoom, and no stored zoom is 100 %.
    expect(readerZoom(parseReaderZoom("sideways"))).toBe(DEFAULT_READER_ZOOM);
  });
});

/**
 * S8 of `odd/tasks/reader.md`: concentration puts the WINDOW in fullscreen, which is a different state
 * from the stored layout.
 *
 * They are easy to confuse — both make the window larger — and confusing them is what would leave a
 * reader who left concentration in a window sized for three cards, or a reader who entered it still
 * looking at a titled window on the compositor's work area. The call therefore goes to the window API's
 * `setFullscreen`, with the boolean that says which way, and never to `set_window_layout`.
 */
describe("concentration's fullscreen", () => {
  it("puts the window in fullscreen and takes it out again, through the window's own API", async () => {
    await setWindowFullscreen(true);
    expect(fullscreen.set).toHaveBeenLastCalledWith(true);

    await setWindowFullscreen(false);
    expect(fullscreen.set).toHaveBeenLastCalledWith(false);
  });
});

/**
 * S7–S9's words: every control the reader adds to the window's bar is named by the catalogue, in both
 * languages, and no two languages share a sentence. A missing key renders the key itself, which reads as
 * a control with a name only a programmer can read — so presence is the assertion, not merely truthiness.
 */
describe("the reader's controls in the window's bar", () => {
  const keys = [
    "reader.back",
    "reader.jump",
    "reader.zoom",
    "reader.fit.page",
    "reader.fit.width",
    "reader.fit.auto",
    "reader.concentrate",
    "reader.concentration",
    "reader.exitConcentration",
  ] as const;

  it("names each of them in both languages, differently", () => {
    for (const key of keys) {
      expect(catalogues.en[key]?.trim(), key).toBeTruthy();
      expect(catalogues.es[key]?.trim(), key).toBeTruthy();
      expect(catalogues.en[key], key).not.toBe(key);
      expect(catalogues.es[key], key).not.toBe(key);
      expect(catalogues.es[key], key).not.toBe(catalogues.en[key]);
    }
  });

  // The three fit rules are one control's choices: a reader who reads the menu must be able to tell them
  // apart, or the control offers the same word three times.
  it("names the three fit rules differently from each other", () => {
    const labels = ["reader.fit.page", "reader.fit.width", "reader.fit.auto"].map(
      (key) => catalogues.es[key],
    );
    expect(new Set(labels).size).toBe(labels.length);
  });
});
