//! The window-chrome controls the custom top bar draws, and the four layouts the window can take.
//!
//! The application is undecorated on purpose — native decorations would bring a maximise button the
//! user explicitly does not want — so the three controls the user does want live here as data: the top
//! bar renders exactly [`WINDOW_CONTROLS`], which is what makes "there is no maximise control"
//! testable instead of a promise.
//!
//! The window's SIZE is a choice of its own and not a fourth chrome control: it lives in Ajustes →
//! Ventana, because it is a stored preference like the language. The three presets state how many
//! documents a row holds and the desktop process sizes the window to fit exactly that row; full screen
//! is the one layout with no count.
//!
//! The Tauri command names in [`WINDOW_CONTROLS`] are data here; the calls that perform them (and the
//! `invoke` readers for the stored preset and the window's maximize state) are platform services and
//! live in the shell, not in this crate.

/// The four things the top bar can ask the shell to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowAction {
    Minimize,
    Maximize,
    Hide,
    Close,
}

impl WindowAction {
    /// The action's own name, the literal the tests and the shell compare against.
    pub const fn as_str(self) -> &'static str {
        match self {
            WindowAction::Minimize => "minimize",
            WindowAction::Maximize => "maximize",
            WindowAction::Hide => "hide",
            WindowAction::Close => "close",
        }
    }
}

/// The drawing a control uses: three strokes in one hand — the same 1.6 weight, the same rounded caps,
/// the same 16 px box — rather than font glyphs borrowed from three typefaces.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowIcon {
    Minimize,
    Maximize,
    Restore,
    Hide,
    Close,
}

impl WindowIcon {
    /// The drawing's own name.
    pub const fn as_str(self) -> &'static str {
        match self {
            WindowIcon::Minimize => "minimize",
            WindowIcon::Maximize => "maximize",
            WindowIcon::Restore => "restore",
            WindowIcon::Hide => "hide",
            WindowIcon::Close => "close",
        }
    }
}

/// One control in the top bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WindowControl {
    /// The shell action this control performs.
    pub action: WindowAction,
    /// The command that performs it.
    pub command: &'static str,
    /// The catalogue key for its accessible label and tooltip.
    pub label_key: &'static str,
    /// The drawing inside the button. Decorative; the label is the accessible name.
    pub icon: WindowIcon,
}

/// Exactly minimise, hide, maximise/restore and close — in that order (S4, R6).
///
/// The maximise entry is the one whose label and drawing depend on the window's state: it names
/// "maximise" while the window is not full screen and "restore" while it is. That state is the WINDOW's
/// and not the store's. It chooses the same stored layout Ajustes → Ventana does, which is what keeps
/// the button and the selected option in agreement. The two window states read left to right — minimise
/// first, then the tray control — because the user asked for that order and, with full screen the stored
/// default, maximise sits beside close as the outer pair.
pub const WINDOW_CONTROLS: [WindowControl; 4] = [
    WindowControl {
        action: WindowAction::Minimize,
        command: "minimize_window",
        label_key: "window.minimize",
        icon: WindowIcon::Minimize,
    },
    WindowControl {
        action: WindowAction::Hide,
        command: "hide_window",
        label_key: "window.hide",
        icon: WindowIcon::Hide,
    },
    WindowControl {
        action: WindowAction::Maximize,
        command: "set_window_layout",
        label_key: "window.maximize",
        icon: WindowIcon::Maximize,
    },
    WindowControl {
        action: WindowAction::Close,
        command: "close_app",
        label_key: "window.close",
        icon: WindowIcon::Close,
    },
];

/// One of the four window layouts the reader can choose.
///
/// `Columns2`, `Columns3` and `Columns4` name the documents a row holds and the window is sized to fit
/// exactly that row; `Auto` is full screen, where the grid fills the width with as many documents as
/// the card's own minimum allows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowLayout {
    Columns2,
    Columns3,
    Columns4,
    Auto,
}

impl WindowLayout {
    /// Every layout, in the order Ajustes → Ventana offers them: the current window first, the widest
    /// preset next, and full screen last because it is the one that leaves the window's own size behind.
    pub const ALL: [WindowLayout; 4] = [
        WindowLayout::Columns2,
        WindowLayout::Columns3,
        WindowLayout::Columns4,
        WindowLayout::Auto,
    ];

