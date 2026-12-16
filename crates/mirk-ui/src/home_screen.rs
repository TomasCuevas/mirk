//! Inicio in the V2 boards 01 and 02 (S7 of `odd/tasks/mirk-v2.md`).
//!
//! The screen opens with the single "Seguir leyendo" hero for the most recently read document in
//! progress, then "En curso" and "Terminados" as one row of cover cards each, and "Sin abrir hace
//! mucho" as a hairline list with a quiet "Abrir" action. The maximized window puts the hero and the
//! stale list side by side in the top band; the windowed one stacks them. The old carousel arrows,
//! panels and "Lista completa" pills are gone, and a truly empty library shows the V2 empty plate
//! instead of an invented hero.

use gpui::{div, prelude::*, px, svg, AnyElement, SharedString};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    describe_authors, describe_stale_when, display_title, home_hero, library_view, FailureReason,
    HomeCategory, HomeHero, LibraryEntry, LibraryView,
};
use mirk_ui_model::screens::{category_title, Screen};
use mirk_ui_model::window::{home_row_size, stale_row_size, WindowLayout};

pub use crate::actions::NavigateAction;
use crate::book_card::{self, CardAction, CardActions};
use crate::book_grid;
use crate::covers::CoverCache;
use crate::theme;

const ICON_EMPTY_LIBRARY: &[u8] = include_bytes!("../assets/illustrations/empty-library.svg");
const ICON_PLUS: &[u8] = include_bytes!("../assets/icons/plus.svg");

/// Whether the hero and the stale list share the top band, as board 02 does when maximized.
pub fn section_is_side_by_side(layout: WindowLayout) -> bool {
    matches!(layout, WindowLayout::Auto)
}

/// The cards one Inicio section shows: a single board row (three windowed, seven maximized).
pub fn section_cards(entries: &[LibraryEntry], layout: WindowLayout) -> &[LibraryEntry] {
    let limit = home_row_size(layout).min(entries.len());
    &entries[..limit]
}

/// The stale rows the "Sin abrir hace mucho" list shows: three windowed, four maximized.
pub fn stale_rows(layout: WindowLayout) -> usize {
    stale_row_size(layout)
}

/// The V2 empty-library plate (board 10, "Biblioteca vacía"): the illustration, the title, the note
/// and the one loud "Agregar carpeta" action that routes to Ajustes (S7).
pub fn empty_library(t: &Translate, on_navigate: &NavigateAction) -> AnyElement {
    let action_label = t.get("library.emptyAction");
    let navigate = on_navigate.clone();
    div()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .py(px(24.0))
        .px(px(28.0))
        .text_center()
        .child(
            theme::illustration(ICON_EMPTY_LIBRARY)
                .w(px(168.0))
                .h(px(132.0))
                .object_fit(gpui::ObjectFit::Contain),
        )
        .child(
            div()
                .mt(px(8.0))
                .font_family(theme::FONT_DISPLAY)
                .font_weight(theme::weight_regular())
                .text_size(px(27.0))
                .line_height(px(31.0))
                .text_color(theme::fg())
                .child(SharedString::from(t.get("library.emptyTitle"))),
        )
        .child(
            div()
                .mt(px(10.0))
                .max_w(px(310.0))
                .text_size(theme::text_sm())
                .line_height(px(20.2))
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("library.emptyBody"))),
        )
        .child(
            div()
                .id("empty-add-folder")
                .mt(px(18.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(16.0))
                .py(px(9.0))
                .rounded(theme::r_sm())
                .bg(theme::fg())
                .text_color(theme::fg_on_loud())
                .text_size(theme::text_sm())
                .font_weight(theme::weight_semibold())
                .cursor_pointer()
                .hover(|style| style.bg(theme::primary_hover()))
                .aria_label(SharedString::from(action_label.clone()))
                .on_click(move |_event, window, cx| {
                    navigate(Screen::Settings, window, cx);
                })
                .child(
                    svg()
                        .data(ICON_PLUS)
                        .size(px(16.0))
                        .text_color(theme::fg_on_loud()),
                )
                .child(SharedString::from(action_label)),
        )
        .into_any_element()
}

