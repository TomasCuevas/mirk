/**
 * The window-chrome controls the custom top bar draws (A2), and the four layouts the window can take
 * (S2 of `odd/tasks/window-layout.md`).
 *
 * The application is undecorated on purpose — native decorations would bring a maximise button the
 * user explicitly does not want — so the three controls the user does want live here as data.
 * Keeping them as data is what makes "there is no maximise control" testable instead of a promise:
 * the top bar renders exactly this list, and its test asserts the list has no such thing.
 *
 * The window's SIZE is a choice of its own, and it is not a fourth chrome control: it lives in Ajustes
 * → Ventana, because it is a stored preference like the language rather than an action on the window.
 * The three presets state how many documents a row holds, and the desktop process sizes the window to
 * fit exactly that row; full screen is the one layout with no count.
 *
 * The commands are the Tauri commands in `crates/mirk-desktop`; each one performs the same
 * [`ShellAction`] the tray menu performs.
 */

import type { Snippet } from "svelte";

import type { FitRule } from "./reader-pages";

/** The four things the top bar can ask the shell to do (S4). */
export type WindowAction = "minimize" | "maximize" | "hide" | "close";

/**
 * The drawing a control uses.
 *
 * The first version used font glyphs (`–`, `⌄`, `✕`), and the user's verdict was that they read as
 * characters borrowed from a font rather than as this application's own controls — the three of them
 * came from three different typefaces. These are three strokes in one hand: the same 1.6 weight, the
 * same rounded caps, the same 16 px box. Minimise is a bar, hiding is an arrow into a tray (which is
 * what the action does, and what a bar cannot say), and closing is a cross.
 */
export type WindowIcon = "minimize" | "maximize" | "restore" | "hide" | "close";

/** One control in the top bar. */
export interface WindowControl {
  /** The shell action this control performs. */
  action: WindowAction;
  /** The Tauri command that performs it. */
  command: string;
  /** The catalogue key for its accessible label and tooltip. */
  labelKey: string;
  /** The drawing inside the button. Decorative; the label is the accessible name. */
  icon: WindowIcon;
}

/**
 * Exactly minimise, hide, maximise/restore and close — in that order (S4, R6).
 *
 * The maximise entry is the one whose label and drawing depend on the window's state: it names
 * "maximise" while the window is not full screen and "restore" while it is. That state is the WINDOW's
 * and not the store's (S20 of `ui-0.3.0.md`) — see [`fullScreen`] for what "is" means here. It does
 * not carry a window command of its own: it chooses the same stored layout Ajustes → Ventana does, which
 * is what keeps the button and the selected option in agreement.
 */
export const windowControls: readonly WindowControl[] = [
  // R6: the two window states read left to right — minimise first, then the tray control — because
  // the user asked for that order and, with full screen the stored default, maximise sits beside
  // close as the outer pair.
  { action: "minimize", command: "minimize_window", labelKey: "window.minimize", icon: "minimize" },
  { action: "hide", command: "hide_window", labelKey: "window.hide", icon: "hide" },
  {
    action: "maximize",
    command: "set_window_layout",
    labelKey: "window.maximize",
    icon: "maximize",
  },
  { action: "close", command: "close_app", labelKey: "window.close", icon: "close" },
];

/**
 * One of the four window layouts the reader can choose (S2).
 *
 * `columns-2`, `columns-3` and `columns-4` name the documents a row holds and the window is sized to fit
 * exactly that row; `auto` is full screen, where the grid fills the width with as many documents as the
 * card's own minimum allows.
 */
export type WindowLayout = "columns-2" | "columns-3" | "columns-4" | "auto";

/**
 * Every layout, in the order Ajustes → Ventana offers them: the current window first, the widest preset
 * next, and full screen last because it is the one that leaves the window's own size behind.
 */
export const windowLayouts: readonly WindowLayout[] = [
  "columns-2",
  "columns-3",
  "columns-4",
  "auto",
];

/** The layout in force when nothing is stored: full screen (R7 of `odd/tasks/desktop-chrome.md`). */
export const DEFAULT_WINDOW_LAYOUT: WindowLayout = "auto";

/**
 * The windowed layout the maximise control returns to (R7).
 *
 * It is a constant of its own rather than the default: the default is full screen, so "restore"
 * cannot fall back to it. A reader who never chose a preset restores to three per row, which is what
 * the user asked for — the window comes back to a size that shows the grid the application opens
 * with once, rather than to the narrowest one.
 */
export const RESTORE_WINDOW_LAYOUT: WindowLayout = "columns-3";