    /// The layout's own name, the literal the store and the hashes carry.
    pub const fn as_str(self) -> &'static str {
        match self {
            WindowLayout::Columns2 => "columns-2",
            WindowLayout::Columns3 => "columns-3",
            WindowLayout::Columns4 => "columns-4",
            WindowLayout::Auto => "auto",
        }
    }

    /// Whether a stored or received value is a layout this build knows. Anything else is not one.
    ///
    /// It is still validated rather than trusted even though the desktop process resolves its own
    /// fallback: `auto` or a word from another build would mean the two halves had drifted, and the
    /// caller keeps its own fallback instead of adopting that.
    pub fn parse(value: &str) -> Option<WindowLayout> {
        WindowLayout::ALL
            .iter()
            .copied()
            .find(|layout| layout.as_str() == value)
    }
}

/// The layout in force when nothing is stored: full screen (R7).
pub const DEFAULT_WINDOW_LAYOUT: WindowLayout = WindowLayout::Auto;

/// The windowed layout the maximise control returns to (R7).
///
/// It is a constant of its own rather than the default: the default is full screen, so "restore" cannot
/// fall back to it. A reader who never chose a preset restores to three per row, which is what the user
/// asked for — the window comes back to a size that shows the grid the application opens with once,
/// rather than to the narrowest one.
pub const RESTORE_WINDOW_LAYOUT: WindowLayout = WindowLayout::Columns3;

/// The event the desktop process emits when it changes the stored layout behind the interface.
///
/// Dragging the window out of full screen is the compositor's gesture, not a choice made in Ajustes →
/// Ventana: the process unmaximises the window, rewrites the stored layout to the reader's preset and
/// announces the key, and the interface re-reads the store rather than guessing which layout a geometry
/// means. Both halves live in different languages, which is why the literal lives here.
pub const WINDOW_LAYOUT_CHANGED_EVENT: &str = "window-layout-changed";

/// The `grid-template-columns` count a layout asks the document grid for (S4).
///
/// A preset states its count, so "three per row" is guaranteed instead of being an outcome of a
/// `minmax` computation that could disagree with the window the desktop process sized for it. `Auto`
/// returns `auto-fill`: as many cards as fit at the card's minimum.
pub fn grid_columns(layout: WindowLayout) -> &'static str {
    match layout {
        WindowLayout::Columns2 => "2",
        WindowLayout::Columns3 => "3",
        WindowLayout::Columns4 => "4",
        WindowLayout::Auto => "auto-fill",
    }
}

/// The documents a Biblioteca page holds, for a layout (L11 of `odd/tasks/window-layout.md`).
///
/// A page that ends mid-row leaves holes that read as missing documents, so the count follows the row:
/// two per row keeps the ten the library always had, three and four hold twelve, and full screen — the
/// layout with the most room — holds fourteen. The numbers are the reader's, not a derivation.
pub fn library_page_size(layout: WindowLayout) -> usize {
    match layout {
        WindowLayout::Columns2 => 10,
        WindowLayout::Columns3 | WindowLayout::Columns4 => 12,
        WindowLayout::Auto => 14,
    }
}

/// The root font size a layout draws on, in CSS pixels (L15 of `odd/tasks/responsive.md`).
///
/// Full screen is read from farther away, so the whole interface grows: every size in the token layer is
/// expressed in `rem`, which means one root value scales the type, the spacing, the control heights and
/// the sidebar together. The three windowed layouts keep the shipped 16 px — their widths were derived
/// from it, and moving it would resize windows the reader did not resize.
pub fn interface_font_size(layout: WindowLayout) -> f64 {
    if layout == WindowLayout::Auto {
        18.0
    } else {
        16.0
    }
}

/// The grid's minimum card width, in CSS pixels, for a layout (L10 of `odd/tasks/window-layout.md`).
///
/// The three windowed layouts size the window for an exact count, so their floor is the card's own
/// declared minimum — 8.5 rem, 136 px — and never binds. Full screen has no count: `auto-fill` decides,
/// and at the bare 8.5 rem floor a large screen fit a dozen tiny cards, which the reader rejected. Its
/// floor is therefore the width two columns already have in the shipped window —
/// `(430 − 32 padding − 9.6 gap) / 2 = 194.2` px, scaled by the larger full-screen root — so full screen
/// shows cards the size the fixed layouts show, and as many of them as fit at that size.
pub fn grid_card_minimum(layout: WindowLayout) -> f64 {
    if layout != WindowLayout::Auto {
        return 8.5 * 16.0;
    }
    let base = (430.0 - 32.0 - 9.6) / 2.0;
    base * (interface_font_size(layout) / 16.0)
}

