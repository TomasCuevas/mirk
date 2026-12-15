//! The mirk desktop application: one GPUI window over the same Rust core the Tauri shell used.
//!
//! The composition root owns the window, the stored layout and the shell's own state. Everything a
//! screen decides lives in modules with no window in them, so the decisions can be tested without a
//! display — the rule the Svelte interface already followed, kept.

mod theme;
mod window_bar;

use gpui::{
    App, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions,
    div, prelude::*, px, size,
};
use gpui_platform::application;
use mirk_i18n::{Locale, Translate};

/// The one window's root view.
pub struct Shell {
    locale: Locale,
}

impl Shell {
    fn new(locale: Locale) -> Self {
        Self { locale }
    }

    fn t(&self) -> Translate {
        self.locale.translate()
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::canvas())
            .text_color(theme::fg())
            .font_family(theme::FONT_SANS)
            .text_size(theme::text_base())
            .child(window_bar::render(self.t(), false))
            // The screen area. Each screen takes the rest of the window; today it holds the canvas the
            // aurora is painted on.
            .child(div().flex_1().w_full())
    }
}

fn main() {
    application().run(|cx: &mut App| {
        theme::load_fonts(cx);

        // The window the boards draw: 634 × 844, undecorated (the bar is drawn by the application), and
        // not resizable until the reader's layout choice says otherwise.
        let bounds = Bounds::centered(None, size(px(634.0), px(844.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_decorations: Some(WindowDecorations::Client),
                titlebar: Some(TitlebarOptions {
                    title: Some("mirk".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(430.0), px(844.0))),
                ..Default::default()
            },
            |_window, cx| cx.new(|_| Shell::new(Locale::En)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