/// The shell state Inicio draws from for a frame.
pub struct HomeView<'a> {
    pub entries: &'a [LibraryEntry],
    pub sections: &'a [(HomeCategory, Vec<LibraryEntry>)],
    pub in_flight: bool,
    pub error: Option<&'a FailureReason>,
    pub layout: WindowLayout,
    pub window_width: Option<f64>,
    /// The instant the sections were measured against, so the stale ages agree with them.
    pub now: i64,
    pub t: Translate,
    pub covers: &'a CoverCache,
    pub on_open_document: &'a CardAction,
    pub on_open_folder: &'a CardAction,
    pub on_edit_document: &'a CardAction,
    pub on_navigate: &'a NavigateAction,
}

/// The screen's title in the display face.
fn heading(label: String) -> impl IntoElement {
    div()
        .font_family(theme::FONT_DISPLAY)
        .font_weight(theme::weight_regular())
        .text_size(theme::display())
        .line_height(px(33.0))
        .text_color(theme::fg())
        .child(SharedString::from(label))
}

/// One of the screen's state sentences: muted, or the danger colour for the listing's failure.
fn state_line(text: String, is_error: bool) -> impl IntoElement {
    div()
        .mt(px(16.0))
        .text_size(theme::text_base())
        .text_color(if is_error {
            theme::danger()
        } else {
            theme::fg_muted()
        })
        .child(SharedString::from(text))
}

/// The small uppercase section label, its hairline rule and, when asked, its count (boards 01–02).
fn section_header(label: String, count: Option<usize>, margin_top: f32) -> impl IntoElement {
    let count = count.map(|value| value.to_string()).unwrap_or_default();
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .mt(px(margin_top))
        .mb(px(12.0))
        .w_full()
        .child(
            div()
                .text_size(theme::text_xs())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg_muted())
                .child(SharedString::from(label.to_uppercase())),
        )
        .child(div().flex_1().h(px(1.0)).bg(theme::line()))
        .child(
            div()
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(count)),
        )
}

/// The "Seguir leyendo" hero: the cover with its progress line and the one loud way to continue.
fn hero_block(
    hero: &HomeHero,
    layout: WindowLayout,
    t: &Translate,
    covers: &CoverCache,
    on_open_document: &CardAction,
) -> impl IntoElement {
    let wide = layout == WindowLayout::Auto;
    let art_width = if wide { 220.0 } else { 168.0 };
    let title = display_title(&hero.entry).to_string();
    let authors = describe_authors(&hero.entry.authors, t);
    let resume_label = t.get("library.continueResume");
    let open = on_open_document.clone();
    let entry = hero.entry.clone();

    let mut facts = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .mt(px(2.0))
        .child(
            div()
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(hero.percent.clone())),
        );
    if let Some(pages) = hero.pages.clone() {
        facts = facts.child(
            div()
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(pages)),
        );
    }

    let mut info = div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.0))
        .flex_1()
        .min_w(px(0.0))
        .child(
            div()
                .text_size(theme::text_xs())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("library.continue").to_uppercase())),
        )
        .child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .font_weight(theme::weight_regular())
                .text_size(if wide { px(34.0) } else { px(26.0) })
                .line_height(if wide { px(38.0) } else { px(29.0) })
                .text_color(theme::fg())
                .child(SharedString::from(title.clone())),
        );
    if let Some(authors) = authors {
        info = info.child(
            div()
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(authors)),
        );
    }
    info = info.child(facts).child(
        div()
            .id("home-hero-continue")
            .flex()
            .items_center()
            .gap(px(8.0))
            .mt(px(2.0))
            .px(px(16.0))
            .py(px(9.0))
            .rounded(theme::r_sm())
            .bg(theme::fg())
            .text_color(theme::fg_on_loud())
            .text_size(theme::text_sm())
            .font_weight(theme::weight_semibold())
            .cursor_pointer()
            .hover(|style| style.bg(theme::primary_hover()))
            .aria_label(SharedString::from(format!("{resume_label}: {title}")))
            .on_click(move |_event, window, cx| open(&entry, window, cx))
            .child(SharedString::from(resume_label)),
    );

    div()
        .flex()
        .flex_row()
        .items_start()
        .gap(if wide { px(40.0) } else { px(24.0) })
        .w_full()
        .min_w(px(0.0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(8.0))
                .w(px(art_width))
                .child(book_card::cover_frame(&hero.entry, t, covers))
                .child(book_card::progress_bar(hero.fraction)),
        )
        .child(info)
}