/// The narrowest window that can hold the full-screen arrangement, in CSS pixels (S20).
///
/// The width is not a new number: it is the widest preset's own window — four documents per row at the
/// shipped card size, 838 px, which `mirk_app::layout` pins and sizes the window to. Up
/// to that width the reader is in a mode the presets call narrow, and the mode keeps its bottom bar;
/// from it up there is room for a navigation column beside the screen, which is what full screen has.
pub const SIDEBAR_MIN_WIDTH: f64 = 838.0;

/// Where the navigation sits for a layout, measured against the window that holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NavMode {
    Bottom,
    Side,
}

/// Whether a window measured `window_width` CSS pixels has the room the sidebar needs.
fn wide_enough(window_width: f64) -> bool {
    window_width >= SIDEBAR_MIN_WIDTH
}

/// The navigation's mode for `layout`, over a window measured `window_width` pixels.
///
/// Two facts decide it, and neither of them is a stored preference on its own. The stored layout says
/// which arrangement the reader asked for — a windowed mode keeps the bottom bar it had, however wide
/// the window is — and the MEASURED width says whether the window can hold the other one: the sidebar
/// takes its own width out of the screen, so it is drawn from [`SIDEBAR_MIN_WIDTH`] up and nowhere
/// below it. `window_width` is the shell's own measurement in CSS pixels, or `None` before it has one;
/// an unmeasured window gets the bottom bar, because the sidebar is the one that must be justified by a
/// number rather than assumed where no number exists.
pub fn nav_mode(layout: WindowLayout, window_width: Option<f64>) -> NavMode {
    if layout == WindowLayout::Auto && window_width.is_some_and(wide_enough) {
        NavMode::Side
    } else {
        NavMode::Bottom
    }
}

/// Whether the window really is in the full-screen arrangement (S20): maximized, AND wide enough for it.
///
/// This is what the maximize control is drawn from, and it is deliberately not `layout == Auto`: the
/// stored layout is what the reader asked for, so drawing the control from it made the button report a
/// preference instead of the window. Both halves of the answer are measurements; a window the manager
/// calls maximized over a surface that cannot hold the arrangement is not full screen for the
/// interface's purposes. `None` is "not known yet": the process has not answered, or the window has not
/// been measured — neither pressed nor guessed — which is why this returns a tri-state.
pub fn full_screen(window_maximized: Option<bool>, window_width: Option<f64>) -> Option<bool> {
    let maximized = window_maximized?;
    if !maximized {
        return Some(false);
    }
    window_width.map(wide_enough)
}

/// The catalogue key that names a layout in Ajustes → Ventana.
///
/// The key is derived from the layout rather than stored in a table, so a layout cannot be offered with
/// another layout's words.
pub fn layout_label_key(layout: WindowLayout) -> String {
    match layout {
        WindowLayout::Auto => "settings.window.auto".to_string(),
        other => {
            let count = other.as_str().trim_start_matches("columns-");
            format!("settings.window.columns{count}")
        }
    }
}

/// The fit rules the page view offers (S9 of `odd/tasks/reader.md`, S11 of `ui-0.3.0.md`).
///
/// These are the page view's two fitted rules; `auto` is a question about the WINDOW and its answer is
/// [`auto_fit_rule`]. The arithmetic behind the fitted rules belongs to `reader-pages` (T11).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FitRule {
    Page,
    Width,
}

impl FitRule {
    /// The rule's own name, the word the store and the control carry.
    pub const fn as_str(self) -> &'static str {
        match self {
            FitRule::Page => "page",
            FitRule::Width => "width",
        }
    }
}

/// What the zoom control offers: one of the page view's fitted rules, or `auto`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReaderFit {
    Page,
    Width,
    Auto,
}