/** Whether a stored or received value is a layout this build knows. Anything else is not one. */
export function isWindowLayout(value: unknown): value is WindowLayout {
  return typeof value === "string" && (windowLayouts as readonly string[]).includes(value);
}

/** The shape of `tauri.ts`'s `invoke`, so a test can hand the loader a fake instead of a webview. */
export type PresetInvoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

/**
 * The reader's remembered windowed layout, or `null` when the process answers something this build does
 * not know (S3).
 *
 * The stored layout and the preset are two facts: the layout says what the window is now — `auto` for
 * full screen — and the preset says which rows a window that leaves full screen comes back to. The
 * desktop process resolves its own fallback, so a key arriving here is the same value its own drag uses;
 * it is still validated rather than trusted, because `auto` or a word from another build would mean the
 * two halves had drifted, and the caller keeps its own fallback instead of adopting that. A failed call
 * is handed on as an error, exactly as the neighbouring stored reads do: "nothing remembered" and "the
 * store could not be read" must not look alike.
 */
export async function loadWindowPreset(invoke: PresetInvoke): Promise<WindowLayout | null> {
  const stored = await invoke<unknown>("get_window_preset");
  return isWindowLayout(stored) && stored !== "auto" ? stored : null;
}

/**
 * The event the desktop process emits when it changes the stored layout behind the interface (S2).
 *
 * Dragging the window out of full screen is the compositor's gesture, not a choice made in Ajustes →
 * Ventana: the process unmaximises the window, rewrites the stored layout to the reader's preset and
 * announces the key, and the interface re-reads the store rather than guessing which layout a geometry
 * means. Both halves must spell the name the same way, which is why it lives here beside the payload's
 * type.
 */
export const WINDOW_LAYOUT_CHANGED_EVENT = "window-layout-changed";

/**
 * The window's real maximize state, as the desktop process reports it (S20 of `ui-0.3.0.md`).
 *
 * This is the WINDOW, not the reader's choice: the store says what was asked for, and the window manager
 * is free to disagree with it — which is exactly the state the owner found the application in. `true` is a
 * window the manager has maximized, `false` is one it has not, and `null` is no answer this build can
 * trust: the process has not replied yet, or what it replied was not a boolean. `null` is deliberately not
 * `false`, because "windowed" is a claim about the window and "nobody has said" is not one.
 *
 * It is a boolean rather than a copy of the layout for the same reason: a state read that named a layout
 * would be the store again, wearing the window's authority.
 */
export async function loadWindowMaximized(invoke: PresetInvoke): Promise<boolean | null> {
  const reported = await invoke<unknown>("window_maximized");
  return typeof reported === "boolean" ? reported : null;
}

/**
 * The `grid-template-columns` count a layout asks the document grid for (S4).
 *
 * A preset states its count, so "three per row" is guaranteed instead of being an outcome of a `minmax`
 * computation that could disagree with the window the desktop process sized for it. `auto` returns
 * `auto-fill`, which is the rule the grid already used: as many cards as fit at the card's minimum.
 * The value is meant for the `--grid-columns` custom property, so `repeat()` takes it verbatim.
 */
export function gridColumns(layout: WindowLayout): string {
  if (layout === "auto") {
    return "auto-fill";
  }
  return layout.slice("columns-".length);
}

/**
 * The catalogue key that names a layout in Ajustes → Ventana (S5).
 *
 * The key is derived from the layout rather than stored in a table, so a layout cannot be offered with
 * another layout's words. Both catalogues are checked against it by `window.test.ts`.
 */
/**
 * The documents a Biblioteca page holds, for a layout (L11 of `odd/tasks/window-layout.md`).
 *
 * A page that ends mid-row leaves holes that read as missing documents, so the count follows the row:
 * two per row keeps the ten the library always had, three and four hold twelve, and full screen — the
 * layout with the most room — holds fourteen. The numbers are the reader's, not a derivation.
 */
export function libraryPageSize(layout: WindowLayout): number {
  switch (layout) {
    case "columns-2":
      return 10;
    case "columns-3":
    case "columns-4":
      return 12;
    case "auto":
      return 14;
  }
}

/**
 * The root font size a layout draws on, in CSS pixels (L15 of `odd/tasks/responsive.md`).
 *
 * Full screen is read from farther away, so the whole interface grows: every size in the token layer is
 * expressed in `rem`, which means one root value scales the type, the spacing, the control heights and
 * the sidebar together. The three windowed layouts keep the shipped 16 px — their widths were derived
 * from it, and moving it would resize windows the reader did not resize.
 */
