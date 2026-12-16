//! The tray icon: the localized menu and the actions its entries dispatch (R12–R15, T12).
//!
//! GPUI has no tray API, so the icon is `tray-icon`'s — the crate the Tauri shell used — and the
//! menu is `muda`'s. On Linux that crate's default backend links GTK and libappindicator through
//! pkg-config, and this host has neither the `gtk+-3.0` nor the `ayatana-appindicator3-0.1`
//! development package; the `ksni` feature swaps it for a pure-Rust StatusNotifierItem over the
//! session bus, which builds with no system library at all.
//!
//! The menu is built from [`mirk_app::shell::tray_menu_entries`], so the words, the dividers and which
//! visibility entry is offered cannot drift from what `mirk-app`'s tests pin, and every id is turned
//! into an event through [`mirk_app::shell::action_for_menu_id`] plus the one settings entry that has no
//! window action (R12).
//!
//! Clicks arrive on a plain thread (the menu crate's own channel). [`Tray::drain`] hands them back to
//! the shell on the UI thread, which polls it from a foreground timer task — this workspace has no
//! async runtime to bridge a foreign thread with, and a 100 ms poll costs nothing beside a repaint.

use std::sync::{Arc, Mutex};

use mirk_app::shell::{self, ShellAction};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// The committed application icon the tray shows: the same `32x32.png` the Tauri shell carried.
const ICON_PNG: &[u8] = include_bytes!("../assets/tray.png");

/// The icon's side in pixels; `assets/tray.png` is the application's own 32 px icon.
const ICON_SIZE: u32 = 32;

/// The tooltip is the product name rather than a translated word, so it does not follow the language.
const TOOLTIP: &str = "Mirk";

/// The tray icon's id, so a later rebuild finds the same icon instead of adding a second one.
const TRAY_ID: &str = "mirk-tray";

/// What one tray entry asks the shell to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// One of the window actions [`mirk_app::shell::dispatch`] performs.
    Action(ShellAction),
    /// Bring the window up and route to the settings screen (R12).
    Settings,
}

impl TrayEvent {
    /// The event a menu id names, or `None` for an id this shell does not own.
    ///
    /// Settings is checked first because it is the one tray entry with no [`ShellAction`]: it asks the
    /// interface to navigate rather than acting on the window, exactly as the Tauri handler read it.
    pub fn for_menu_id(id: &str) -> Option<Self> {
        if id == shell::MENU_SETTINGS {
            return Some(Self::Settings);
        }
        match shell::action_for_menu_id(id)? {
            // Minimise is not offered by the tray, so an id naming it is not one this tray owns.
            ShellAction::Minimize => None,
            action => Some(Self::Action(action)),
        }
    }
}

/// The tray icon, kept alive for the life of the window.
pub struct Tray {
    /// The icon itself; dropping it removes the tray, so the shell holds it for the whole run.
    icon: TrayIcon,
    /// The clicks the menu thread recorded, drained on the UI thread.
    events: Arc<Mutex<Vec<TrayEvent>>>,
}

impl Tray {
    /// Builds the icon with `items` as its menu and starts forwarding clicks.
    ///
    /// A failure — a session bus without a StatusNotifierHost, a malformed icon — is returned rather
    /// than panicking: the window must still open, and the shell reports what went wrong on stderr.
    pub fn build(items: &[shell::TrayMenuItem]) -> Result<Self, String> {
        let events: Arc<Mutex<Vec<TrayEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let icon = TrayIconBuilder::new()
            .with_id(TRAY_ID)
            .with_menu(Box::new(menu(items)))
            .with_tooltip(TOOLTIP)
            .with_icon(icon()?)
            // On Linux only the menu is reachable (clicks are not reported), so a left click must open
            // the menu rather than doing nothing.
            .with_menu_on_left_click(true)
            .build()
            .map_err(|error| error.to_string())?;

        let sink = Arc::clone(&events);
        std::thread::Builder::new()
            .name("tray-menu-events".to_string())
            .spawn(move || {
                while let Ok(clicked) = MenuEvent::receiver().recv() {
                    let Some(event) = TrayEvent::for_menu_id(clicked.id().as_ref()) else {
                        continue;
                    };
                    if let Ok(mut queue) = sink.lock() {
                        queue.push(event);
                    }
                }
            })
            .map_err(|error| format!("the tray's menu thread could not start: {error}"))?;

        Ok(Self { icon, events })
    }

