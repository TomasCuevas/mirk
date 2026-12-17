//! One library card in the V2 boards 01–04 (S7 of `odd/tasks/mirk-v2.md`).
//!
//! The card is a bare cover frame, the determinate progress line under it, the title, the author and a
//! hairline facts row that states the percentage and the total pages. Every card states progress as a
//! percentage from 0 % to 100 % — never a current page — with a small marker whose shape and colour
//! say the state: a hollow ring for nothing read, a brand-mid dot while in progress, a success dot when
//! finished. The actions over the cover (edit, containing folder) only appear on hover, and the cover
//! and the title still open the document.
//!
//! Every decision about what those words say and which percentage applies lives in
//! `mirk-library-model`; this module only draws it.

use std::rc::Rc;

use gpui::{div, img, prelude::*, px, svg, AnyElement, App, ObjectFit, SharedString, Window};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    cover_editor, describe_authors, describe_progress_view, display_title, CoverSource,
    LibraryEntry, ProgressView,
};
use mirk_store::page_cover_file_name;

use crate::covers::CoverCache;
use crate::theme;

const ICON_FOLDER: &[u8] = include_bytes!("../assets/icons/folder.svg");
const ICON_PENCIL: &[u8] = include_bytes!("../assets/icons/pencil.svg");
/// The dog-ear wedge cut from the cover's top-right corner, matching the V2 boards' `clip-path`.
const CORNER_CUT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14" width="14" height="14"><path d="M0 0H14V14Z" fill="currentColor"/></svg>"##;

/// What a card's action does with the document it belongs to.
pub type CardAction = Rc<dyn Fn(&LibraryEntry, &mut Window, &mut App)>;

/// The three document actions a card's controls react to, borrowed from the shell.
pub struct CardActions<'a> {
    pub open_document: &'a CardAction,
    pub open_folder: &'a CardAction,
    pub edit_document: &'a CardAction,
}

/// The small marker a card draws beside its percentage (S7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProgressState {
    /// Nothing recorded yet: a hollow ring beside `0 %`.
    Unstarted,
    /// Between 1 % and 99 %: a brand-mid dot.
    Active,
    /// 100 %: a success dot.
    Done,
}

/// The marker rule: 100 % is done, 0 % is unstarted, anything between is in progress.
pub fn progress_state(view: &ProgressView) -> ProgressState {
    if view.complete {
        ProgressState::Done
    } else if view.percent == 0 {
        ProgressState::Unstarted
    } else {
        ProgressState::Active
    }
}

/// The cover file name inside the covers directory, or `None` when no cover applies.
///
/// The stored choice is `cover_editor(entry).source` — the model's rule, never re-derived here. A
/// reader image that is absent or blank falls back to the page choice the model already selected.
pub fn cover_file_name(entry: &LibraryEntry) -> Option<String> {
    let editor = cover_editor(entry);
    let page_name = || page_cover_file_name(entry.id, &entry.path, entry.cover_page.unwrap_or(0));
    match editor.source {
        CoverSource::Image if editor.has_image => {
            let name = entry.cover_image.as_deref()?.trim();
            if name.is_empty() {
                Some(page_name())
            } else {
                Some(name.to_string())
            }
        }
        _ => Some(page_name()),
    }
}

/// The diagonal cut at the cover's top-right corner (boards 01–04): a canvas-coloured wedge over
/// the cover frame, since GPUI has no CSS `clip-path`.
fn corner_cut() -> impl IntoElement {
    div().absolute().top(px(0.0)).right(px(0.0)).child(
        svg()
            .data(CORNER_CUT)
            .size(px(14.0))
            .text_color(theme::canvas()),
    )
}

/// The hairline around a cover, painted as an inner layer so the corner wedge can cover the cut
/// edge after it. A frame border on the outer box paints above children and leaves a rounded outline
/// over the notch instead of a real cut.
fn cover_border() -> impl IntoElement {
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .rounded(theme::r_md())
        .border_1()
        .border_color(theme::line())
}

/// The cover frame a card and the Inicio hero draw (S7): the 9/11 sheet with a dog-ear corner cut.
///
/// The 9/11 box belongs to the frame, not the `img`: GPUI's image element replaces an `Auto` height
/// with the image's own pixel height, which made the card as tall as the cover file and cropped the
/// artwork instead of fitting it. With no cover on disk the placeholder keeps its sentence.
pub fn cover_frame(entry: &LibraryEntry, t: &Translate, covers: &CoverCache) -> AnyElement {
    match covers.path(entry) {
        Some(path) => div()
            .relative()
            .w_full()
            .aspect_ratio(9.0 / 11.0)
            .overflow_hidden()
            .rounded(theme::r_md())
            .bg(theme::surface_1())
            .child(img(path).size_full().object_fit(ObjectFit::Cover))
            .child(cover_border())
            .child(corner_cut())
            .into_any_element(),
        None => div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .aspect_ratio(9.0 / 11.0)
            .overflow_hidden()
            .rounded(theme::r_md())
            .bg(theme::surface_1())
            .text_center()
            .text_size(theme::text_xs())
            .text_color(theme::fg_subtle())
            .child(SharedString::from(t.get("card.cover")))
            .child(cover_border())
            .child(corner_cut())
            .into_any_element(),
    }
}