export function interfaceFontSize(layout: WindowLayout): number {
  return layout === "auto" ? 18 : 16;
}

/**
 * The grid's minimum card width, in CSS pixels, for a layout (L10 of `odd/tasks/window-layout.md`).
 *
 * The three windowed layouts size the window for an exact count, so their floor is the card's own
 * declared minimum — 8.5 rem, 136 px — and never binds. Full screen has no count: `auto-fill` decides,
 * and at the bare 8.5 rem floor a large screen fit a dozen tiny cards, which the reader rejected. Its
 * floor is therefore the width two columns already have in the shipped window —
 * `(430 − 32 padding − 9.6 gap) / 2 = 194.2` px — so full screen shows cards the size the fixed layouts
 * show, and as many of them as fit at that size.
 */
export function gridCardMinimum(layout: WindowLayout): number {
  if (layout !== "auto") {
    return 8.5 * 16;
  }
  const base = (430 - 32 - 9.6) / 2;
  return base * (interfaceFontSize(layout) / 16);
}

/**
 * Where the navigation sits for a layout, measured against the window that holds it (S3 of
 * `odd/tasks/navigation.md`, S20 of `odd/tasks/ui-0.3.0.md`).
 *
 * Two facts decide it, and neither of them is a stored preference on its own. The stored layout says which
 * arrangement the reader asked for — a windowed mode keeps the bottom bar it had, however wide the window
 * is — and the MEASURED width says whether the window can hold the other one: the sidebar takes its own
 * width out of the screen, so it is drawn from [`SIDEBAR_MIN_WIDTH`] up and nowhere below it. The first
 * version read the store alone, which drew the sidebar over a preset's window whenever the store still said
 * `auto` — the owner's report.
 *
 * `windowWidth` is the shell's own measurement in CSS pixels, or `null` before it has one. An unmeasured
 * window gets the bottom bar: the sidebar is the rearrangement of the two, so it is the one that must be
 * justified by a number rather than assumed where no number exists.
 */
export type NavMode = "bottom" | "side";

/**
 * The narrowest window that can hold the full-screen arrangement, in CSS pixels (S20).
 *
 * The width is not a new number: it is the widest preset's own window — four documents per row at the
 * shipped card size, 838 px, which `crates/mirk-desktop/src/layout.rs` pins and sizes the window to. Up to
 * that width the reader is in a mode the presets call narrow, and the mode keeps its bottom bar; from it
 * up there is room for a navigation column beside the screen, which is what full screen has. Deriving it
 * from the presets instead of choosing a breakpoint is what lets the two halves agree: the process
 * reconciles the stored layout against the same line.
 */
export const SIDEBAR_MIN_WIDTH = 838;

/** Whether a window measured `windowWidth` CSS pixels has the room the sidebar needs. */
function wideEnough(windowWidth: number | null): boolean {
  return windowWidth !== null && windowWidth >= SIDEBAR_MIN_WIDTH;
}

/** The navigation's mode for `layout`, over a window measured `windowWidth` pixels. */
export function navMode(layout: WindowLayout, windowWidth: number | null): NavMode {
  return layout === "auto" && wideEnough(windowWidth) ? "side" : "bottom";
}

/**
 * Whether the window really is in the full-screen arrangement (S20): maximized, AND wide enough for it.
 *
 * This is what the maximize control is drawn from, and it is deliberately not `layout === "auto"`: the
 * stored layout is what the reader asked for, so drawing the control from it made the button report a
 * preference instead of the window. Both halves of the answer are measurements. A window the manager calls
 * maximized over a surface that cannot hold the arrangement is exactly the case the owner found — a preset's
 * viewport with the full-screen chrome drawn over it — so it is not full screen for the interface's
 * purposes, and the same line [`SIDEBAR_MIN_WIDTH`] draws it.
 *
 * `null` is "not known yet": the process has not answered, or the window has not been measured. It is what
 * the control is drawn from while that is true — neither pressed nor guessed — and it is why this returns
 * a tri-state rather than a boolean.
 */
export function fullScreen(
  windowMaximized: boolean | null,
  windowWidth: number | null,
): boolean | null {
  if (windowMaximized === null) {
    return null;
  }
  if (!windowMaximized) {
    return false;
  }
  return windowWidth === null ? null : wideEnough(windowWidth);
}

export function layoutLabelKey(layout: WindowLayout): string {
  return layout === "auto"
    ? "settings.window.auto"
    : `settings.window.columns${layout.slice("columns-".length)}`;
}

