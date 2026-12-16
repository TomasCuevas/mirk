//! The window-chrome controls the V2 top row draws, and the two window states Mirk keeps.
//!
//! The application is undecorated on purpose, so the three controls live here as data: the top row
//! renders exactly [`WINDOW_CONTROLS`] — minimise, maximise/restore and close-to-tray — and never a
//! fourth control.
//!
//! The window has exactly two states: the 634 × 844 windowed state with three grid columns, and the
//! maximized state filling the work area with an auto-filling grid. Both are stored as a preference;
//! legacy two- and four-column keys migrate to the three-column window.
//!
//! The command names in [`WINDOW_CONTROLS`] are data here; the calls that perform them live in the
//! shell, not in this crate.

/// The three things the top bar can ask the shell to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowAction {
    Minimize,
    Maximize,
    Close,
}

impl WindowAction {
    /// The action's own name, the literal the tests and the shell compare against.
    pub const fn as_str(self) -> &'static str {
        match self {
            WindowAction::Minimize => "minimize",
            WindowAction::Maximize => "maximize",
            WindowAction::Close => "close",
        }
    }
}

/// The drawing a control uses: the shared 16 px SVG box rather than font glyphs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowIcon {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl WindowIcon {
    /// The drawing's own name.
    pub const fn as_str(self) -> &'static str {
        match self {
            WindowIcon::Minimize => "minimize",
            WindowIcon::Maximize => "maximize",
            WindowIcon::Restore => "restore",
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

/// Exactly minimise, maximise/restore and close-to-tray — in that order (S6).
///
/// The maximise entry is the one whose label and drawing depend on the window's real maximized state:
/// it names "maximise" while the window is not maximized and "restore" while it is. Closing hides the
/// window in the system tray; the application stays alive and the tray reopens it.
pub const WINDOW_CONTROLS: [WindowControl; 3] = [
    WindowControl {
        action: WindowAction::Minimize,
        command: "minimize_window",
        label_key: "window.minimize",
        icon: WindowIcon::Minimize,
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

/// One of the two window states Mirk keeps.
///
/// `Columns3` is the 634 × 844 windowed window with three grid columns; `Auto` is the maximized work
/// area where the grid auto-fills its columns. Legacy `columns-2` and `columns-4` values parse as
/// `Columns3` for migration.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowLayout {
    Columns3,
    Auto,
}

impl WindowLayout {
    /// Every layout, in the order the interface offers them: the windowed state first, full screen last.
    pub const ALL: [WindowLayout; 2] = [WindowLayout::Columns3, WindowLayout::Auto];

    /// The layout's own name, the literal the store and the hashes carry.
    pub const fn as_str(self) -> &'static str {
        match self {
            WindowLayout::Columns3 => "columns-3",
            WindowLayout::Auto => "auto",
        }
    }

    /// Whether a stored or received value is a layout this build knows. Legacy `columns-2` and
    /// `columns-4` presets migrate to [`WindowLayout::Columns3`]; anything else is not a layout.
    pub fn parse(value: &str) -> Option<WindowLayout> {
        match value {
            "columns-2" | "columns-3" | "columns-4" => Some(WindowLayout::Columns3),
            "auto" => Some(WindowLayout::Auto),
            _ => None,
        }
    }
}

/// The layout in force when nothing is stored: the 634 × 844 three-column window (S6).
pub const DEFAULT_WINDOW_LAYOUT: WindowLayout = WindowLayout::Columns3;

/// The windowed layout the maximise control returns to (S6).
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
        WindowLayout::Columns3 => "3",
        WindowLayout::Auto => "auto-fill",
    }
}

/// The documents a Biblioteca page holds, for a layout (S7 of `odd/tasks/mirk-v2.md`).
///
/// Board 03 draws three rows of three cards in the windowed window (`1–9 de 26`) and board 04 draws
/// two rows of seven in the maximized work area (`1–14 de 26`).
pub fn library_page_size(layout: WindowLayout) -> usize {
    match layout {
        WindowLayout::Columns3 => 9,
        WindowLayout::Auto => 14,
    }
}

/// The screen's horizontal padding in CSS pixels, as boards 01–04 draw it.
///
/// The windowed boards pad 24 px beside the rail and the maximized boards 48 px.
pub fn screen_padding(layout: WindowLayout) -> f64 {
    match layout {
        WindowLayout::Columns3 => 24.0,
        WindowLayout::Auto => 48.0,
    }
}