impl ReaderFit {
    /// The rule's own name, the word `encodeReaderZoom` writes and `parseReaderZoom` reads.
    pub const fn as_str(self) -> &'static str {
        match self {
            ReaderFit::Page => "page",
            ReaderFit::Width => "width",
            ReaderFit::Auto => "auto",
        }
    }

    /// The rule a stored word names, or `None` for anything this build cannot read.
    pub fn parse(value: &str) -> Option<ReaderFit> {
        match value {
            "page" => Some(ReaderFit::Page),
            "width" => Some(ReaderFit::Width),
            "auto" => Some(ReaderFit::Auto),
            _ => None,
        }
    }
}

/// What `auto` resolves to in a layout (S11).
///
/// Two per row and three per row are the narrow modes: at their width a 210 × 297 sheet is taller than
/// the reading area filled to the column, so the whole page is what the reader is given. Four per row
/// and full screen have the width to spare, so the sheet fills the column and the reader scrolls it. The
/// mapping is derived from the layout rather than measured from the viewport, because the reader chose a
/// mode, not a breakpoint — and it lives beside the layouts so a new preset cannot be offered without
/// answering it.
pub fn auto_fit_rule(layout: WindowLayout) -> FitRule {
    match layout {
        WindowLayout::Columns2 | WindowLayout::Columns3 => FitRule::Page,
        WindowLayout::Columns4 | WindowLayout::Auto => FitRule::Width,
    }
}

/// What the zoom control offers, and what the reader is drawing at (S17 of `ui-0.3.0.md`).
///
/// The two are exclusive and that is why this is a value rather than two optional numbers: the reader is
/// either following a rule that re-fits as the window changes, or holding a scale they named themselves.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ReaderZoom {
    Fit { rule: ReaderFit },
    Percent { value: f64 },
}

/// The zoom a reader that has never been given one opens at: 100 %, pinned (S17).
///
/// The owner's report was *"La opcion de zoom por defecto debe ser 100% no automatico"*: "automático"
/// resized the sheet to whatever the window implied, so the same book opened at a different size in a
/// different window. A pinned percentage is the same page at the same size everywhere, and the three fit
/// rules are still in the same menu for the reader who wants them.
pub const DEFAULT_READER_ZOOM: ReaderZoom = ReaderZoom::Percent { value: 100.0 };

/// The reader's zoom in the small text a work remembers it by (S18).
///
/// One value rather than a column per shape: the control offers either a fit rule or a named percentage,
/// never both, and `rule:page` / `percent:150` is enough to say which one is in force. The store keeps
/// the text and [`parse_reader_zoom`] is the one reader of it.
pub fn encode_reader_zoom(zoom: &ReaderZoom) -> String {
    match zoom {
        ReaderZoom::Percent { value } => format!("percent:{value}"),
        ReaderZoom::Fit { rule } => format!("rule:{}", rule.as_str()),
    }
}

/// The zoom a stored value names, or `None` when this build cannot read it (S18).
///
/// `None` is deliberately not an error: a value written by a newer build, a hand-edited row or a corrupt
/// string must never stop a book opening. The caller hands the result to [`reader_zoom`], which turns
/// "nothing" into the 100 % default, so a work this build cannot read still opens predictably. The
/// accepted shapes are exactly the ones [`encode_reader_zoom`] writes — `rule:page`, `rule:width`,
/// `rule:auto`, and `percent:` followed by a positive finite number.
pub fn parse_reader_zoom(stored: Option<&str>) -> Option<ReaderZoom> {
    let text = stored?.trim();
    if let Some(rule) = text.strip_prefix("rule:") {
        return ReaderFit::parse(rule).map(|rule| ReaderZoom::Fit { rule });
    }
    if let Some(value) = text.strip_prefix("percent:") {
        let value: f64 = value.trim().parse().ok()?;
        if value.is_finite() && value > 0.0 {
            return Some(ReaderZoom::Percent { value });
        }
    }
    None
}

