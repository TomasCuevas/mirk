//! One library tile (`BookCard.svelte`).
//!
//! The card states the document's own title, the authors as a sentence, the progress bar with its
//! number, and the three actions: open the document (cover and title), open its containing folder, and
//! open the document editor. Every decision about what those words say and which document is finished
//! lives in `mirk-library-model`; this module only draws it.
//!
//! The provenance sentence (`recorded by Evince`) is deliberately drawn nowhere the card is: the owner
//! found it cramped against the card's bottom edge and the title, and uninformative (T21). The store
//! still records the provenance and the model still derives its wording; only the line is gone.

use std::rc::Rc;

use gpui::{
    div, img, prelude::*, px, rgb, svg, AnyElement, App, ObjectFit, Rgba, SharedString, Window,
};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    cover_editor, describe_authors, describe_progress_view, display_title, CoverSource,
    LibraryEntry,
};

use crate::covers::CoverCache;
use crate::theme;

const ICON_FOLDER: &[u8] = include_bytes!("../assets/icons/folder.svg");
const ICON_PENCIL: &[u8] = include_bytes!("../assets/icons/pencil.svg");

/// What a card's action does with the document it belongs to.
pub type CardAction = Rc<dyn Fn(&LibraryEntry, &mut Window, &mut App)>;

/// The three document actions a card's controls react to, borrowed from the shell.
pub struct CardActions<'a> {
    pub open_document: &'a CardAction,
    pub open_folder: &'a CardAction,
    pub edit_document: &'a CardAction,
}

/// Parses the `rgb(r, g, b)` colour `mirk-library-model` computes for a progress fill.
pub fn parse_rgb(value: &str) -> Option<Rgba> {
    let inner = value.strip_prefix("rgb(")?.strip_suffix(')')?;
    let mut channels = inner.split(',').map(|part| part.trim().parse::<u8>().ok());
    let red = channels.next()??;
    let green = channels.next()??;
    let blue = channels.next()??;
    if channels.next().is_some() {
        return None;
    }
    Some(rgb(((red as u32) << 16)
        | ((green as u32) << 8)
        | blue as u32))
}

/// Where the marker's centre sits on a bar of `bar_width`, clamped inside the ends.
///
/// The pill is 3.4 em wide at 10 px (34 px) and the finished pill 4.2 em (42 px), so half of it is
/// the inset that keeps the number from hanging off the bar at either end.
pub fn marker_center(fraction: f64, bar_width: f32, complete: bool) -> f32 {
    let half = if complete { 21.0 } else { 17.0 };
    if bar_width <= half * 2.0 {
        return (bar_width / 2.0).max(0.0);
    }
    let at = (fraction.clamp(0.0, 1.0) as f32) * bar_width;
    at.clamp(half, bar_width - half)
}