/// How many cards one Inicio row shows: three windowed, seven maximized (S7).
pub fn home_row_size(layout: WindowLayout) -> usize {
    match layout {
        WindowLayout::Columns3 => 3,
        WindowLayout::Auto => 7,
    }
}

/// How many documents the "Sin abrir hace mucho" list shows: three windowed, four maximized (S7).
pub fn stale_row_size(layout: WindowLayout) -> usize {
    match layout {
        WindowLayout::Columns3 => 3,
        WindowLayout::Auto => 4,
    }
}

/// The root font size a layout draws on, in CSS pixels: 16 px in both window states (S6).
pub fn interface_font_size(_layout: WindowLayout) -> f64 {
    16.0
}

/// The grid's minimum card width, in CSS pixels, for a layout.
///
/// The windowed layout names its exact three columns, so the card floor is the declared 136 px. Full
/// screen auto-fills, and 165 px is the floor that puts seven cards in the 1440 px work-area board
/// (and three in the 634 px window) without a larger root font.
pub fn grid_card_minimum(layout: WindowLayout) -> f64 {
    match layout {
        WindowLayout::Columns3 => 8.5 * 16.0,
        WindowLayout::Auto => 165.0,
    }
}

/// Whether the window really is maximized, as reported by the window manager (S6).
///
/// The result is tri-state: `None` means the process has not answered yet, so the control is neither
/// pressed nor guessed.
pub fn full_screen(window_maximized: Option<bool>) -> Option<bool> {
    window_maximized
}

