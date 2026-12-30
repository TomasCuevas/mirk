//! Headless pixel capture of every screen (T18, S2).
//!
//! Nobody had ever seen this application's pixels: GNOME/Wayland refuses screenshots, so every screen
//! was verified by construction up to T17. GPUI 0.3 carries a headless renderer with real screenshot
//! capture behind its `test-support` feature, and this module is the one test that uses it: it opens the
//! production [`Shell`] in a 634 × 844 headless window, fills an isolated store from the reader's own
//! library, drives the shell's own navigation and writes one PNG per screen.
//!
//! The test is gated on `MIRK_CAPTURE_DIR`: unset, it returns at once and `cargo test --workspace`
//! stays fast and writes nothing. Set, its value is the directory the PNGs land in (an empty value means
//! `/tmp/mirk-shots`). The store is isolated by pointing `MIRK_DATA_DIR` at a fresh directory under the
//! system temp dir, so the real library is never opened; `MIRK_CAPTURE_DATA_DIR` names one to reuse
//! across runs instead.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    px, size, AnyWindowHandle, AppContext, Context, Entity, HeadlessAppContext,
    PlatformHeadlessRenderer, Window,
};
use gpui_renderer_wgpu::{CosmicTextSystem, WgpuHeadlessRenderer};
use mirk_app::commands;
use mirk_library_model::library::{
    category_entries, current_unix_seconds, paginate, sort_entries, HomeCategory, LibraryEntry,
    SortKey, HOME_CATEGORIES,
};
use mirk_store::Store;
use mirk_ui_model::onboarding::OnboardingState;
use mirk_ui_model::screens::{Screen, View};
use mirk_ui_model::update::{UpdateOffer, UpdateState};
use mirk_ui_model::window::{library_page_size, ReaderFit, WindowLayout, DEFAULT_WINDOW_LAYOUT};

use crate::document_editor::Editor;
use crate::library_screen::SelectKind;
use crate::onboarding::Onboarding;
use crate::reader::ReaderKey;
use crate::text_input::{self, FieldKey};
use crate::{editor_links, state, theme, Shell};

/// The environment variable that switches the capture on and names its output directory.
const CAPTURE_DIR_ENV: &str = "MIRK_CAPTURE_DIR";

/// The output directory an empty `MIRK_CAPTURE_DIR` means.
const DEFAULT_CAPTURE_DIR: &str = "/tmp/mirk-shots";

/// The environment variable that names a data directory to reuse instead of a fresh temp one.
const CAPTURE_DATA_DIR_ENV: &str = "MIRK_CAPTURE_DATA_DIR";

/// The repository-local development library, scanned when the isolated store has no watched folder.
///
/// `.dev/` is gitignored and holds copies of the repository's own PDF fixtures, so capture never
/// reads the installed application's library (S4 of `odd/tasks/mirk-v2.md`).
const LIBRARY_FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.dev/library");

/// The window the application opens: 634 × 844 logical pixels (T1).
const WINDOW_WIDTH: f32 = 634.0;
const WINDOW_HEIGHT: f32 = 844.0;

/// How many covers the seed materializes: the Biblioteca page the window shows, and no more.
const COVER_LIMIT: usize = 16;

/// What one capture run needs from its environment: where the PNGs go and which isolated store it uses.
struct Scratch {
    /// The directory the PNGs are written into.
    output: PathBuf,
    /// The isolated data directory the store lives in.
    data: PathBuf,
    /// Whether this run created `data` and therefore removes it when it ends.
    owned: bool,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self.owned {
            let _ = fs::remove_dir_all(&self.data);
        }
    }
}

/// Captures every screen into `MIRK_CAPTURE_DIR`, or returns at once when the variable is unset.
#[test]
fn captures_every_screen_headlessly() {
    let Some(scratch) = scratch() else {
        return;
    };
    // The shell reads its data directory from the environment when it opens the store, which is the
    // same environment variable a developer run points at a directory of its own.
    std::env::set_var(mirk_store::DATA_DIR_ENV, &scratch.data);
    if let Err(error) = run_capture(&scratch) {
        panic!("the headless capture failed: {error}");
    }
}