/// The 2 px determinate bar under the cover, filled to the percentage the card states (S7).
pub fn progress_bar(fraction: f64) -> impl IntoElement {
    let fill = fraction.clamp(0.0, 1.0) as f32;
    div()
        .w_full()
        .h(px(2.0))
        .rounded(px(2.0))
        .bg(theme::surface_3())
        .overflow_hidden()
        .child(
            div()
                .h(px(2.0))
                .w(gpui::relative(fill))
                .rounded(px(2.0))
                .bg(theme::brand_mid()),
        )
}

/// The small state marker beside the percentage.
fn state_marker(state: ProgressState) -> impl IntoElement {
    let dot = div().flex_none().size(px(6.0)).rounded_full();
    match state {
        ProgressState::Unstarted => dot
            .border_1()
            .border_color(theme::line_strong())
            .bg(gpui::transparent_black()),
        ProgressState::Active => dot.bg(theme::brand_mid()),
        ProgressState::Done => dot.bg(theme::success()),
    }
}

/// Renders one library card at `width` logical pixels wide.
pub fn render(
    id_prefix: &str,
    entry: &LibraryEntry,
    t: Translate,
    width: f32,
    covers: &CoverCache,
    actions: &CardActions<'_>,
) -> impl IntoElement {
    let on_open_document = actions.open_document;
    let on_open_folder = actions.open_folder;
    let on_edit_document = actions.edit_document;
    let view = describe_progress_view(entry, &t);
    let state = progress_state(&view);
    let authors = describe_authors(&entry.authors, &t);
    let title = display_title(entry).to_string();

    let group = format!("card-{id_prefix}-{}", entry.id);

    let open_from_cover = {
        let entry = entry.clone();
        let action = on_open_document.clone();
        move |_event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            action(&entry, window, cx)
        }
    };
    let open_from_title = {
        let entry = entry.clone();
        let action = on_open_document.clone();
        move |_event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            action(&entry, window, cx)
        }
    };
    let open_folder = {
        let entry = entry.clone();
        let action = on_open_folder.clone();
        move |_event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            // The pill sits over the cover, which has its own open handler: without stopping the
            // event the cover's handler runs after this one and opens the document as well.
            cx.stop_propagation();
            action(&entry, window, cx)
        }
    };
    let edit_document = {
        let entry = entry.clone();
        let action = on_edit_document.clone();
        move |_event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            action(&entry, window, cx)
        }
    };

    let cover = cover_frame(entry, &t, covers);
    let cover_wrap = div()
        .relative()
        .w_full()
        .child(
            div()
                .id(SharedString::from(format!(
                    "{id_prefix}-{}-cover",
                    entry.id
                )))
                .block()
                .w_full()
                .p_0()
                .cursor_pointer()
                .aria_label(SharedString::from(
                    t.with("card.openDocument", &[("title", &title)]),
                ))
                .on_click(open_from_cover)
                .child(cover),
        )
        .child(
            div()
                .id(SharedString::from(format!("{id_prefix}-{}-edit", entry.id)))
                .group_hover(group.clone(), |style| style.opacity(1.0))
                .absolute()
                .top(px(4.8))
                .left(px(4.8))
                .flex()
                .items_center()
                .justify_center()
                .size(px(27.2))
                .p_0()
                .border_1()
                .border_color(theme::cover_pill_border())
                .rounded(theme::r_sm())
                .bg(theme::cover_pill_bg())
                .opacity(0.0)
                .cursor_pointer()
                .text_color(theme::fg())
                .hover(|style| style.bg(theme::cover_pill_bg_hover()).opacity(1.0))
                .aria_label(SharedString::from(
                    t.with("card.editDocument", &[("title", &title)]),
                ))
                .on_click(edit_document)
                .child(
                    svg()
                        .data(ICON_PENCIL)
                        .size(px(18.0))
                        .text_color(theme::fg()),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!(
                    "{id_prefix}-{}-folder",
                    entry.id
                )))
                .group_hover(group.clone(), |style| style.opacity(1.0))
                .absolute()
                .top(px(4.8))
                .right(px(4.8))
                .flex()
                .items_center()
                .justify_center()
                .size(px(27.2))
                .p_0()
                .border_1()
                .border_color(theme::cover_pill_border())
                .rounded(theme::r_sm())
                .bg(theme::cover_pill_bg())
                .opacity(0.0)
                .cursor_pointer()
                .text_color(theme::fg())
                .hover(|style| style.bg(theme::cover_pill_bg_hover()).opacity(1.0))
                .aria_label(SharedString::from(t.get("card.openFolder")))
                .on_click(open_folder)
                .child(
                    svg()
                        .data(ICON_FOLDER)
                        .size(px(18.0))
                        .text_color(theme::fg()),
                ),
        );

    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(progress_bar(view.fraction))
        .child(
            div()
                .id(SharedString::from(format!(
                    "{id_prefix}-{}-title",
                    entry.id
                )))
                .block()
                .w_full()
                .p_0()
                .text_left()
                .cursor_pointer()
                .on_click(open_from_title)
                .child(
                    div()
                        .line_clamp(2)
                        .text_size(theme::text_sm())
                        .font_weight(theme::weight_medium())
                        .line_height(px(16.9))
                        .text_color(theme::fg())
                        .child(SharedString::from(title.clone())),
                ),
        );

    if let Some(authors) = authors {
        body = body.child(
            div()
                .w_full()
                .mt(px(-4.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(10.0))
                .line_height(px(13.0))
                .text_color(theme::fg_muted())
                .child(SharedString::from(authors)),
        );
    }

    let facts_left = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(state_marker(state))
        .child(
            div()
                .text_size(theme::text_xs())
                .line_height(px(14.0))
                .text_color(theme::fg_muted())
                .child(SharedString::from(view.marker.clone())),
        );

    let mut facts = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .w_full()
        .pt(px(4.0))
        .child(facts_left);

    if let Some(pages) = entry.pages {
        facts = facts.child(
            div()
                .whitespace_nowrap()
                .text_size(theme::text_xs())
                .line_height(px(14.0))
                .text_color(theme::fg_muted())
                .child(SharedString::from(
                    t.with("library.pages", &[("count", &pages.to_string())]),
                )),
        );
    }

    body = body.child(facts);

    div()
        .id(SharedString::from(format!("{id_prefix}-{}-card", entry.id)))
        .group(group)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w(px(width))
        .min_w(px(0.0))
        .child(cover_wrap)
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;
    use mirk_library_model::library::{
        describe_progress_view, CoverSource, LibraryEntry, Progress,
    };

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn entry() -> LibraryEntry {
        LibraryEntry {
            id: 7,
            path: "/library/seven.pdf".to_string(),
            title: "Seven".to_string(),
            user_title: None,
            authors: Vec::new(),
            reader_authors: Vec::new(),
            pages: Some(10),
            progress: None,
            cover_page: None,
            cover_image: None,
            cover_source: None,
        }
    }

    fn progress(page: u32, total: Option<u32>) -> Progress {
        Progress {
            page,
            total,
            source: "native".to_string(),
            confidence: "exact".to_string(),
            recorded_at: None,
            read_at: None,
        }
    }

    #[test]
    fn marks_an_unstarted_card_hollow_a_reading_one_active_and_a_finished_one_done() {
        let unstarted = entry();
        assert_eq!(
            progress_state(&describe_progress_view(&unstarted, &english())),
            ProgressState::Unstarted
        );

        let mut reading = entry();
        reading.progress = Some(progress(3, Some(10)));
        let view = describe_progress_view(&reading, &english());
        assert_eq!(view.percent, 40);
        assert_eq!(progress_state(&view), ProgressState::Active);

        let mut finished = entry();
        finished.progress = Some(progress(9, Some(10)));
        let view = describe_progress_view(&finished, &english());
        assert_eq!(view.percent, 100);
        assert_eq!(progress_state(&view), ProgressState::Done);
    }

    #[test]
    fn names_the_cover_file_the_stored_choice_asks_for() {
        let mut image = entry();
        image.cover_image = Some("7-cover.png".to_string());
        image.cover_source = Some(CoverSource::Image);
        assert_eq!(cover_file_name(&image), Some("7-cover.png".to_string()));

        let mut page = entry();
        page.cover_page = Some(4);
        page.cover_source = Some(CoverSource::Page);
        assert_eq!(
            cover_file_name(&page),
            Some(page_cover_file_name(7, "/library/seven.pdf", 4))
        );

        let mut unset = entry();
        unset.cover_source = None;
        assert_eq!(
            cover_file_name(&unset),
            Some(page_cover_file_name(7, "/library/seven.pdf", 0))
        );
    }

    #[test]
    fn falls_back_to_the_page_when_the_image_choice_has_no_file() {
        let mut blank = entry();
        blank.cover_source = Some(CoverSource::Image);
        blank.cover_image = Some("   ".to_string());
        assert_eq!(
            cover_file_name(&blank),
            Some(page_cover_file_name(7, "/library/seven.pdf", 0))
        );
    }

    #[test]
    fn page_cover_names_separate_documents_that_reuse_the_same_id_and_page() {
        let mut first = entry();
        first.cover_page = Some(2);
        let mut second = first.clone();
        second.path = "/library/another.pdf".to_string();
        let first_name = cover_file_name(&first).expect("the first page cover");
        let second_name = cover_file_name(&second).expect("the second page cover");
        assert_ne!(first_name, second_name);
        assert_eq!(first_name, page_cover_file_name(7, "/library/seven.pdf", 2));
        assert_eq!(
            second_name,
            page_cover_file_name(7, "/library/another.pdf", 2)
        );
    }
}