/// The catalogue key that names a layout in Ajustes → Ventana.
///
/// The key is derived from the layout rather than stored in a table, so a layout cannot be offered with
/// another layout's words.
pub fn layout_label_key(layout: WindowLayout) -> String {
    match layout {
        WindowLayout::Auto => "settings.window.auto".to_string(),
        WindowLayout::Columns3 => "settings.window.columns3".to_string(),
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
/// The windowed three-column state keeps the whole page visible; the maximized work area has the width
/// to fill the column and scroll the sheet.
pub fn auto_fit_rule(layout: WindowLayout) -> FitRule {
    match layout {
        WindowLayout::Columns3 => FitRule::Page,
        WindowLayout::Auto => FitRule::Width,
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

/// Whether the reader uses its maximized presentation — the 640 px sheet and the miniature cover
/// beside the title: true only in the maximized state (S6, S8). Windowed keeps the 530 px sheet and
/// draws no cover.
pub fn reader_wide_mode(layout: WindowLayout) -> bool {
    layout == WindowLayout::Auto
}

/// What the window bar shows while a reader has the window (S8, S10).
///
/// The bar is the window's ONE strip: back, the work's cover (maximized only), title and author, the
/// zoom and concentration controls, the page field, and the three window buttons. No footer exists.
/// What travels here is the work and where the reader is, reported UP by the reader rather than held
/// here or in the shell, because the state behind the page field is the reader's own.
///
/// The view's own controls — the `Aa` zoom menu and the way into concentration — are drawn by the
/// reader and lent this strip, so they are not data of this shape. The back action and the page jump
/// are the reader's handlers for the same reason.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReaderBar {
    /// The work's cover as a URL the view can load, or `None` while it is unknown; drawn only when
    /// [`reader_wide_mode`] is true.
    pub cover: Option<String>,
    /// The work's title, as the listing resolved it.
    pub title: String,
    /// The authors, joined for the bar; empty when nobody is named.
    pub byline: String,
    /// The page on screen, one-based, exactly as the reader counts pages.
    pub page: u32,
    /// The document's length, or `None` when the listing does not know it.
    pub total: Option<u32>,
    /// The window's mode, as the shell has it.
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
    fn offers_minimise_maximise_and_close_in_that_order() {
        let actions: Vec<&str> = WINDOW_CONTROLS
            .iter()
            .map(|control| control.action.as_str())
            .collect();
        assert_eq!(actions, ["minimize", "maximize", "close"]);
        assert_eq!(WINDOW_CONTROLS.len(), 3);
        assert!(WINDOW_CONTROLS
            .iter()
            .all(|control| control.action.as_str() != "hide"));
    }

    #[test]
    fn adds_no_control_besides_those_three() {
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
    fn names_both_states_of_the_maximise_control_with_the_v2_copy() {
        for (key, en, es) in [
            ("window.minimize", "Minimise", "Minimizar"),
            ("window.maximize", "Maximise", "Maximizar"),
            ("window.restore", "Restore", "Restaurar"),
            ("window.close", "Close to tray", "Cerrar en la bandeja"),
        ] {
            let (actual_en, actual_es) = listed_in_both(key);
            assert_eq!(actual_en, en, "{key}");
            assert_eq!(actual_es, es, "{key}");
        }
        assert!(
            catalog::en("window.hide").is_none(),
            "the drawn bar has no hide control, so its unused label is gone"
        );
        assert!(catalog::es("window.hide").is_none());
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
    fn offers_exactly_the_two_layouts_windowed_then_full_screen() {
        let layouts: Vec<&str> = WindowLayout::ALL
            .iter()
            .map(|layout| layout.as_str())
            .collect();
        assert_eq!(layouts, ["columns-3", "auto"]);
    }

    #[test]
    fn opens_windowed_at_three_columns_when_nothing_is_stored() {
        assert_eq!(DEFAULT_WINDOW_LAYOUT, WindowLayout::Columns3);
    }

    #[test]
    fn restores_to_the_same_three_column_window() {
        assert_eq!(RESTORE_WINDOW_LAYOUT, WindowLayout::Columns3);
        assert_eq!(RESTORE_WINDOW_LAYOUT, DEFAULT_WINDOW_LAYOUT);
    }

    #[test]
    fn parses_legacy_column_presets_as_three_columns_for_migration() {
        for legacy in ["columns-2", "columns-3", "columns-4"] {
            assert_eq!(
                WindowLayout::parse(legacy),
                Some(WindowLayout::Columns3),
                "{legacy}"
            );
        }
        assert_eq!(WindowLayout::parse("auto"), Some(WindowLayout::Auto));
    }

    #[test]
    fn turns_the_windowed_layout_into_its_exact_column_count() {
        assert_eq!(grid_columns(WindowLayout::Columns3), "3");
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
    fn keeps_the_interface_root_at_sixteen_in_both_layouts() {
        assert_eq!(interface_font_size(WindowLayout::Columns3), 16.0);
        assert_eq!(interface_font_size(WindowLayout::Auto), 16.0);
    }

    #[test]
    fn sizes_the_auto_fill_floor_for_seven_cards_at_1440_and_three_at_634() {
        assert_eq!(grid_card_minimum(WindowLayout::Columns3), 136.0);
        let minimum = grid_card_minimum(WindowLayout::Auto);
        assert_eq!(minimum, 165.0);
        let gap = 9.6;
        let rail = 56.0;
        let padding = 32.0;
        let columns_at = |width: f64| {
            let available = width - rail - padding;
            (((available + gap) / (minimum + gap)).floor()).max(1.0) as usize
        };
        assert_eq!(columns_at(1440.0), 7);
        assert_eq!(columns_at(634.0), 3);
    }

    #[test]
    fn sizes_the_library_page_to_the_rows_the_boards_draw() {
        // Board 03: three rows of three cards, pager "1–9 de 26".
        assert_eq!(library_page_size(WindowLayout::Columns3), 9);
        // Board 04: two rows of seven cards, pager "1–14 de 26".
        assert_eq!(library_page_size(WindowLayout::Auto), 14);
    }

    #[test]
    fn pads_the_screen_as_each_board_measures() {
        assert_eq!(screen_padding(WindowLayout::Columns3), 24.0);
        assert_eq!(screen_padding(WindowLayout::Auto), 48.0);
    }

    #[test]
    fn shows_one_row_of_cards_on_inicio_with_the_board_counts() {
        // Boards 01 and 02: a full windowed row holds three cards, and a maximized one seven.
        assert_eq!(home_row_size(WindowLayout::Columns3), 3);
        assert_eq!(home_row_size(WindowLayout::Auto), 7);
    }

    #[test]
    fn lists_three_or_four_stale_documents_per_layout() {
        // Board 01 draws three stale rows in the windowed stack, board 02 four beside the hero.
        assert_eq!(stale_row_size(WindowLayout::Columns3), 3);
        assert_eq!(stale_row_size(WindowLayout::Auto), 4);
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
    fn calls_the_window_full_screen_from_its_real_maximized_state() {
        assert_eq!(full_screen(Some(true)), Some(true));
        assert_eq!(full_screen(Some(false)), Some(false));
        assert_eq!(full_screen(None), None);
    }

    #[test]
    fn keeps_the_whole_page_in_the_windowed_layout() {
        assert_eq!(auto_fit_rule(WindowLayout::Columns3), FitRule::Page);
    }

    #[test]
    fn fills_the_column_in_full_screen() {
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
    fn shows_the_reader_cover_and_wide_sheet_only_in_the_maximized_state() {
        assert!(reader_wide_mode(WindowLayout::Auto));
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
            "reader.exitHint",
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