/**
 * The fit rules the reader's zoom control offers (S9 of `odd/tasks/reader.md`, S11 of `ui-0.3.0.md`).
 *
 * They are the page view's three rules, named here because the control that chooses them is one of the
 * reader's view controls — in the window's bar in the two wide modes, in the footer below them (S17): the
 * whole page, the column's width, or the rule that adapts to the window's own mode.
 * The two fitted rules — and the arithmetic behind them — belong to `reader-pages`; `auto` is a question
 * about the WINDOW, and its answer is [`autoFitRule`].
 */
export type ReaderFit = FitRule | "auto";

/**
 * What `auto` resolves to in a layout (S11).
 *
 * Two per row and three per row are the narrow modes: at their width a 210 × 297 sheet is taller than the
 * reading area filled to the column, so the whole page is what the reader is given. Four per row and full
 * screen have the width to spare, so the sheet fills the column and the reader scrolls it. The mapping is
 * derived from the layout rather than measured from the viewport, because the reader chose a mode, not a
 * breakpoint — and it lives beside the layouts, so a new preset cannot be offered without answering it.
 */
export function autoFitRule(layout: WindowLayout): FitRule {
  return layout === "columns-2" || layout === "columns-3" ? "page" : "width";
}

/**
 * What the zoom control offers, and what the reader is drawing at (S17 of `ui-0.3.0.md`).
 *
 * The two are exclusive and that is why this is a value rather than two optional numbers: the reader is
 * either following a rule that re-fits as the window changes, or holding a scale they named themselves.
 */
export type ReaderZoom =
  | { readonly kind: "fit"; readonly rule: ReaderFit }
  | { readonly kind: "percent"; readonly value: number };

/**
 * The zoom a reader that has never been given one opens at: 100 %, pinned (S17).
 *
 * The owner's report was *"La opcion de zoom por defecto debe ser 100% no automatico"*: "automático"
 * resized the sheet to whatever the window implied, so the same book opened at a different size in a
 * different window. A pinned percentage is the same page at the same size everywhere, and the three fit
 * rules are still in the same menu for the reader who wants them.
 */
export const DEFAULT_READER_ZOOM: ReaderZoom = { kind: "percent", value: 100 };

/**
 * The reader's zoom in the small text a work remembers it by (S18).
 *
 * One value rather than a column per shape: the control offers either a fit rule or a named percentage,
 * never both, and `rule:page` / `percent:150` is enough to say which one is in force. The store keeps
 * the text and [`parseReaderZoom`] is the one reader of it.
 */
export function encodeReaderZoom(zoom: ReaderZoom): string {
  return zoom.kind === "percent" ? `percent:${zoom.value}` : `rule:${zoom.rule}`;
}

/**
 * The zoom a stored value names, or `null` when this build cannot read it (S18).
 *
 * `null` is deliberately not an error: a value written by a newer build, a hand-edited row or a
 * corrupt string must never stop a book opening. The caller hands the result to [`readerZoom`], which
 * turns "nothing" into the 100 % default, so a work this build cannot read still opens predictably.
 * The accepted shapes are exactly the ones [`encodeReaderZoom`] writes — `rule:page`, `rule:width`,
 * `rule:auto`, and `percent:` followed by a positive finite number.
 */
export function parseReaderZoom(stored: string | null | undefined): ReaderZoom | null {
  if (stored === null || stored === undefined) return null;
  const text = stored.trim();
  if (text.startsWith("rule:")) {
    const rule = text.slice("rule:".length);
    return rule === "page" || rule === "width" || rule === "auto"
      ? { kind: "fit", rule }
      : null;
  }
  if (text.startsWith("percent:")) {
    const value = Number(text.slice("percent:".length).trim());
    return Number.isFinite(value) && value > 0 ? { kind: "percent", value } : null;
  }
  return null;
}

/**
 * The zoom a reader opens with: the one it was given, or {@link DEFAULT_READER_ZOOM} (S17, S18).
 *
 * S18 remembers the zoom a reader chose for a work and hands it in here through [`parseReaderZoom`],
 * so a supplied value always wins; the default is what applies to a work that has none. A percentage
 * that is not a positive finite number is not a zoom — a stored `0` would open the book at nothing, and
 * `clampScale` would have to invent a value instead of reading one — so it falls back to the default
 * rather than being trusted.
 */
