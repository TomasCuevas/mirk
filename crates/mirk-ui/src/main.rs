//! The mirk desktop application: one GPUI window over the same Rust core the Tauri shell used.
//!
//! The composition root owns the window, the stored layout and the shell's own state. Everything a
//! screen decides lives in modules with no window in them, so the decisions can be tested without a
//! display — the rule the Svelte interface already followed, kept.

mod modal;
mod navbar;
mod state;
mod theme;
mod window_bar;

use std::time::Duration;

use gpui::{
    App, Bounds, Context, Div, SharedString, Task, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, div, prelude::*, px, size,
};
use gpui_platform::application;
use mirk_app::commands;
use mirk_i18n::Translate;
use mirk_library_model::library::{FailureReason, LibraryEntry};
use mirk_library_model::library::LIBRARY_REFRESH_MS;
use mirk_store::Store;
use mirk_ui_model::screens::Screen;
use mirk_ui_model::window::NavMode;

use crate::state::AppState;

/// The one window's root view.
pub struct Shell {
    /// The shell's own state, loaded from the store and refreshed on the interval.
    state: AppState,
    /// The opened store, or `None` when opening it failed (the failure lives in the state as a screen).
    store: Option<Store>,
    /// The fifteen-second refresh loop, kept alive with the window.
    _refresh_task: Task<()>,
}

impl Shell {
    /// Opens the production store, loads the shell's facts and starts the refresh loop.
    ///
    /// A failed open is a screen-level error, never a panic: the reason and its catalogue code land in
    /// the state and the screen draws the sentence.
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut state = AppState::new();
        let store = match open_store() {
            Ok(store) => {
                state.load(&store);
                Some(store)
            }
            Err(failure) => {
                state.set_store_error(failure);
                None
            }
        };

        state.window_width = Some(window.viewport_size().width.to_f64());
        state.window_maximized = Some(window.is_maximized());

        let refresh = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(LIBRARY_REFRESH_MS))
                    .await;
                let alive = this
                    .update(cx, |shell, cx| {
                        if let Some(store) = shell.store.as_ref() {
                            shell.state.refresh_periodic(store);
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });

        cx.observe_window_bounds(window, |this, window, cx| {
            this.state.window_width = Some(window.viewport_size().width.to_f64());
            this.state.window_maximized = Some(window.is_maximized());
            cx.notify();
        })
        .detach();

        Self {
            state,
            store,
            _refresh_task: refresh,
        }
    }

    fn t(&self) -> Translate {
        self.state.locale.translate()
    }
}

/// Opens the production database with the cause named, as the desktop shell's reported opener does.
fn open_store() -> Result<Store, FailureReason> {
    let path = mirk_store::database_path().map_err(|error| {
        let view = commands::ReasonView::from_mirk(error, mirk_store::reason::STORE_CORRUPT);
        FailureReason {
            reason: view.reason,
            reason_code: Some(view.reason_code),
        }
    })?;
    Store::open_reported(path).map_err(|failure| FailureReason {
        reason: failure.reason,
        reason_code: Some(failure.reason_code.to_string()),
    })
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t();
        let nav_mode = self.state.nav_mode();
        let view = self.state.view;
        let maximized = self.state.full_screen() == Some(true);

        let screen_area = render_screen(&self.state, &t);
        let weak = cx.entity().downgrade();
        let on_select = move |screen: Screen, _window: &mut Window, cx: &mut App| {
            weak.update(cx, |shell, cx| {
                shell.state.select_screen(screen);
                cx.notify();
            })
            .ok();
        };

        let body = if self.state.reading.is_some() {
            render_reading(self.state.reading.as_ref(), &t)
        } else if nav_mode == NavMode::Side {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .child(navbar::render(nav_mode, view, t, on_select))
                .child(screen_area)
        } else {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(screen_area)
                .child(navbar::render(nav_mode, view, t, on_select))
        };

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::canvas())
            .text_color(theme::fg())
            .font_family(theme::FONT_SANS)
            .text_size(theme::text_base())
            .child(window_bar::render(t, maximized))
            .child(body)
    }
}

/// The screen area: the store's error when there is one, otherwise the route's bordered placeholder.
fn render_screen(state: &AppState, t: &Translate) -> impl IntoElement {
    let content = if let Some(failure) = state.store_error.as_ref() {
        let message = t.error_sentence(failure.reason_code.as_deref());
        let line = t.with("library.error", &[("message", &message)]);
        placeholder_box()
            .border_color(theme::danger())
            .child(
                div()
                    .text_size(theme::text_sm())
                    .text_color(theme::danger())
                    .child(line),
            )
    } else {
        let title = state::view_title(state.view, t);
        placeholder_box().child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .font_weight(theme::weight_regular())
                .text_size(theme::display())
                .line_height(px(33.0))
                .text_color(theme::fg())
                .child(title),
        )
    };

    div()
        .id("screen-scroller")
        .flex()
        .flex_1()
        .flex_col()
        .min_w_0()
        .min_h_0()
        .overflow_y_scroll()
        .pt(theme::space_4())
        .pb(theme::space_4())
        .pl(theme::space_4())
        .pr(theme::space_4())
        .child(content)
}

/// The reader's pane until T10 fills it: the work's title in the same bordered placeholder.
fn render_reading(reading: Option<&LibraryEntry>, _t: &Translate) -> Div {
    let title = reading
        .map(|entry| entry.title.clone())
        .unwrap_or_default();
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .p(theme::space_4())
        .child(placeholder_box().child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .font_weight(theme::weight_regular())
                .text_size(theme::display())
                .text_color(theme::fg())
                .child(SharedString::from(title)),
        ))
}

/// The bordered placeholder every route renders until T6–T9 fill its screen in.
fn placeholder_box() -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::space_2())
        .p(theme::space_4())
        .bg(theme::surface())
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_lg())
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
            |window, cx| cx.new(|cx| Shell::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