/// The cover file name inside the covers directory, or `None` when no cover applies.
///
/// The stored choice is `cover_editor(entry).source` — the model's rule, never re-derived here. A
/// reader image that is absent or blank falls back to the page choice the model already selected.
pub fn cover_file_name(entry: &LibraryEntry) -> Option<String> {
    let editor = cover_editor(entry);
    match editor.source {
        CoverSource::Image if editor.has_image => {
            let name = entry.cover_image.as_deref()?.trim();
            if name.is_empty() {
                Some(format!(
                    "{}-p{}.png",
                    entry.id,
                    entry.cover_page.unwrap_or(0)
                ))
            } else {
                Some(name.to_string())
            }
        }
        _ => Some(format!(
            "{}-p{}.png",
            entry.id,
            entry.cover_page.unwrap_or(0)
        )),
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
    let authors = describe_authors(&entry.authors, &t);
    let title = display_title(entry).to_string();
    let inner_width = (width - 2.0 * (7.2 + 1.0)).max(0.0);
    let marker_width = if view.complete { 42.0 } else { 34.0 };
    let marker_left =
        marker_center(view.marker_at, inner_width, view.complete) - marker_width / 2.0;
    let fill_color = parse_rgb(&view.color).unwrap_or_else(theme::fg_muted);

    let group = format!("card-{id_prefix}-{}", entry.id);
    let cover_file = covers.path(entry);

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

    let cover_inner: AnyElement = match cover_file {
        // The 9/11 box belongs to the frame, not the `img`: GPUI's image element replaces an Auto
        // height with the image's own pixel height, which made the card as tall as the cover file
        // and cropped the artwork instead of fitting it.
        Some(path) => div()
            .w_full()
            .aspect_ratio(9.0 / 11.0)
            .overflow_hidden()
            .rounded(theme::r_md())
            .border_1()
            .border_color(theme::line())
            .bg(theme::surface_1())
            .child(img(path).size_full().object_fit(ObjectFit::Cover))
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .aspect_ratio(9.0 / 11.0)
            .border_1()
            .border_color(theme::line())
            .rounded(theme::r_md())
            .bg(theme::surface_1())
            .text_center()
            .text_size(px(11.0))
            .text_color(theme::fg_subtle())
            .child(SharedString::from(t.get("card.cover")))
            .into_any_element(),
    };

    let mut cover_wrap = div()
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
                .child(cover_inner),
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

    if let Some(pages) = entry.pages {
        cover_wrap = cover_wrap.child(
            div()
                .absolute()
                .bottom(px(4.8))
                .right(px(4.8))
                .px(px(6.4))
                .py(px(2.4))
                .border_1()
                .border_color(theme::line())
                .rounded(theme::r_xs())
                .bg(theme::cover_badge_bg())
                .text_size(px(10.0))
                .text_color(theme::fg_muted())
                .child(SharedString::from(
                    t.with("library.pages", &[("count", &pages.to_string())]),
                )),
        );
    }

    let mut body = div().flex().flex_col().gap(px(5.6)).w_full().child(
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
                    .font_weight(theme::weight_semibold())
                    .line_height(px(16.9))
                    .text_color(theme::fg())
                    .child(SharedString::from(title.clone())),
            ),
    );

    if let Some(authors) = authors {
        body = body.child(
            div()
                .text_size(theme::text_xs())
                .line_height(px(14.9))
                .text_color(theme::fg_muted())
                .child(SharedString::from(
                    t.with("library.author", &[("author", &authors)]),
                )),
        );
    }

    let marker_border = if view.complete {
        theme::success()
    } else {
        theme::marker_border()
    };
    let marker_bg = if view.complete {
        theme::success()
    } else {
        theme::marker_bg()
    };
    let marker_text = if view.complete {
        theme::complete_text()
    } else {
        theme::fg()
    };

    let progress = div()
        .relative()
        .w_full()
        .h(px(4.8))
        .mt(px(8.8))
        .mb(px(2.4))
        .rounded_full()
        .bg(theme::track())
        .child(
            div()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .w(px(view.fraction as f32 * inner_width))
                .rounded_full()
                .bg(fill_color),
        )
        .child(
            div()
                .absolute()
                .top(px(-6.1))
                .left(px(marker_left))
                .flex()
                .items_center()
                .justify_center()
                .w(px(marker_width))
                .h(px(17.0))
                .border_1()
                .border_color(marker_border)
                .rounded_full()
                .bg(marker_bg)
                .text_size(px(10.0))
                .text_color(marker_text)
                .when(view.complete, |marker| {
                    marker.font_weight(theme::weight_semibold())
                })
                .child(SharedString::from(view.marker.clone())),
        );

    // No provenance sentence under the bar (T21): the bar and its percentage badge are the whole
    // progress line, and the card's own bottom padding keeps them clear of its border.
    body = body.child(progress);

    div()
        .id(SharedString::from(format!("{id_prefix}-{}-card", entry.id)))
        .group(group)
        .flex()
        .flex_col()
        .gap(px(7.2))
        .w(px(width))
        .min_w(px(0.0))
        .p(px(7.2))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_lg())
        .hover(|style| {
            style
                .bg(theme::surface_1())
                .border_color(theme::line_strong())
        })
        .child(cover_wrap)
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::rgb;
    use mirk_library_model::library::CoverSource;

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

    #[test]
    fn reads_the_rgb_sentence_the_progress_ramp_writes() {
        assert_eq!(parse_rgb("rgb(255, 90, 82)"), Some(rgb(0xff5a52)));
        assert_eq!(parse_rgb("rgb(0, 0, 0)"), Some(rgb(0x000000)));
    }

    #[test]
    fn refuses_a_colour_that_is_not_rgb() {
        assert_eq!(parse_rgb(""), None);
        assert_eq!(parse_rgb("#ff5a52"), None);
        assert_eq!(parse_rgb("rgb(999, 0, 0)"), None);
    }

    #[test]
    fn keeps_the_marker_inside_the_bar_at_both_ends() {
        // Half of the 3.4em pill at 10 px is 17 px; the complete pill is 4.2em, half 21 px.
        assert_eq!(marker_center(0.0, 180.0, false), 17.0);
        assert_eq!(marker_center(0.5, 180.0, false), 90.0);
        assert_eq!(marker_center(1.0, 180.0, false), 163.0);
        assert_eq!(marker_center(1.0, 180.0, true), 159.0);
        assert_eq!(marker_center(0.0, 180.0, true), 21.0);
    }

    #[test]
    fn centres_a_marker_on_a_bar_too_narrow_for_it() {
        assert_eq!(marker_center(0.0, 20.0, false), 10.0);
        assert_eq!(marker_center(1.0, 20.0, true), 10.0);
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
        assert_eq!(cover_file_name(&page), Some("7-p4.png".to_string()));

        let mut unset = entry();
        unset.cover_source = None;
        assert_eq!(cover_file_name(&unset), Some("7-p0.png".to_string()));
    }

    #[test]
    fn falls_back_to_the_page_when_the_image_choice_has_no_file() {
        let mut blank = entry();
        blank.cover_source = Some(CoverSource::Image);
        blank.cover_image = Some("   ".to_string());
        assert_eq!(cover_file_name(&blank), Some("7-p0.png".to_string()));
    }
}