    /// Re-words the menu on the same icon: a language change or a visibility change rebuilds the
    /// entries in place, which is what keeps the ids fixed while the words move.
    pub fn set_items(&mut self, items: &[shell::TrayMenuItem]) {
        self.icon.set_menu(Some(Box::new(menu(items))));
    }

    /// The clicks recorded since the last drain, oldest first.
    pub fn drain(&self) -> Vec<TrayEvent> {
        match self.events.lock() {
            Ok(mut queue) => std::mem::take(&mut *queue),
            // A poisoned lock means the menu thread panicked; reporting no clicks is the honest answer
            // and is better than bringing the window down with it.
            Err(_) => Vec::new(),
        }
    }
}

/// The menu `items` describe, with the menu crate's own divider for a line (R15).
fn menu(items: &[shell::TrayMenuItem]) -> Menu {
    let menu = Menu::new();
    for item in items {
        match item {
            shell::TrayMenuItem::Entry(entry) => {
                if let Err(error) =
                    menu.append(&MenuItem::with_id(entry.id, entry.label, true, None))
                {
                    eprintln!("the tray entry `{}` could not be added: {error}", entry.id);
                }
            }
            shell::TrayMenuItem::Divider => {
                if let Err(error) = menu.append(&PredefinedMenuItem::separator()) {
                    eprintln!("the tray divider could not be added: {error}");
                }
            }
        }
    }
    menu
}

/// The committed icon as the RGBA pixels the tray crate asks for.
fn icon() -> Result<Icon, String> {
    let decoder = png::Decoder::new(std::io::Cursor::new(ICON_PNG));
    let mut reader = decoder
        .read_info()
        .map_err(|error| format!("the tray icon could not be read: {error}"))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| "the tray icon has no known size".to_string())?;
    let mut buffer = vec![0; size];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|error| format!("the tray icon could not be decoded: {error}"))?;
    if info.width != ICON_SIZE || info.height != ICON_SIZE {
        return Err(format!(
            "the tray icon is {}x{}, not {ICON_SIZE}x{ICON_SIZE}",
            info.width, info.height
        ));
    }
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "the tray icon is {:?} at {:?}, not 8-bit RGBA",
            info.color_type, info.bit_depth
        ));
    }
    Icon::from_rgba(buffer, info.width, info.height)
        .map_err(|error| format!("the tray icon could not be built: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_app::shell::tray_menu_entries;

    #[test]
    fn every_entry_of_the_tray_menu_maps_to_the_event_it_names() {
        for visible in [true, false] {
            let items = tray_menu_entries(Some("es"), visible);
            let ids: Vec<&str> = items
                .iter()
                .filter_map(|item| match item {
                    shell::TrayMenuItem::Entry(entry) => Some(entry.id),
                    shell::TrayMenuItem::Divider => None,
                })
                .collect();
            assert_eq!(
                ids.len(),
                3,
                "one visibility entry, settings and quit: {ids:?}"
            );

            assert_eq!(
                TrayEvent::for_menu_id(shell::MENU_SETTINGS),
                Some(TrayEvent::Settings)
            );
            assert_eq!(
                TrayEvent::for_menu_id(shell::MENU_QUIT),
                Some(TrayEvent::Action(ShellAction::Close))
            );
            let (visibility_id, visibility_action) = if visible {
                (shell::MENU_HIDE, ShellAction::Hide)
            } else {
                (shell::MENU_SHOW, ShellAction::Show)
            };
            assert_eq!(
                TrayEvent::for_menu_id(visibility_id),
                Some(TrayEvent::Action(visibility_action))
            );

            // Every id the menu offers is owned, and anything else is ignored rather than guessed.
            for id in &ids {
                assert!(TrayEvent::for_menu_id(id).is_some(), "`{id}` has an event");
            }
            assert_eq!(TrayEvent::for_menu_id("nonsense"), None);
            assert_eq!(TrayEvent::for_menu_id(""), None);
        }
    }
}