export function readerZoom(supplied: ReaderZoom | null | undefined): ReaderZoom {
  if (supplied === null || supplied === undefined) return DEFAULT_READER_ZOOM;
  if (supplied.kind === "percent") {
    const usable = Number.isFinite(supplied.value) && supplied.value > 0;
    return usable ? supplied : DEFAULT_READER_ZOOM;
  }
  return supplied;
}

/**
 * Whether a layout is one of the reader's two wide modes — four per row and full screen (S17).
 *
 * Boards 03 and 04 are the two that give the reading column room, and they draw the same two things with
 * it: the page gutter beside the sheet (S10) and the zoom and concentration controls up in the window's
 * bar, right after the page chip. Boards 01 and 02 — two and three per row — draw neither; their view
 * controls are the footer's. It is the MODE that decides and not a breakpoint, because the mode is what
 * sized the window: a wide browser showing three per row must not draw the wide chrome.
 */
export function readerWideMode(layout: WindowLayout): boolean {
  return layout === "columns-4" || layout === "auto";
}

/**
 * What the window bar shows while a reader has the window (S10).
 *
 * The bar is the window's ONE strip: the work's cover, title and author take the wordmark's place there,
 * beside the page chip. The view's own controls — zoom and the way into concentration — are the bar's in
 * the two wide modes and the footer's in the narrow ones (S17), which is why the bar is handed them as a
 * snippet the reader draws: they act on what the reader is looking at, so their state and their handlers
 * stay the reader's, and the bar only lends them the strip. What always travels here is the work and where
 * the reader is. It is reported UP by `ReaderScreen` rather than held here or in the shell, because the
 * state behind the chip is the reader's own: the page the reader typed is interpreted against the document
 * they have open.
 */
export interface ReaderBar {
  /** Leaves the reader: the same outcome the reader's own close control had. */
  onBack: () => void;
  /** The work's cover as a URL the webview can load, or `null` while it is unknown. */
  cover: string | null;
  /** The work's title, as the listing resolved it. */
  title: string;
  /** The authors, joined for the bar; empty when nobody is named. */
  byline: string;
  /** The page on screen, one-based, exactly as the reader counts pages. */
  page: number;
  /** The document's length, or `null` when the listing does not know it. */
  total: number | null;
  /**
   * Sends the page the reader typed to the reader, which owns the conversion: one-based in the field,
   * zero-based in the store, clamped to the document. A number arrives as a number, because
   * `<input type="number">` hands one back.
   */
  onJump: (typed: string | number) => void;
  /**
   * The window's mode, as the shell has it.
   *
   * The bar's measurements are the boards' the same at every width, and the one piece they change with the
   * width is the work's block: two per row — the 430 px window, board 01 — draws the title at 12 px over
   * two lines without the author, and the three roomy modes draw it at 13 px with the author under it. The
   * mode travels with the work because it is the reader's stored choice rather than a breakpoint the bar
   * could measure, and a narrow browser window whose layout is three per row must not draw the narrow
   * drawing (S14 of `odd/tasks/ui-0.3.0.md`).
   */
  layout: WindowLayout;
  /**
   * Whether concentration is in force, which is what tells the SHELL to stop drawing the bar.
   *
   * The bar is the shell's, and concentration is the reader's: no chrome at all, which begins with the
   * strip that carries the work and the window's controls. The reader cannot remove it itself, so it
   * reports the state and the shell obeys.
   */
  concentrating: boolean;
  /**
   * The view's controls — the zoom menu and the way into concentration — for the bar to draw (S17).
   *
   * `null` in the two narrow modes, where the boards draw them in the reader's footer. Where it is not
   * null, the bar renders it immediately after the page chip and nowhere else: the snippet is the
   * reader's own markup and handlers, so the menu's state, its ladder and the fullscreen call stay in the
   * component that owns them and the bar only lends the strip.
   */
  viewControls: Snippet | null;
}

/**
 * Puts the window in real fullscreen, or takes it out (S8 of `odd/tasks/reader.md`).
 *
 * This is the window's own state and NOT the stored layout `windowLayouts` describes. The layout sizes
 * the window for a row of cards and is remembered; fullscreen is the compositor hiding everything but
 * the window, and concentration needs the second. Confusing them would leave a reader who left
 * concentration in a window sized for three cards, or one who entered it still looking at a titled
 * window on the work area.
 *
 * The dynamic import has the same reason as `tauri.ts`'s: the module resolves in a plain browser, where
 * there is no window to put anywhere.
 */
export async function setWindowFullscreen(fullscreen: boolean): Promise<void> {
  const api = await import("@tauri-apps/api/window");
  await api.getCurrentWindow().setFullscreen(fullscreen);
}