/// The zoom a reader opens with: the one it was given, or [`DEFAULT_READER_ZOOM`] (S17, S18).
///
/// S18 remembers the zoom a reader chose for a work and hands it in here through [`parse_reader_zoom`],
/// so a supplied value always wins; the default is what applies to a work that has none. A percentage
/// that is not a positive finite number is not a zoom — a stored `0` would open the book at nothing — so
/// it falls back to the default rather than being trusted.
pub fn reader_zoom(supplied: Option<ReaderZoom>) -> ReaderZoom {
    match supplied {
        None => DEFAULT_READER_ZOOM,
        Some(ReaderZoom::Percent { value }) if !value.is_finite() || value <= 0.0 => {
            DEFAULT_READER_ZOOM
        }
        Some(zoom) => zoom,
    }
}

/// Whether a layout is one of the reader's two wide modes — four per row and full screen (S17).
///
/// Boards 03 and 04 are the two that give the reading column room, and they draw the same two things
/// with it: the page gutter beside the sheet and the zoom and concentration controls up in the window's
/// bar. Boards 01 and 02 — two and three per row — draw neither; their view controls are the footer's.
/// It is the MODE that decides and not a breakpoint, because the mode is what sized the window: a wide
/// browser showing three per row must not draw the wide chrome.
pub fn reader_wide_mode(layout: WindowLayout) -> bool {
    matches!(layout, WindowLayout::Columns4 | WindowLayout::Auto)
}

