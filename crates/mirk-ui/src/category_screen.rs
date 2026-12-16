//! One home category's full list (`CategoryScreen.svelte`).
//!
//! The back control sits above the heading, the category states its own definition, and the list is
//! drawn by the same grid and cards Inicio and Biblioteca use.

use std::rc::Rc;

use gpui::{AnyElement, App, SharedString, Window, div, prelude::*, px, svg};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    FailureReason, HomeCategory, LibraryEntry, LibraryView, library_view,
};
use mirk_ui_model::screens::{category_definition, category_title};
use mirk_ui_model::window::WindowLayout;

use crate::book_card::CardAction;
use crate::book_grid;
use crate::covers::CoverCache;
use crate::theme;

const ICON_BACK: &[u8] = include_bytes!("../assets/icons/arrow_left.svg");

/// What the back control does: route to Inicio through the shell's own navigation.
pub type BackAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// Renders one category's screen over its own list.
pub fn render(
    category: HomeCategory,
    items: &[LibraryEntry],
    in_flight: bool,
    error: Option<&FailureReason>,
    layout: WindowLayout,
    window_width: Option<f64>,
    t: Translate,
    covers: &CoverCache,
    on_open_document: &CardAction,
    on_open_folder: &CardAction,
    on_edit_document: &CardAction,
    on_back: &BackAction,
) -> AnyElement {
    let back = on_back.clone();
    let title = category_title(category, &t);
    let definition = category_definition(category, &t);

    let root = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(
            div()
                .id("category-back")
                .group("category-back-icon")
                .flex()
                .flex_none()
                .self_start()
                .items_center()
                .gap(px(4.8))
                .px(px(9.6))
                .py(px(5.6))
                .border_1()
                .border_color(theme::line())
                .rounded(theme::r_sm())
                .bg(theme::surface_1())
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
                .on_click(move |_event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| back(window, cx))
                .child(
                    svg()
                        .data(ICON_BACK)
                        .size(px(13.0))
                        .text_color(theme::fg_muted())
                        .group_hover("category-back-icon", |style| {
                            style.text_color(theme::fg())
                        }),
                )
                .child(SharedString::from(t.get("category.back"))),
        )
        .child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .font_weight(theme::weight_regular())
                .text_size(theme::display())
                .line_height(px(33.0))
                .text_color(theme::fg())
                .child(SharedString::from(title)),
        )
        .child(
            div()
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(definition)),
        );

    let view = library_view(items, in_flight);
    if view == LibraryView::Loading {
        return root
            .child(
                div()
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(t.get("library.loading"))),
            )
            .into_any_element();
    }
    if let Some(failure) = error {
        let message = t.error_sentence(failure.reason_code.as_deref());
        let line = t.with("library.error", &[("message", &message)]);
        return root
            .child(
                div()
                    .text_color(theme::danger())
                    .child(SharedString::from(line)),
            )
            .into_any_element();
    }
    if view == LibraryView::Empty {
        return root
            .child(
                div()
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(t.get("home.categoryEmpty"))),
            )
            .into_any_element();
    }

    let id_prefix = format!("category-{}", category.as_str());
    root.child(book_grid::render_grid(
        &id_prefix,
        items,
        layout,
        window_width,
        t,
        covers,
        on_open_document,
        on_open_folder,
        on_edit_document,
    ))
    .into_any_element()
}