/// The "Sin abrir hace mucho" hairline list: title, author, age in days and a quiet "Abrir".
fn stale_section(
    items: &[LibraryEntry],
    layout: WindowLayout,
    now: i64,
    in_band: bool,
    t: &Translate,
    on_open_document: &CardAction,
) -> impl IntoElement {
    let shown = &items[..stale_rows(layout).min(items.len())];
    let mut list = div().flex().flex_col().w_full();

    for item in shown {
        let title = display_title(item).to_string();
        let authors = describe_authors(&item.authors, t);
        let when = describe_stale_when(item, now, t);
        let open = on_open_document.clone();
        let entry = item.clone();
        let open_label = t.get("home.stale.open");

        let mut row = div()
            .id(SharedString::from(format!("home-stale-{}", item.id)))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .w_full()
            .py(px(12.0))
            .border_b_1()
            .border_color(theme::line())
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(theme::text_sm())
                    .font_weight(theme::weight_medium())
                    .text_color(theme::fg())
                    .child(SharedString::from(title.clone())),
            );
        if let Some(authors) = authors {
            row = row.child(
                div()
                    .whitespace_nowrap()
                    .text_size(theme::text_xs())
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(authors)),
            );
        }
        if let Some(when) = when {
            row = row.child(
                div()
                    .whitespace_nowrap()
                    .text_size(theme::text_xs())
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(when)),
            );
        }
        row = row.child(
            div()
                .id(SharedString::from(format!("home-stale-open-{}", item.id)))
                .flex_none()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(theme::r_sm())
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
                .aria_label(SharedString::from(
                    t.with("card.openDocument", &[("title", &title)]),
                ))
                .on_click(move |_event, window, cx| open(&entry, window, cx))
                .child(SharedString::from(open_label)),
        );
        list = list.child(row);
    }

    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .child(section_header(
            t.get("home.stale.title"),
            None,
            if in_band { 22.0 } else { 26.0 },
        ))
        .child(list)
}