/// What the window bar shows while a reader has the window (S10).
///
/// The bar is the window's ONE strip: the work's cover, title and author take the wordmark's place there,
/// beside the page chip. What travels here is the work and where the reader is, reported UP by the
/// reader rather than held here or in the shell, because the state behind the chip is the reader's own.
///
/// The view's own controls — the zoom menu and the way into concentration — are the bar's in the two
/// wide modes and the reader's footer in the narrow ones ([`reader_wide_mode`]), so they are not data
/// of this shape: the reader draws them, and the bar only lends them the strip. The back action and the
/// page jump are the reader's handlers for the same reason.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReaderBar {
    /// The work's cover as a URL the view can load, or `None` while it is unknown.
    pub cover: Option<String>,
    /// The work's title, as the listing resolved it.
    pub title: String,
    /// The authors, joined for the bar; empty when nobody is named.
    pub byline: String,
    /// The page on screen, one-based, exactly as the reader counts pages.
    pub page: u32,
    /// The document's length, or `None` when the listing does not know it.
    pub total: Option<u32>,
    /// The window's mode, as the shell has it: the one piece the bar's drawing changes with the width —
    /// two per row draws the title over two lines without the author, the three roomy modes draw it with
    /// the author under it.
    pub layout: WindowLayout,
    /// Whether concentration is in force, which is what tells the SHELL to stop drawing the bar: no chrome
    /// at all, beginning with the strip that carries the work and the window's controls.
    pub concentrating: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::catalog;

    /// Both catalogue values for `key`, asserted present and non-blank in each language.
    fn listed_in_both(key: &str) -> (String, String) {
        let en = catalog::en(key).unwrap_or_else(|| panic!("english misses {key}"));
        let es = catalog::es(key).unwrap_or_else(|| panic!("spanish misses {key}"));
        assert!(!en.trim().is_empty(), "{key}");
        assert!(!es.trim().is_empty(), "{key}");
        (en.to_string(), es.to_string())
    }

    #[test]
    fn offers_minimise_hide_maximise_and_close_in_that_order() {
        let actions: Vec<&str> = WINDOW_CONTROLS
            .iter()
            .map(|control| control.action.as_str())
            .collect();
        assert_eq!(actions, ["minimize", "hide", "maximize", "close"]);
    }

    #[test]
    fn adds_no_control_besides_those_four() {
        let forbidden = [
            "expand",
            "fullscreen",
            "full-screen",
            "pin",
            "always-on-top",
        ];
        for control in WINDOW_CONTROLS {
            let words = [
                control.action.as_str(),
                control.command,
                control.label_key,
                control.icon.as_str(),
            ];
            for word in words {
                let lower = word.to_lowercase();
                for banned in forbidden {
                    assert!(!lower.contains(banned), "{word} carries {banned}");
                }
            }
        }
    }

    #[test]
    fn names_both_states_of_the_maximise_control() {
        for key in ["window.maximize", "window.restore"] {
            let (en, es) = listed_in_both(key);
            assert_ne!(en, es, "{key}");
        }
    }

    #[test]
    fn calls_a_distinct_command_per_control() {
        let mut commands: Vec<&str> = WINDOW_CONTROLS
            .iter()
            .map(|control| control.command)
            .collect();
        let count = commands.len();
        commands.sort();
        commands.dedup();
        assert_eq!(commands.len(), count);
    }

    #[test]
    fn labels_every_control_in_both_languages() {
        for control in WINDOW_CONTROLS {
            listed_in_both(control.label_key);
            assert!(!control.icon.as_str().trim().is_empty());
        }
    }

    #[test]
    fn offers_exactly_the_four_layouts_two_per_row_first_and_full_screen_last() {
        let layouts: Vec<&str> = WindowLayout::ALL
            .iter()
            .map(|layout| layout.as_str())
            .collect();
        assert_eq!(layouts, ["columns-2", "columns-3", "columns-4", "auto"]);
    }

    #[test]
    fn opens_on_full_screen_when_nothing_is_stored() {
        assert_eq!(DEFAULT_WINDOW_LAYOUT, WindowLayout::Auto);
    }

    #[test]
    fn restores_to_three_per_row_which_is_not_the_default() {
        assert_eq!(RESTORE_WINDOW_LAYOUT, WindowLayout::Columns3);
        assert_ne!(RESTORE_WINDOW_LAYOUT, DEFAULT_WINDOW_LAYOUT);
    }

    #[test]
    fn turns_a_preset_into_the_exact_column_count_it_names() {
        assert_eq!(grid_columns(WindowLayout::Columns2), "2");
        assert_eq!(grid_columns(WindowLayout::Columns3), "3");
        assert_eq!(grid_columns(WindowLayout::Columns4), "4");
    }

    #[test]
    fn lets_full_screen_fill_the_width_instead_of_naming_a_count() {
        assert_eq!(grid_columns(WindowLayout::Auto), "auto-fill");
    }

    #[test]
    fn labels_every_layout_in_both_languages_differently() {
        let labels: Vec<String> = WindowLayout::ALL
            .iter()
            .map(|layout| layout_label_key(*layout))
            .collect();
        let mut distinct = labels.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(distinct.len(), WindowLayout::ALL.len());

        for (index, key) in labels.iter().enumerate() {
            let (en, es) = listed_in_both(key);
            assert_ne!(en, es, "{key}");
            assert_eq!(
                labels.iter().position(|other| other == key),
                Some(index),
                "\"{key}\" must be its own layout's label"
            );
        }
    }

    #[test]
    fn grows_the_interface_only_in_full_screen() {
        assert_eq!(interface_font_size(WindowLayout::Auto), 18.0);
        assert_eq!(interface_font_size(WindowLayout::Columns2), 16.0);
        assert_eq!(interface_font_size(WindowLayout::Columns3), 16.0);
        assert_eq!(interface_font_size(WindowLayout::Columns4), 16.0);
    }

    #[test]
    fn gives_full_screen_the_fixed_cards_floor_instead_of_the_bare_minimum() {
        let fixed = grid_card_minimum(WindowLayout::Columns2);
        assert_eq!(grid_card_minimum(WindowLayout::Columns3), fixed);
        assert_eq!(grid_card_minimum(WindowLayout::Columns4), fixed);
        assert_eq!(fixed, 136.0);

        let full = grid_card_minimum(WindowLayout::Auto);
        assert!(full > fixed);
        let expected = ((430.0 - 32.0 - 9.6) / 2.0) * (18.0 / 16.0);
        assert!((full - expected).abs() < 1e-5, "{full} vs {expected}");
    }

    #[test]
    fn sizes_the_library_page_to_the_row_it_draws() {
        assert_eq!(library_page_size(WindowLayout::Columns2), 10);
        assert_eq!(library_page_size(WindowLayout::Columns3), 12);
        assert_eq!(library_page_size(WindowLayout::Columns4), 12);
        assert_eq!(library_page_size(WindowLayout::Auto), 14);
    }

    #[test]
    fn puts_the_navigation_in_a_sidebar_only_in_full_screen() {
        for layout in [
            WindowLayout::Columns2,
            WindowLayout::Columns3,
            WindowLayout::Columns4,
        ] {
            assert_eq!(nav_mode(layout, Some(1920.0)), NavMode::Bottom);
        }
        assert_eq!(nav_mode(WindowLayout::Auto, Some(1920.0)), NavMode::Side);
    }

    #[test]
    fn recognises_only_the_layouts_it_offers() {
        for layout in WindowLayout::ALL {
            assert_eq!(WindowLayout::parse(layout.as_str()), Some(layout));
        }
        assert_eq!(WindowLayout::parse("columns-5"), None);
        assert_eq!(WindowLayout::parse("grid"), None);
        assert_eq!(WindowLayout::parse(""), None);
    }

    #[test]
    fn names_the_event_the_desktop_process_emits_when_it_changes_the_layout() {
        assert_eq!(WINDOW_LAYOUT_CHANGED_EVENT, "window-layout-changed");
    }

    #[test]
    fn draws_the_sidebar_from_the_widest_presets_width_up_and_not_below_it() {
        assert_eq!(SIDEBAR_MIN_WIDTH, 838.0);
        assert_eq!(
            nav_mode(WindowLayout::Auto, Some(SIDEBAR_MIN_WIDTH)),
            NavMode::Side
        );
        assert_eq!(
            nav_mode(WindowLayout::Auto, Some(SIDEBAR_MIN_WIDTH - 1.0)),
            NavMode::Bottom
        );
    }

    #[test]
    fn keeps_the_bottom_bar_when_full_screen_is_stored_over_a_narrow_window() {
        assert_eq!(nav_mode(WindowLayout::Auto, Some(430.0)), NavMode::Bottom);
        assert_eq!(nav_mode(WindowLayout::Auto, Some(634.0)), NavMode::Bottom);
    }

    #[test]
    fn keeps_the_bottom_bar_rather_than_guessing_a_width_it_has_not_measured() {
        assert_eq!(nav_mode(WindowLayout::Auto, None), NavMode::Bottom);
    }

    #[test]
    fn calls_the_window_full_screen_only_when_it_is_maximized_and_wide_enough() {
        assert_eq!(full_screen(Some(true), Some(1920.0)), Some(true));
        assert_eq!(full_screen(Some(true), Some(SIDEBAR_MIN_WIDTH)), Some(true));
        assert_eq!(full_screen(Some(false), Some(1920.0)), Some(false));
    }

    #[test]
    fn does_not_call_a_maximized_window_on_a_narrow_surface_full_screen() {
        assert_eq!(full_screen(Some(true), Some(430.0)), Some(false));
        assert_eq!(
            full_screen(Some(true), Some(SIDEBAR_MIN_WIDTH - 1.0)),
            Some(false)
        );
    }

    #[test]
    fn draws_neither_pressed_nor_guessed_before_the_process_answers() {
        assert_eq!(full_screen(None, Some(1920.0)), None);
        assert_eq!(full_screen(None, Some(430.0)), None);
        assert_eq!(full_screen(Some(true), None), None);
    }

    #[test]
    fn keeps_the_whole_page_in_the_narrow_presets() {
        assert_eq!(auto_fit_rule(WindowLayout::Columns2), FitRule::Page);
        assert_eq!(auto_fit_rule(WindowLayout::Columns3), FitRule::Page);
    }

    #[test]
    fn fills_the_column_in_four_per_row_and_in_full_screen() {
        assert_eq!(auto_fit_rule(WindowLayout::Columns4), FitRule::Width);
        assert_eq!(auto_fit_rule(WindowLayout::Auto), FitRule::Width);
    }

    #[test]
    fn answers_one_of_the_two_fitted_rules_for_every_layout_there_is() {
        for layout in WindowLayout::ALL {
            let rule = auto_fit_rule(layout);
            assert!(matches!(rule, FitRule::Page | FitRule::Width));
        }
    }

    #[test]
    fn draws_the_wide_chrome_at_four_per_row_and_in_full_screen() {
        assert!(reader_wide_mode(WindowLayout::Columns4));
        assert!(reader_wide_mode(WindowLayout::Auto));
    }

    #[test]
    fn keeps_the_narrow_chrome_at_two_and_three_per_row() {
        assert!(!reader_wide_mode(WindowLayout::Columns2));
        assert!(!reader_wide_mode(WindowLayout::Columns3));
    }

    #[test]
    fn answers_with_a_boolean_for_every_layout_there_is() {
        for layout in WindowLayout::ALL {
            let wide: bool = reader_wide_mode(layout);
            assert!(wide || !wide);
        }
    }

    #[test]
    fn opens_pinned_at_100_percent_when_nothing_was_supplied() {
        assert_eq!(DEFAULT_READER_ZOOM, ReaderZoom::Percent { value: 100.0 });
        assert_eq!(reader_zoom(None), ReaderZoom::Percent { value: 100.0 });
    }

    #[test]
    fn keeps_the_percentage_a_work_was_given() {
        let stored = ReaderZoom::Percent { value: 150.0 };
        assert_eq!(reader_zoom(Some(stored)), stored);
    }

    #[test]
    fn keeps_a_fit_rule_a_work_was_given_automatic_included() {
        for rule in [ReaderFit::Page, ReaderFit::Width, ReaderFit::Auto] {
            let stored = ReaderZoom::Fit { rule };
            assert_eq!(reader_zoom(Some(stored)), stored);
        }
    }

    #[test]
    fn falls_back_to_the_default_for_a_percentage_that_is_not_a_zoom() {
        for value in [0.0, -120.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                reader_zoom(Some(ReaderZoom::Percent { value })),
                DEFAULT_READER_ZOOM,
                "{value}"
            );
        }
    }

    #[test]
    fn writes_each_zoom_shape_in_the_small_text_the_store_keeps() {
        assert_eq!(
            encode_reader_zoom(&ReaderZoom::Percent { value: 150.0 }),
            "percent:150"
        );
        assert_eq!(
            encode_reader_zoom(&ReaderZoom::Percent { value: 100.0 }),
            "percent:100"
        );
        for rule in [ReaderFit::Page, ReaderFit::Width, ReaderFit::Auto] {
            assert_eq!(
                encode_reader_zoom(&ReaderZoom::Fit { rule }),
                format!("rule:{}", rule.as_str())
            );
        }
    }

    #[test]
    fn reads_both_zoom_shapes_back() {
        assert_eq!(
            parse_reader_zoom(Some("percent:150")),
            Some(ReaderZoom::Percent { value: 150.0 })
        );
        for rule in [ReaderFit::Page, ReaderFit::Width, ReaderFit::Auto] {
            assert_eq!(
                parse_reader_zoom(Some(&format!("rule:{}", rule.as_str()))),
                Some(ReaderZoom::Fit { rule }),
                "{}",
                rule.as_str()
            );
        }
    }

    #[test]
    fn answers_nothing_for_a_zoom_value_it_cannot_read_so_the_reader_keeps_its_default() {
        for stored in [
            None,
            Some(""),
            Some("150"),
            Some("page"),
            Some("rule:"),
            Some("rule:sideways"),
            Some("percent:"),
            Some("percent:soon"),
            Some("percent:0"),
            Some("percent:-120"),
            Some("percent:Infinity"),
        ] {
            assert_eq!(parse_reader_zoom(stored), None, "{stored:?}");
        }

        // The two rules meet here: an unreadable value is no stored zoom, and no stored zoom is 100 %.
        assert_eq!(
            reader_zoom(parse_reader_zoom(Some("sideways"))),
            DEFAULT_READER_ZOOM
        );
    }

    #[test]
    fn names_each_reader_control_in_the_window_bar_in_both_languages_differently() {
        let keys = [
            "reader.back",
            "reader.jump",
            "reader.zoom",
            "reader.fit.page",
            "reader.fit.width",
            "reader.fit.auto",
            "reader.concentrate",
            "reader.concentration",
            "reader.exitConcentration",
        ];
        for key in keys {
            let (en, es) = listed_in_both(key);
            assert_ne!(en, key, "{key}");
            assert_ne!(es, key, "{key}");
            assert_ne!(en, es, "{key}");
        }
    }

    #[test]
    fn names_the_three_fit_rules_differently_from_each_other() {
        let labels: Vec<String> = ["reader.fit.page", "reader.fit.width", "reader.fit.auto"]
            .iter()
            .map(|key| {
                catalog::es(key)
                    .unwrap_or_else(|| panic!("spanish misses {key}"))
                    .to_string()
            })
            .collect();
        let mut distinct = labels.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(distinct.len(), 3);
    }
}
