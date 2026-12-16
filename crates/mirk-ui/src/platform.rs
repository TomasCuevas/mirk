//! The platform services that outlive one window: the tray icon and the two background loops (T20).
//!
//! Hiding the application is a real hide: the toplevel is removed from the compositor (`remove_window`)
//! and a tray Show opens a fresh window over the same store. That means the tray icon — the only way
//! back when no window exists — and the folder watch and ingestion loops must not be owned by the
//! window's root view, or hiding would drop them and there would be no Show to click and no watcher
//! left counting documents. They live in an GPUI application global instead, created once and stopped
//! only by the quit hook.
//!
//! The tray's clicks arrive on a plain thread; one application-level foreground timer drains them and
//! performs them against whichever window currently exists (or none), which is what lets Show reopen a
//! window after the last one was removed.

use std::time::Duration;

use gpui::{App, AsyncApp, Bounds, Global, Pixels};
use mirk_app::shell::{self, ShellAction};

use crate::services::Services;
use crate::tray::{Tray, TrayEvent};
use crate::Shell;

/// How often the tray's clicks are collected for the application (T12).
///
/// A menu click is rare and the poll costs nothing beside a repaint; it runs at application level so it
/// keeps running while the window is hidden and there is no window entity to own a task.
const TRAY_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The services the application owns for its whole life (T20, S3).
pub struct Platform {
    /// The tray icon, or `None` when this desktop could not show one.
    tray: Option<Tray>,
    /// The folder watch and the external-viewer sweep, stopped only by a real quit.
    services: Services,
    /// A screen a tray entry asked for before the window existed; consumed by the next [`Shell::new`].
    pending_screen: Option<&'static str>,
    /// Where the last window really was on screen, so a tray Show reopens there instead of centred
    /// (T24, S2). `None` until a window has been placed, which is the first run.
    saved_bounds: Option<Bounds<Pixels>>,
}

impl Global for Platform {}

/// Ensures the platform services exist and words the tray for `locale` and `visible`.
///
/// Called every time a window root is built, so reopening after a hide re-words the existing icon
/// instead of creating a second one.
pub fn ensure(cx: &mut App, locale: Option<&str>, visible: bool) {
    if cx.has_global::<Platform>() {
        set_menu(cx, locale, visible);
        return;
    }

    let tray = match Tray::build(&shell::tray_menu_entries(locale, visible)) {
        Ok(tray) => Some(tray),
        Err(error) => {
            eprintln!("the tray could not be created: {error}");
            None
        }
    };
    let services = Services::start();
    cx.set_global(Platform {
        tray,
        services,
        pending_screen: None,
        saved_bounds: None,
    });

    // The application-level quit hook stops both loops even when the window was hidden and no Shell
    // is alive to hold its own quit hook.
    cx.on_app_quit(|cx: &mut App| {
        if cx.has_global::<Platform>() {
            cx.global_mut::<Platform>().services.stop();
        }
        async {}
    })
    .detach();

    cx.spawn(async move |cx: &mut AsyncApp| loop {
        cx.background_executor().timer(TRAY_POLL_INTERVAL).await;
        let events = cx.update(drain_events);
        if events.is_empty() {
            continue;
        }
        cx.update(|cx: &mut App| {
            for event in events {
                handle_event(cx, event);
            }
        });
    })
    .detach();
}

/// Re-words the tray icon, if this build has one, without creating or removing it.
pub fn set_menu(cx: &mut App, locale: Option<&str>, visible: bool) {
    if !cx.has_global::<Platform>() {
        return;
    }
    let items = shell::tray_menu_entries(locale, visible);
    if let Some(tray) = cx.global_mut::<Platform>().tray.as_mut() {
        tray.set_items(&items);
    }
}

/// Records the screen a tray request wants the next window to open on.
pub fn set_pending_screen(cx: &mut App, screen: Option<&'static str>) {
    if cx.has_global::<Platform>() {
        cx.global_mut::<Platform>().pending_screen = screen;
    }
}

/// Takes the screen a tray request left for the next window, if any.
pub fn take_pending_screen(cx: &mut App) -> Option<&'static str> {
    if cx.has_global::<Platform>() {
        cx.global_mut::<Platform>().pending_screen.take()
    } else {
        None
    }
}

/// Records the bounds a Mirk window really has, so the next one a tray Show opens lands there.
///
/// Called while the window is alive (every bounds change) and once more just before it is removed.
pub fn save_bounds(cx: &mut App, bounds: Bounds<Pixels>) {
    if cx.has_global::<Platform>() {
        cx.global_mut::<Platform>().saved_bounds = Some(bounds);
    }
}

/// The bounds the last Mirk window had, or `None` before any window was placed (T24).
pub fn saved_bounds(cx: &mut App) -> Option<Bounds<Pixels>> {
    cx.try_global::<Platform>()
        .and_then(|platform| platform.saved_bounds)
}

/// Drains the tray's clicks, if the tray exists and has any waiting.
fn drain_events(cx: &mut App) -> Vec<TrayEvent> {
    let Some(platform) = cx.try_global::<Platform>() else {
        return Vec::new();
    };
    match platform.tray.as_ref() {
        Some(tray) => tray.drain(),
        None => Vec::new(),
    }
}

/// Performs one tray click against the window that exists now, or opens one.
fn handle_event(cx: &mut App, event: TrayEvent) {
    match event {
        TrayEvent::Action(ShellAction::Show) => crate::show_main_window(cx, None),
        TrayEvent::Action(ShellAction::Hide) => hide_main_window(cx),
        TrayEvent::Action(ShellAction::Minimize) => {
            if let Some(handle) = main_window(cx) {
                let _ = handle.update(cx, |shell, window, cx| {
                    window.minimize_window();
                    shell.refresh_tray(window, cx, Some(true));
                });
            }
        }
        TrayEvent::Action(ShellAction::Close) => cx.quit(),
        TrayEvent::Settings => {
            crate::show_main_window(cx, Some(crate::TRAY_SETTINGS_SCREEN));
        }
    }
}

/// The shell's window handle, when one is open.
fn main_window(cx: &mut App) -> Option<gpui::WindowHandle<Shell>> {
    cx.windows()
        .into_iter()
        .find_map(|handle| handle.downcast::<Shell>())
}

/// Hides the application through the shell's own hide path, which flushes state before removing the
/// window; with no window there is nothing left to hide.
fn hide_main_window(cx: &mut App) {
    let Some(handle) = main_window(cx) else {
        return;
    };
    let _ = handle.update(cx, |shell, window, cx| {
        shell.hide_window(window, cx);
    });
}