/// The output directory and the isolated store to capture against, or `None` when capture is off.
fn scratch() -> Option<Scratch> {
    let configured = std::env::var_os(CAPTURE_DIR_ENV)?;
    let configured = PathBuf::from(configured);
    let output = if configured.as_os_str().is_empty() {
        PathBuf::from(DEFAULT_CAPTURE_DIR)
    } else {
        configured
    };

    if let Some(given) = std::env::var_os(CAPTURE_DATA_DIR_ENV)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
    {
        return Some(Scratch {
            output,
            data: given,
            owned: false,
        });
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let data =
        std::env::temp_dir().join(format!("mirk-capture-data-{}-{stamp}", std::process::id()));
    Some(Scratch {
        output,
        data,
        owned: true,
    })
}

/// One capture run: opens the isolated store, seeds it, opens the shell headlessly and shoots every screen.
fn run_capture(scratch: &Scratch) -> Result<(), String> {
    fs::create_dir_all(&scratch.output).map_err(|error| {
        format!(
            "the capture directory {} could not be created: {error}",
            scratch.output.display()
        )
    })?;
    fs::create_dir_all(&scratch.data).map_err(|error| {
        format!(
            "the store directory {} could not be created: {error}",
            scratch.data.display()
        )
    })?;

    let database = mirk_store::database_path()
        .map_err(|error| format!("the isolated store path could not be resolved: {error}"))?;
    println!("capture: store at {}", database.display());
    let store = Store::open_reported(&database).map_err(|failure| {
        format!(
            "the isolated store could not be opened: [{}] {}",
            failure.reason_code, failure.reason
        )
    })?;
    let entries = seed_library(&store, &scratch.data)?;
    materialize_covers(&store, &scratch.data, &entries)?;
    // Captures are seeded existing libraries; record the running version so the first-launch
    // "What's new" modal does not cover every captured screen. Its own behaviour is covered by
    // state and modal tests.
    commands::set_last_seen_version(&store, env!("CARGO_PKG_VERSION"))
        .map_err(|error| format!("the capture seed version could not be stored: {error}"))?;
    drop(store);

    let text_system = Arc::new(CosmicTextSystem::new("Inter"));
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        WgpuHeadlessRenderer::new()
            .map(|renderer| Some(Box::new(renderer) as Box<dyn PlatformHeadlessRenderer>))
    });
    cx.update(|app| theme::load_fonts(app));
    let window = cx
        .open_window(size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), |window, cx| {
            cx.new(|cx| Shell::new(window, cx, false))
        })
        .map_err(|error| format!("the headless window could not be opened: {error}"))?;
    let handle: AnyWindowHandle = window.into();
    let shell = window
        .entity(&cx)
        .map_err(|error| format!("the shell root could not be read: {error}"))?;

    let mut capture = Capture {
        cx,
        handle,
        shell,
        output: scratch.output.clone(),
    };
    capture.shoot_screens()?;
    Ok(())
}

/// Scans the reader's library into the store when it has no watched folder yet, and returns its rows.
fn seed_library(store: &Store, data_dir: &Path) -> Result<Vec<LibraryEntry>, String> {
    let folders = store
        .folders()
        .map_err(|error| format!("the watched folders could not be read: {error}"))?;
    if folders.is_empty() {
        let root = Path::new(LIBRARY_FOLDER);
        if !root.is_dir() {
            return Err(format!(
                "the library folder {} is not a readable directory (a synthetic seed is not implemented, so the capture refused rather than showing invented data)",
                root.display()
            ));
        }
        let identity = mirk_platform::backends().file_identity;
        let started = Instant::now();
        let report = commands::scan_path(store, identity.as_ref(), root).map_err(|view| {
            format!(
                "the library scan of {} failed [{}]: {}",
                root.display(),
                view.reason_code,
                view.reason
            )
        })?;
        println!(
            "capture: scanned {} in {:.2}s: {} discovered, {} counted, {} skipped, {} failed",
            root.display(),
            started.elapsed().as_secs_f64(),
            report.discovered.len(),
            report.counted.len(),
            report.skipped.len(),
            report.failures.len()
        );
    } else {
        println!(
            "capture: the store already watches {} folder(s), scanning nothing",
            folders.len()
        );
    }

    let views = commands::library_entries(store)
        .map_err(|error| format!("the library rows could not be read: {error}"))?;
    let entries: Vec<LibraryEntry> = views.into_iter().map(state::entry_from_view).collect();
    println!(
        "capture: {} documents landed in the store at {}",
        entries.len(),
        data_dir.display()
    );
    Ok(entries)
}