/// The note a library with documents but no reading records shows instead of invented sections.
fn no_records_note(t: &Translate, on_navigate: &NavigateAction) -> impl IntoElement {
    let navigate = on_navigate.clone();
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.0))
        .mt(px(22.0))
        .child(
            div()
                .text_size(theme::text_base())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg())
                .child(SharedString::from(t.get("home.firstRun.noRecords.title"))),
        )
        .child(
            div()
                .max_w(px(520.0))
                .text_size(theme::text_sm())
                .line_height(px(18.9))
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("home.firstRun.noRecords.body"))),
        )
        .child(
            div()
                .id("home-no-records-action")
                .mt(px(4.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(theme::r_sm())
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
                .on_click(move |_event, window, cx| {
                    navigate(Screen::Library, window, cx);
                })
                .child(SharedString::from(t.get("home.firstRun.noRecords.action"))),
        )
}

/// Renders Inicio: its heading, its states, the hero, the two card rows and the stale list.
pub fn render(view: HomeView<'_>) -> AnyElement {
    let HomeView {
        entries,
        sections,
        in_flight,
        error,
        layout,
        window_width,
        now,
        t,
        covers,
        on_open_document,
        on_open_folder,
        on_edit_document,
        on_navigate,
    } = view;
    let card_actions = CardActions {
        open_document: on_open_document,
        open_folder: on_open_folder,
        edit_document: on_edit_document,
    };
    let root = div()
        .flex()
        .flex_col()
        .w_full()
        .child(heading(t.get("home.heading")));

    let state = library_view(entries, in_flight);
    if state == LibraryView::Loading {
        return root
            .child(state_line(t.get("library.loading"), false))
            .into_any_element();
    }
    if let Some(failure) = error {
        let message = t.error_sentence(failure.reason_code.as_deref());
        let line = t.with("library.error", &[("message", &message)]);
        return root.child(state_line(line, true)).into_any_element();
    }
    if entries.is_empty() {
        return root
            .child(empty_library(&t, on_navigate))
            .into_any_element();
    }

    let section_items = |category: HomeCategory| -> &[LibraryEntry] {
        sections
            .iter()
            .find(|(candidate, _)| *candidate == category)
            .map(|(_, items)| items.as_slice())
            .unwrap_or(&[])
    };
    let in_progress = section_items(HomeCategory::InProgress);
    let finished = section_items(HomeCategory::Finished);
    let stale = section_items(HomeCategory::Stale);
    let hero = home_hero(entries, now, &t);

    if hero.is_none() && in_progress.is_empty() && finished.is_empty() && stale.is_empty() {
        return root
            .child(no_records_note(&t, on_navigate))
            .into_any_element();
    }

    let mut root = root;
    let side_by_side = section_is_side_by_side(layout);

    if side_by_side {
        if hero.is_some() || !stale.is_empty() {
            let mut band = div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(48.0))
                .w_full()
                .mt(px(22.0))
                .pb(px(26.0))
                .border_b_1()
                .border_color(theme::line());
            if let Some(hero) = hero.as_ref() {
                band = band.child(
                    div()
                        .flex_grow(1.1)
                        .flex_shrink(1.0)
                        .flex_basis(px(0.0))
                        .min_w(px(0.0))
                        .child(hero_block(hero, layout, &t, covers, on_open_document)),
                );
            }
            if !stale.is_empty() {
                band = band.child(
                    div()
                        .flex_grow(1.0)
                        .flex_shrink(1.0)
                        .flex_basis(px(0.0))
                        .min_w(px(0.0))
                        .child(stale_section(
                            stale,
                            layout,
                            now,
                            true,
                            &t,
                            on_open_document,
                        )),
                );
            }
            root = root.child(band);
        }
    } else if let Some(hero) = hero.as_ref() {
        root = root.child(
            div()
                .w_full()
                .mt(px(22.0))
                .pb(px(26.0))
                .border_b_1()
                .border_color(theme::line())
                .child(hero_block(hero, layout, &t, covers, on_open_document)),
        );
    }

    for (category, id_prefix) in [
        (HomeCategory::InProgress, "home-in-progress"),
        (HomeCategory::Finished, "home-finished"),
    ] {
        let items = section_items(category);
        if items.is_empty() {
            continue;
        }
        root = root
            .child(section_header(
                category_title(category, &t),
                Some(items.len()),
                26.0,
            ))
            .child(book_grid::render_row(
                id_prefix,
                section_cards(items, layout),
                layout,
                window_width,
                t,
                covers,
                &card_actions,
            ));
    }

    if !side_by_side && !stale.is_empty() {
        root = root.child(stale_section(
            stale,
            layout,
            now,
            false,
            &t,
            on_open_document,
        ));
    }

    root.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_library_model::library::{LibraryEntry, Progress};
    use mirk_ui_model::window::home_row_size;

    fn entry(id: i64) -> LibraryEntry {
        LibraryEntry {
            id,
            path: format!("/library/{id}.pdf"),
            title: format!("Document {id}"),
            user_title: None,
            authors: Vec::new(),
            reader_authors: Vec::new(),
            pages: Some(10),
            progress: Some(Progress {
                page: 1,
                total: Some(10),
                source: "native".to_string(),
                confidence: "exact".to_string(),
                recorded_at: None,
                read_at: None,
            }),
            cover_page: None,
            cover_image: None,
            cover_source: None,
        }
    }

    #[test]
    fn shows_one_board_row_of_a_section_and_caps_the_rest() {
        let long: Vec<LibraryEntry> = (0..9).map(entry).collect();
        assert_eq!(home_row_size(WindowLayout::Columns3), 3);
        assert_eq!(section_cards(&long, WindowLayout::Columns3).len(), 3);
        assert_eq!(section_cards(&long, WindowLayout::Auto).len(), 7);

        let short: Vec<LibraryEntry> = (0..2).map(entry).collect();
        assert_eq!(section_cards(&short, WindowLayout::Auto).len(), 2);
        assert_eq!(section_cards(&short, WindowLayout::Columns3).len(), 2);
    }

    #[test]
    fn puts_the_stale_list_beside_the_hero_only_in_the_maximized_window() {
        assert!(!section_is_side_by_side(WindowLayout::Columns3));
        assert!(section_is_side_by_side(WindowLayout::Auto));
        assert_eq!(stale_rows(WindowLayout::Columns3), 3);
        assert_eq!(stale_rows(WindowLayout::Auto), 4);
    }
}
