//! The modal dialog (`Modal.svelte`).
//!
//! The application draws its own dialog rather than a native message box, because the words stay in the
//! catalogue and a confirmation can state a count. The width is the caller's decision: narrow for a
//! sentence, wide only where there is a form for the room. The backdrop is the canvas pushed back, not a
//! grey veil, and both the backdrop click and Escape dismiss it; focus moves into the dialog when it
//! opens, which is what makes Escape reach it.
//!
//! The first dialog that opens it is the document editor (T7); settings confirmations follow (T9).

use gpui::{div, prelude::*, px, App, FocusHandle, IntoElement, Pixels, SharedString, Window};

use crate::theme;

const NARROW_MAX_WIDTH: f32 = 352.0;
const WIDE_MAX_WIDTH: f32 = 544.0;

/// The width a modal's content justifies (L13).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModalSize {
    /// One sentence or one confirmation.
    Narrow,
    /// A form with content for the room.
    Wide,
}

impl ModalSize {
    /// The cap in logical pixels; the dialog still fits a narrower window because it is `w_full` inside
    /// the padded backdrop.
    pub fn max_width(self) -> f32 {
        match self {
            ModalSize::Narrow => NARROW_MAX_WIDTH,
            ModalSize::Wide => WIDE_MAX_WIDTH,
        }
    }
}

/// A modal dialog waiting to be rendered over the shell.
pub struct Modal {
    /// The dialog's own name, so two dialogs open over each other keep distinct element ids.
    pub id: String,
    /// The heading, already translated by the caller.
    pub title: String,
    /// Which of the two widths the content justifies.
    pub size: ModalSize,
    /// The focus handle moved into the dialog when it opens.
    pub focus_handle: FocusHandle,
}

impl Modal {
    /// Builds a dialog with its own name, its translated title and the focus handle it takes on opening.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        size: ModalSize,
        focus_handle: FocusHandle,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            size,
            focus_handle,
        }
    }

    /// Moves focus into the dialog, so Escape and keyboard navigation stay inside it.
    #[allow(dead_code)]
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus_handle.focus(window, cx);
    }

    /// The centred glass frame over the dimmed backdrop, with the caller's own header, body and footer.
    ///
    /// `on_close` is called by the backdrop click and by Escape; the dialog itself stops a click so
    /// pressing inside the form never dismisses it. `max_height` bounds the dialog so an overflowing
    /// body can scroll inside it instead of pushing the dialog past the window.
    pub fn render_frame(
        &self,
        on_close: impl Fn(&mut Window, &mut App) + Clone + 'static,
        max_height: Option<Pixels>,
        content: impl IntoElement,
    ) -> impl IntoElement {
        let max_width = px(self.size.max_width());
        let close_from_backdrop = on_close.clone();
        let close_from_key = on_close;

        let dialog = div()
            .id(SharedString::from(format!("{}-dialog", self.id)))
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .w_full()
            .max_w(max_width)
            .overflow_hidden()
            .bg(theme::dialog_surface())
            .border_1()
            .border_color(theme::glass_border())
            .rounded(theme::r_xl())
            .shadow(theme::modal_shadow())
            .on_click(|_event, _window, cx| cx.stop_propagation())
            .on_key_down(move |event, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    close_from_key(window, cx);
                }
            })
            .child(content);
        let dialog = match max_height {
            Some(height) => dialog.max_h(height),
            None => dialog,
        };

        div()
            .id(SharedString::from(format!("{}-backdrop", self.id)))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(theme::space_4())
            .bg(theme::modal_backdrop())
            .occlude()
            .on_click(move |_event, window, cx| {
                cx.stop_propagation();
                close_from_backdrop(window, cx);
            })
            .child(dialog)
    }

    /// Renders the backdrop and dialog with `body` inside, using the standard heading chrome.
    ///
    /// `on_close` is called by the backdrop click and by Escape; the dialog itself stops a click so
    /// pressing inside the form never dismisses it.
    pub fn render(
        &self,
        on_close: impl Fn(&mut Window, &mut App) + Clone + 'static,
        body: impl IntoElement,
    ) -> impl IntoElement {
        let title = SharedString::from(self.title.clone());
        self.render_frame(
            on_close,
            None,
            div()
                .id(SharedString::from(format!("{}-body", self.id)))
                .flex()
                .flex_col()
                .gap(px(9.6))
                .p(theme::space_4())
                .overflow_y_scroll()
                .child(
                    div()
                        .text_size(theme::text_base())
                        .font_weight(theme::weight_semibold())
                        .text_color(theme::fg())
                        .child(title),
                )
                .child(body),
        )
    }
}