/// Materializes the covers the first Biblioteca page and Inicio's carousels draw, and no others.
fn materialize_covers(
    store: &Store,
    data_dir: &Path,
    entries: &[LibraryEntry],
) -> Result<(), String> {
    let now = current_unix_seconds();
    let page = paginate(
        &sort_entries(entries, SortKey::Title, "en"),
        1,
        library_page_size(DEFAULT_WINDOW_LAYOUT),
    );
    let mut wanted: Vec<i64> = Vec::new();
    let mut consider = |id: i64| {
        if !wanted.contains(&id) && wanted.len() < COVER_LIMIT {
            wanted.push(id);
        }
    };
    for entry in &page.items {
        consider(entry.id);
    }
    for category in HOME_CATEGORIES {
        for entry in category_entries(entries, category, now) {
            consider(entry.id);
        }
    }

    let started = Instant::now();
    let mut written = 0usize;
    for id in &wanted {
        match commands::document_cover(store, *id, data_dir) {
            Ok(Some(_)) => written += 1,
            Ok(None) => println!("capture: document {id} has no cover to show"),
            Err(error) => {
                println!("capture: the cover of document {id} could not be materialized: {error}")
            }
        }
    }
    println!(
        "capture: materialized {written} of {} covers in {:.2}s",
        wanted.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// One headless window under capture: the app, the window handle, the shell root and the output directory.
struct Capture {
    /// The headless application, holding the renderer and the text system.
    cx: HeadlessAppContext,
    /// The window every screen is drawn and shot in.
    handle: AnyWindowHandle,
    /// The production shell view, driven the way the interface's own controls drive it.
    shell: Entity<Shell>,
    /// The directory the PNGs are written into.
    output: PathBuf,
}

impl Capture {
    /// Drives the shell's own state, then lets the test platform draw the frame it dirtied.
    fn drive(&mut self, change: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>)) {
        let handle = self.handle;
        let shell = self.shell.clone();
        self.drive_window(handle, &shell, change);
    }

    /// Drives one window's shell root by its handle.
    fn drive_window(
        &mut self,
        handle: AnyWindowHandle,
        shell: &Entity<Shell>,
        change: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
    ) {
        self.cx
            .update_window(handle, |_, window, app| {
                shell.update(app, |shell, cx| {
                    change(shell, window, cx);
                    cx.notify();
                });
            })
            .expect("the headless window stays open while the capture runs");
    }

    /// Runs every pending background task (image decodes, geometry loads, page renders) and redraws.
    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.drive(|_, _, cx| cx.notify());
    }

    /// Settles one window by its handle and shell root.
    fn settle_window(&mut self, handle: AnyWindowHandle, shell: &Entity<Shell>) {
        self.cx.run_until_parked();
        self.drive_window(handle, shell, |_, _, cx| cx.notify());
    }

    /// Writes the window's current frame to `name` inside the output directory.
    fn shot(&mut self, name: &str) -> Result<(), String> {
        self.shot_window(self.handle, name)
    }

    /// Writes one window's current frame to `name` inside the output directory.
    fn shot_window(&mut self, handle: AnyWindowHandle, name: &str) -> Result<(), String> {
        let image = self
            .cx
            .capture_screenshot(handle)
            .map_err(|error| format!("{name}: the frame could not be captured: {error}"))?;
        let path = self.output.join(name);
        write_png(&path, image.width(), image.height(), image.as_raw())?;
        println!(
            "capture: {} ({}x{})",
            path.display(),
            image.width(),
            image.height()
        );
        Ok(())
    }

    /// Walks every screen in the order the navbar and its own controls reach them, shooting each one.
    fn shoot_screens(&mut self) -> Result<(), String> {
        // The first frame: the update check settles and every cover the frame asked for is decoded.
        self.settle();
        let entries = self
            .shell
            .read_with(&self.cx, |shell, _| shell.state.entries.clone());
        let shown = paginate(
            &sort_entries(&entries, SortKey::Title, "en"),
            1,
            library_page_size(DEFAULT_WINDOW_LAYOUT),
        )
        .items
        .into_iter()
        .next()
        .ok_or_else(|| {
            "the seeded library is empty, so there is no document to open".to_string()
        })?;
        let reader_entry = entries.first().cloned().ok_or_else(|| {
            "the seeded library is empty, so there is no document to read".to_string()
        })?;

        self.drive(|shell, _, _| shell.select_screen(Screen::Home));
        self.settle();
        self.shot("01-inicio.png")?;

        self.drive(|shell, _, _| {
            shell
                .state
                .navigate(View::Category(HomeCategory::InProgress))
        });
        self.settle();
        self.shot("02-categoria-in-progress.png")?;

        self.drive(|shell, _, _| shell.select_screen(Screen::Library));
        self.settle();
        self.shot("03-biblioteca.png")?;

        // The search field's own key path: every character arrives as `FieldKey::Insert`, exactly as
        // the field's key handler feeds it.
        self.drive(|shell, _, _| {
            for character in "cosmos".chars() {
                let key = FieldKey::Insert(character.to_string());
                text_input::apply_field_key(
                    &mut shell.library.controls.query,
                    &mut shell.library.search_edit,
                    &key,
                );
            }
        });
        self.settle();
        self.shot("04-biblioteca-busqueda.png")?;

        // The card's pencil handler, in the same steps: reset Biblioteca as leaving it would, open the
        // editor for the first card the page shows.
        self.drive(|shell, _, _| shell.library.reset());
        let edited = shown.clone();
        self.drive(move |shell, window, cx| {
            let links = editor_links(&cx.entity().downgrade());
            let file_modified = shell
                .store
                .as_ref()
                .map(|store| store.file_original(edited.id).ok().flatten().is_some())
                .unwrap_or(false);
            let editor = Editor::open(&shell.state.entries, &edited, file_modified, cx, links);
            window.focus(&editor.modal_focus, cx);
            shell.library.open_select = None;
            shell.editor = Some(editor);
        });
        self.settle();
        self.shot("05-editor-documento.png")?;
        self.drive(|shell, _, _| shell.editor = None);

        // The one merged Ajustes screen (S9): windowed stack first, then the maximized plate below.
        self.drive(|shell, _, _| shell.select_screen(Screen::Settings));
        self.settle();
        self.shot("07-ajustes.png")?;

        // Historial (T3/T4): the year calendar, week strip and day log at the windowed width.
        self.drive(|shell, _, _| shell.select_screen(Screen::History));
        self.settle();
        self.shot("08-historial.png")?;

        // The top-bar update chip: first naming the offered version, then reporting the install's
        // progress. The startup check has already settled, so these states stay put for the shots.
        let chip_offer = UpdateOffer {
            version: "0.6.1".to_string(),
            notes: None,
        };
        self.drive(|shell, _, _| {
            shell.state.update = UpdateState::Available {
                offer: chip_offer.clone(),
            };
        });
        self.settle();
        self.shot("18-actualizacion-disponible.png")?;
        self.drive(|shell, _, _| {
            shell.state.update = UpdateState::Installing {
                offer: chip_offer.clone(),
                percent: Some(42),
            };
        });
        self.settle();
        self.shot("19-actualizacion-instalando.png")?;
        self.drive(|shell, _, _| shell.state.update = UpdateState::Current);

        // The sort selector's open popover over Biblioteca: what pressing the order control leaves.
        self.drive(|shell, window, cx| {
            shell.select_screen(Screen::Library);
            shell.library.open_select = Some(SelectKind::Sort);
            shell.library.select_highlight = Some(1);
            let handle = shell.library.select_focus.clone();
            window.focus(&handle, cx);
        });
        self.settle();
        self.shot("12-biblioteca-popover.png")?;

        // The reader over Biblioteca, on a real document from the library.
        self.drive(|shell, _, _| {
            shell.library.open_select = None;
            shell.library.select_highlight = None;
        });
        let shown_reader = reader_entry.clone();
        self.drive(move |shell, window, cx| {
            shell.open_reader(shown_reader.clone(), window, cx);
        });
        self.settle();
        self.shot("11-lector.png")?;

        // The reader's zoom menu: what pressing the zoom chip leaves.
        self.drive(|shell, window, cx| {
            shell.reader_interact();
            if let Some(reader) = shell.reader.as_mut() {
                reader.toggle_zoom_menu();
                let handle = reader.zoom_focus.clone();
                window.focus(&handle, cx);
            }
        });
        self.settle();
        self.shot("13-lector-zoom.png")?;

        // The reader under the page fit rule: the whole sheet must sit inside the viewport (T20).
        self.drive(|shell, _, _| {
            shell.reader_interact();
            if let Some(reader) = shell.reader.as_mut() {
                reader.zooming = false;
                reader.choose_fit(ReaderFit::Page);
            }
        });
        self.settle();
        self.shot("14-lector-ajustar-pagina.png")?;

        // A wide window with the maximized layout: the auto-filling grid shows as many columns as
        // fit while the permanent V2 rail stays in place.
        self.shoot_wide(1440.0, 900.0, "15-biblioteca-maximizada.png")?;
        self.shoot_settings_wide(1440.0, 900.0, "10-ajustes-maximizado.png")?;
        self.shoot_history_wide(1440.0, 900.0, "09-historial-maximizado.png")?;
        self.shoot_reader_wide(reader_entry.clone(), "17-lector-pantalla-completa.png")?;

        // V2 onboarding states, captured on the same window with the app's own renderer and the
        // approved repository-local development library path (never a personal folder).
        let dev_library = std::fs::canonicalize(LIBRARY_FOLDER)
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| LIBRARY_FOLDER.to_string());
        let gallery = [
            ("00a-onboarding-welcome.png", OnboardingState::new()),
            ("00b-onboarding-folder.png", {
                let mut step = OnboardingState::new();
                step.choose_folder(&dev_library);
                step
            }),
            ("00c-onboarding-scanning.png", {
                let mut step = OnboardingState::new();
                step.choose_folder(&dev_library);
                step.start_scan();
                step
            }),
            ("00d-onboarding-ready.png", {
                let mut step = OnboardingState::new();
                step.choose_folder(&dev_library);
                step.start_scan();
                step.scan_finished(18);
                step
            }),
            ("00e-onboarding-no-pdf.png", {
                let mut step = OnboardingState::new();
                step.choose_folder(&dev_library);
                step.start_scan();
                step.scan_finished(0);
                step
            }),
        ];
        for (name, state) in gallery {
            self.drive(move |shell, _, _| {
                shell.onboarding = Some(Onboarding { state });
            });
            self.settle();
            self.shot(name)?;
        }
        self.drive(|shell, _, _| shell.onboarding = None);
        self.shoot_onboarding_compact(dev_library.clone())?;

        // The 33-page work scrolled to its end at 85 %, where page 32's last pixels still touch
        // the viewport: the chip, the gutter and the rail must all state page 33 of 33 (T22).
        if let Some(finished) = entries
            .iter()
            .find(|entry| entry.pages == Some(33))
            .cloned()
        {
            self.drive(move |shell, window, cx| {
                shell.open_reader(finished, window, cx);
            });
            self.settle();
            self.drive(|shell, _, _| {
                if let Some(reader) = shell.reader.as_mut() {
                    reader.choose_percent(85.0);
                    reader.key(ReaderKey::End);
                }
            });
            self.settle();
            self.shot("18-lector-final.png")?;
        }
        Ok(())
    }

    /// Opens another headless window at `width` × `height`, shows Biblioteca under the full-screen
    /// layout and shoots it.
    fn shoot_wide(&mut self, width: f32, height: f32, name: &str) -> Result<(), String> {
        let window = self
            .cx
            .open_window(size(px(width), px(height)), |window, cx| {
                cx.new(|cx| Shell::new(window, cx, false))
            })
            .map_err(|error| format!("{name}: the wide window could not be opened: {error}"))?;
        let handle: AnyWindowHandle = window.into();
        let shell = window
            .entity(&self.cx)
            .map_err(|error| format!("{name}: the shell root could not be read: {error}"))?;
        self.drive_window(handle, &shell, |shell, _, _| {
            shell.state.window_layout = WindowLayout::Auto;
            shell.state.window_width = Some(width as f64);
            shell.select_screen(Screen::Library);
        });
        self.settle_window(handle, &shell);
        self.shot_window(handle, name)
    }

    /// Opens a 1440 × 900 window, shows the maximized Ajustes plate and shoots it (board 09).
    fn shoot_settings_wide(&mut self, width: f32, height: f32, name: &str) -> Result<(), String> {
        let window = self
            .cx
            .open_window(size(px(width), px(height)), |window, cx| {
                cx.new(|cx| Shell::new(window, cx, false))
            })
            .map_err(|error| {
                format!("{name}: the wide settings window could not be opened: {error}")
            })?;
        let handle: AnyWindowHandle = window.into();
        let shell = window
            .entity(&self.cx)
            .map_err(|error| format!("{name}: the shell root could not be read: {error}"))?;
        self.drive_window(handle, &shell, |shell, _, _| {
            shell.state.window_layout = WindowLayout::Auto;
            shell.state.window_width = Some(width as f64);
            shell.select_screen(Screen::Settings);
        });
        self.settle_window(handle, &shell);
        self.shot_window(handle, name)
    }

    /// Opens a 1440 × 900 window, shows the maximized Historial screen and shoots it.
    fn shoot_history_wide(&mut self, width: f32, height: f32, name: &str) -> Result<(), String> {
        let window = self
            .cx
            .open_window(size(px(width), px(height)), |window, cx| {
                cx.new(|cx| Shell::new(window, cx, false))
            })
            .map_err(|error| {
                format!("{name}: the wide history window could not be opened: {error}")
            })?;
        let handle: AnyWindowHandle = window.into();
        let shell = window
            .entity(&self.cx)
            .map_err(|error| format!("{name}: the shell root could not be read: {error}"))?;
        self.drive_window(handle, &shell, |shell, _, _| {
            shell.state.window_layout = WindowLayout::Auto;
            shell.state.window_width = Some(width as f64);
            shell.select_screen(Screen::History);
        });
        self.settle_window(handle, &shell);
        self.shot_window(handle, name)
    }

    /// Opens the smallest window (430 × 844) and shoots the compact onboarding welcome/ready states.
    fn shoot_onboarding_compact(&mut self, library: String) -> Result<(), String> {
        let name = "00f-onboarding-compact-welcome.png";
        let window = self
            .cx
            .open_window(size(px(430.0), px(844.0)), |window, cx| {
                cx.new(|cx| Shell::new(window, cx, false))
            })
            .map_err(|error| format!("{name}: the compact window could not be opened: {error}"))?;
        let handle: AnyWindowHandle = window.into();
        let shell = window.entity(&self.cx).map_err(|error| {
            format!("{name}: the compact shell root could not be read: {error}")
        })?;
        self.drive_window(handle, &shell, |shell, _, _| {
            shell.state.window_width = Some(430.0);
            shell.onboarding = Some(Onboarding {
                state: OnboardingState::new(),
            });
        });
        self.settle_window(handle, &shell);
        self.shot_window(handle, name)?;
        let mut ready = OnboardingState::new();
        ready.choose_folder(&library);
        ready.start_scan();
        ready.scan_finished(18);
        let name = "00g-onboarding-compact-ready.png";
        self.drive_window(handle, &shell, move |shell, _, _| {
            shell.onboarding = Some(Onboarding { state: ready });
        });
        self.settle_window(handle, &shell);
        self.shot_window(handle, name)
    }

    /// Opens a full-screen-width window, opens the reader on `entry` and shoots it: the maximized top
    /// bar carries title/byline and the reading controls before the divider, no bottom bar is drawn,
    /// and the gutter sits beside the paper (T20, S2).
    fn shoot_reader_wide(&mut self, entry: LibraryEntry, name: &str) -> Result<(), String> {
        let window = self
            .cx
            .open_window(size(px(1920.0), px(1080.0)), |window, cx| {
                cx.new(|cx| Shell::new(window, cx, false))
            })
            .map_err(|error| {
                format!("{name}: the wide reader window could not be opened: {error}")
            })?;
        let handle: AnyWindowHandle = window.into();
        let shell = window
            .entity(&self.cx)
            .map_err(|error| format!("{name}: the shell root could not be read: {error}"))?;
        self.drive_window(handle, &shell, move |shell, window, cx| {
            shell.state.window_layout = WindowLayout::Auto;
            shell.state.window_width = Some(1920.0);
            shell.open_reader(entry, window, cx);
        });
        self.settle_window(handle, &shell);
        self.shot_window(handle, name)
    }
}

/// Encodes an RGBA buffer as a PNG, using the crate the application already ships.
fn write_png(path: &Path, width: u32, height: u32, pixels: &[u8]) -> Result<(), String> {
    let file = fs::File::create(path)
        .map_err(|error| format!("{} could not be created: {error}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|error| format!("{} could not be written: {error}", path.display()))?;
    writer
        .write_image_data(pixels)
        .map_err(|error| format!("{} could not be written: {error}", path.display()))?;
    Ok(())
}
