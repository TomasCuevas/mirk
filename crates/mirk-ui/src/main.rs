//! The mirk desktop application: one GPUI window over the same Rust core the Tauri shell used.
//!
//! The composition root owns the window, the stored layout and the shell's own state. Everything a
//! screen decides lives in modules with no window in them, so the decisions can be tested without a
//! display — the rule the Svelte interface already followed, kept.

mod book_card;
mod book_grid;
mod category_screen;
mod document_editor;
mod home_screen;
mod library_screen;
mod modal;
mod navbar;
mod settings_app_screen;
mod settings_library_screen;
mod settings_screen;
mod settings_window_screen;
mod state;
mod suggestion_cover;
mod suggestions_screen;
mod text_input;
mod theme;
mod window_bar;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Context, Div, ScrollHandle, SharedString, Task, TitlebarOptions,
    WeakEntity, Window, WindowBounds, WindowDecorations, WindowOptions, div, point, prelude::*, px,
    size,
};
use gpui_platform::application;
use mirk_app::commands;
use mirk_i18n::Translate;
use mirk_library_model::library::{
    current_unix_seconds, library_authors, FailureReason, LibraryEntry, SortKey,
    LIBRARY_REFRESH_MS,
};
use mirk_library_model::suggestions::SuggestionSort;
use mirk_store::Store;
use mirk_ui_model::screens::{Screen, SettingsSection, View};
use mirk_ui_model::window::{NavMode, WindowLayout};

use crate::book_card::CardAction;
use crate::document_editor::{Editor, EditorActions};
use crate::library_screen::{LibraryActions, LibraryState, SelectKind, WindowAction};
use crate::state::AppState;
use crate::suggestions_screen::{SuggestionsActions, SuggestionsState};
use crate::text_input::{FieldKey, FieldKeyAction};

/// The one window's root view.
pub struct Shell {
    /// The shell's own state, loaded from the store and refreshed on the interval.
    state: AppState,
    /// The opened store, or `None` when opening it failed (the failure lives in the state as a screen).
    store: Option<Store>,
    /// Each Inicio carousel's scroll offset, kept across renders so its arrows and strip agree.
    carousel_scrollers: home_screen::CarouselScrollers,
    /// The data directory beside the database, when it can be resolved; the covers live inside it.
    data_directory: Option<PathBuf>,
    /// The covers directory beside the database, when the data directory can be resolved.
    covers_dir: Option<PathBuf>,
    /// Biblioteca's own controls: the query, the author, the order and the page.
    library: LibraryState,
    /// Sugerencias' own controls, page and per-document previews.
    suggestions: SuggestionsState,
    /// Ajustes → Biblioteca's own controls, the scan's outcome and the confirmations it opens.
    settings_library: settings_library_screen::SettingsLibraryState,
    /// The open document editor, one dialog for the whole window (BookGrid's own editor).
    editor: Option<Editor>,
    /// The shell's one scrolling container, so turning a library page can return to the top (L73).
    screen_scroller: ScrollHandle,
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

        let data_directory = mirk_store::database_path()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        let covers_dir = data_directory.as_deref().map(commands::covers_directory);

        Self {
            state,
            store,
            carousel_scrollers: home_screen::CarouselScrollers::new(),
            data_directory,
            covers_dir,
            library: LibraryState::new(cx),
            suggestions: SuggestionsState::new(cx),
            settings_library: settings_library_screen::SettingsLibraryState::new(cx),
            editor: None,
            screen_scroller: ScrollHandle::new(),
            _refresh_task: refresh,
        }
    }

    fn t(&self) -> Translate {
        self.state.locale.translate()
    }

    /// Routes to one of the navbar's screens.
    ///
    /// Landing on Biblioteca from another view starts its controls afresh, as the Svelte screen did
    /// when its component remounted; choosing the screen it is already on changes nothing, as a hash
    /// that did not change navigated nowhere.
    fn select_screen(&mut self, screen: Screen) {
        let view = View::Screen(screen);
        let changed = self.state.view != view;
        self.state.select_screen(screen);
        if changed && view == View::Screen(Screen::Library) {
            self.library.reset();
        }
    }

    /// The screen area over the current route, wiring its actions to this shell.
    fn screen_area(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t();
        let weak = cx.entity().downgrade();

        let on_open_document: CardAction = Rc::new({
            let weak = weak.clone();
            move |entry: &LibraryEntry, _window: &mut Window, cx: &mut App| {
                let entry = entry.clone();
                weak.update(cx, |shell, cx| {
                    shell.state.open_document(entry);
                    cx.notify();
                })
                .ok();
            }
        });
        let on_open_folder: CardAction =
            Rc::new(move |entry: &LibraryEntry, _window: &mut Window, _cx: &mut App| {
                let launcher = mirk_platform::backends().launcher;
                if let Err(error) =
                    commands::open_containing_folder(launcher.as_ref(), Path::new(&entry.path))
                {
                    eprintln!("the containing folder could not be opened: {error}");
                }
            });
        // The card's pencil opens the one document editor for the whole window (R31/R32).
        let on_edit_document: CardAction = Rc::new({
            let weak = weak.clone();
            move |entry: &LibraryEntry, window: &mut Window, cx: &mut App| {
                let entry = entry.clone();
                weak.update(cx, |shell, cx| {
                    let editor = Editor::open(&shell.state.entries, &entry, cx);
                    window.focus(&editor.modal_focus, cx);
                    shell.library.open_select = None;
                    shell.editor = Some(editor);
                    cx.notify();
                })
                .ok();
            }
        });
        let on_open_category: home_screen::CategoryAction = Rc::new({
            let weak = weak.clone();
            move |category, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.state.navigate(View::Category(category));
                    cx.notify();
                })
                .ok();
            }
        });
        let on_navigate: home_screen::NavigateAction = Rc::new({
            let weak = weak.clone();
            move |screen, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.select_screen(screen);
                    cx.notify();
                })
                .ok();
            }
        });
        let on_back: category_screen::BackAction = Rc::new({
            let weak = weak.clone();
            move |_window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.state.select_screen(Screen::Home);
                    cx.notify();
                })
                .ok();
            }
        });

        let content: AnyElement = if let Some(failure) = self.state.store_error.as_ref() {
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
                .into_any_element()
        } else {
            match self.state.view {
                View::Screen(Screen::Home) => {
                    let now = current_unix_seconds();
                    let sections = self.state.home_sections(now);
                    home_screen::render(
                        &self.state.entries,
                        &sections,
                        self.state.library_loading,
                        self.state.library_error.as_ref(),
                        self.state.window_layout,
                        t,
                        &self.carousel_scrollers,
                        self.covers_dir.as_deref(),
                        &on_open_document,
                        &on_open_folder,
                        &on_edit_document,
                        &on_open_category,
                        &on_navigate,
                    )
                }
                View::Category(category) => {
                    let now = current_unix_seconds();
                    let items = self.state.category_items(category, now);
                    category_screen::render(
                        category,
                        &items,
                        self.state.library_loading,
                        self.state.library_error.as_ref(),
                        self.state.window_layout,
                        self.state.window_width,
                        t,
                        self.covers_dir.as_deref(),
                        &on_open_document,
                        &on_open_folder,
                        &on_edit_document,
                        &on_back,
                    )
                }
                View::Screen(Screen::Library) => {
                    let suggestions_count = self.state.suggestions.as_ref().map(Vec::len);
                    let actions = LibraryActions {
                        open_document: on_open_document.clone(),
                        open_folder: on_open_folder.clone(),
                        edit_document: on_edit_document.clone(),
                        open_suggestions: window_action(&weak, |shell, _window, _cx| {
                            // Leaving the screen remounts it on the web shell, so its controls open
                            // afresh; the previews stay, because they are a fact about the documents.
                            shell.suggestions.reset();
                            shell.state.navigate(View::Suggestions);
                        }),
                        search_focus: window_action(&weak, |shell, window, cx| {
                            let handle = shell.library.search_focus.clone();
                            window.focus(&handle, cx);
                            shell.library.open_select = None;
                        }),
                        search_key: field_key_action(&weak, |shell, key, _window, _cx| {
                            text_input::apply_field_key(&mut shell.library.controls.query, &key);
                        }),
                        toggle_select: {
                            let weak = weak.clone();
                            Rc::new(move |kind: SelectKind, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.library.open_select =
                                        if shell.library.open_select == Some(kind) {
                                            None
                                        } else {
                                            Some(kind)
                                        };
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                        choose_author: {
                            let weak = weak.clone();
                            Rc::new(move |author: &str, _window: &mut Window, cx: &mut App| {
                                let author = author.to_string();
                                weak.update(cx, |shell, cx| {
                                    shell.library.controls.author_choice = author;
                                    shell.library.open_select = None;
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                        choose_sort: {
                            let weak = weak.clone();
                            Rc::new(move |sort: SortKey, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.library.controls.sort = sort;
                                    shell.library.open_select = None;
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                        turn_to: {
                            let weak = weak.clone();
                            Rc::new(move |page: i64, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.library.controls.turn_to(page);
                                    // L73: the shell owns the one scrolling container, so turning a
                                    // page returns to the top.
                                    shell
                                        .screen_scroller
                                        .set_offset(point(px(0.0), px(0.0)));
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                    };
                    library_screen::render(
                        &self.library,
                        &self.state.entries,
                        self.state.library_loading,
                        self.state.library_error.as_ref(),
                        self.state.window_layout,
                        self.state.window_width,
                        self.state.locale.as_str(),
                        t,
                        self.covers_dir.as_deref(),
                        suggestions_count,
                        &actions,
                        window,
                    )
                }
                View::Suggestions => {
                    self.request_suggestion_covers(cx);
                    let actions = SuggestionsActions {
                        back: window_action(&weak, |shell, _window, _cx| {
                            shell.select_screen(Screen::Library);
                        }),
                        decide: {
                            let weak = weak.clone();
                            Rc::new(
                                move |id: i64, accept: bool, _window: &mut Window, cx: &mut App| {
                                    weak.update(cx, |shell, cx| {
                                        let outside = shell.t().get("app.outsideTauri");
                                        shell.state.run_decision(
                                            shell.store.as_ref(),
                                            id,
                                            accept,
                                            outside,
                                        );
                                        cx.notify();
                                    })
                                    .ok();
                                },
                            )
                        },
                        open_folder: Rc::new(
                            move |path: &str, _window: &mut Window, _cx: &mut App| {
                                let launcher = mirk_platform::backends().launcher;
                                if let Err(error) = commands::open_containing_folder(
                                    launcher.as_ref(),
                                    Path::new(path),
                                ) {
                                    eprintln!("the folder could not be opened: {error}");
                                }
                            },
                        ),
                        search_focus: window_action(&weak, |shell, window, cx| {
                            let handle = shell.suggestions.search_focus.clone();
                            window.focus(&handle, cx);
                            shell.suggestions.sort_open = false;
                        }),
                        search_key: field_key_action(&weak, |shell, key, _window, _cx| {
                            text_input::apply_field_key(
                                &mut shell.suggestions.controls.query,
                                &key,
                            );
                        }),
                        toggle_sort: window_action(&weak, |shell, _window, _cx| {
                            shell.suggestions.sort_open = !shell.suggestions.sort_open;
                        }),
                        choose_sort: {
                            let weak = weak.clone();
                            Rc::new(
                                move |sort: SuggestionSort, _window: &mut Window, cx: &mut App| {
                                    weak.update(cx, |shell, cx| {
                                        shell.suggestions.controls.sort = sort;
                                        shell.suggestions.sort_open = false;
                                        cx.notify();
                                    })
                                    .ok();
                                },
                            )
                        },
                        turn_to: {
                            let weak = weak.clone();
                            Rc::new(move |page: i64, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.suggestions.controls.turn_to(page);
                                    // L73: turning a page returns the shell's one scrolling
                                    // container to the top.
                                    shell.screen_scroller.set_offset(point(px(0.0), px(0.0)));
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                    };
                    suggestions_screen::render(
                        &self.suggestions,
                        self.state.suggestions.as_deref(),
                        self.state.suggestion_read_error.as_deref(),
                        self.state.suggestion_decision_error.as_deref(),
                        self.state.history_error.as_deref(),
                        self.state.detector,
                        self.state.deciding,
                        self.state.window_layout,
                        self.state.window_width,
                        self.state.locale.as_str(),
                        t,
                        &actions,
                        window,
                    )
                }
                View::Screen(Screen::Settings) => {
                    let open = {
                        let weak = weak.clone();
                        Rc::new(
                            move |section: SettingsSection, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    if section == SettingsSection::Library {
                                        // The manual route is the one control the sub-screen owns, so
                                        // it opens afresh on every visit as the web component did.
                                        shell.settings_library.folder.clear();
                                        shell.settings_library.manual_open = false;
                                    }
                                    shell.state.navigate(View::Settings(section));
                                    cx.notify();
                                })
                                .ok();
                            },
                        )
                    };
                    settings_screen::render(
                        &self.state.update,
                        self.state.window_layout,
                        self.state.window_width,
                        t,
                        open,
                    )
                }
                View::Settings(SettingsSection::App) => {
                    let actions = settings_app_screen::SettingsAppActions {
                        back: window_action(&weak, |shell, _window, _cx| {
                            shell.state.select_screen(Screen::Settings);
                        }),
                        set_locale: {
                            let weak = weak.clone();
                            Rc::new(
                                move |locale: mirk_i18n::Locale,
                                      _window: &mut Window,
                                      cx: &mut App| {
                                    weak.update(cx, |shell, cx| {
                                        match shell.store.as_ref() {
                                            Some(store) => {
                                                shell.state.choose_locale(store, locale)
                                            }
                                            None => shell.state.locale = locale,
                                        }
                                        cx.notify();
                                    })
                                    .ok();
                                },
                            )
                        },
                    };
                    settings_app_screen::render(
                        self.state.locale,
                        Some(env!("CARGO_PKG_VERSION")),
                        &self.state.update,
                        t,
                        &actions,
                    )
                }
                View::Settings(SettingsSection::Window) => {
                    let actions = settings_window_screen::SettingsWindowActions {
                        back: window_action(&weak, |shell, _window, _cx| {
                            shell.state.select_screen(Screen::Settings);
                        }),
                        choose: {
                            let weak = weak.clone();
                            Rc::new(
                                move |layout: WindowLayout,
                                      window: &mut Window,
                                      cx: &mut App| {
                                    weak.update(cx, |shell, cx| {
                                        match shell.store.as_ref() {
                                            Some(store) => {
                                                shell.state.save_window_layout(store, layout);
                                            }
                                            None => shell.state.window_layout = layout,
                                        }
                                        apply_window_layout(window, layout);
                                        shell.state.window_width =
                                            Some(window.viewport_size().width.to_f64());
                                        shell.state.window_maximized = Some(window.is_maximized());
                                        cx.notify();
                                    })
                                    .ok();
                                },
                            )
                        },
                    };
                    settings_window_screen::render(
                        self.state.window_layout,
                        self.state.window_width,
                        t,
                        &actions,
                    )
                }
                View::Settings(SettingsSection::Library) => {
                    let actions = settings_library_actions(&weak);
                    settings_library_screen::render(
                        &self.settings_library,
                        self.state.folders.as_deref(),
                        self.state.folders_error.as_deref(),
                        self.state.window_layout,
                        self.state.window_width,
                        t,
                        &actions,
                        window,
                    )
                }
            }
        };

        div()
            .id("screen-scroller")
            .flex()
            .flex_1()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.screen_scroller)
            .pt(theme::space_4())
            .pb(theme::space_4())
            .pl(theme::space_4())
            .pr(theme::space_4())
            .child(content)
    }

    /// Asks for the first-page preview of every suggestion on the current page that has not answered.
    ///
    /// The preview belongs to one document and is asked exactly once (L60): the queue is re-read on the
    /// interval, and a card that asked again on every read would render the same first page over and
    /// over for no new information. The render runs on a background thread so a preview never blocks
    /// the window.
    fn request_suggestion_covers(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.state.suggestions.as_deref() else {
            return;
        };
        let page = self.suggestions.controls.paged(
            list,
            self.state.locale.as_str(),
            self.state.window_layout,
        );
        let executor = cx.background_executor().clone();
        for suggestion in page.items {
            if self.suggestions.covers.contains_key(&suggestion.path) {
                continue;
            }
            if !self.suggestions.cover_requests.insert(suggestion.path.clone()) {
                continue;
            }
            let path = suggestion.path.clone();
            let key = suggestion.path;
            let executor = executor.clone();
            cx.spawn(async move |this, cx| {
                let settled = executor
                    .spawn(async move {
                        commands::suggestion_cover(Path::new(&path))
                            .map_err(|error| error.to_string())
                    })
                    .await;
                this.update(cx, move |shell, cx| {
                    shell.suggestions.cover_requests.remove(&key);
                    shell
                        .suggestions
                        .covers
                        .insert(key.clone(), suggestion_cover::cover_preview(settled));
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }
}

/// Wraps a change to the shell's state as a plain control action.
fn window_action(
    weak: &WeakEntity<Shell>,
    change: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> WindowAction {
    let weak = weak.clone();
    Rc::new(move |window: &mut Window, cx: &mut App| {
        weak.update(cx, |shell, cx| {
            change(shell, window, cx);
            cx.notify();
        })
        .ok();
    })
}

/// Wraps a change to the shell's state as a text field's keystroke handler.
fn field_key_action(
    weak: &WeakEntity<Shell>,
    change: impl Fn(&mut Shell, FieldKey, &mut Window, &mut Context<Shell>) + 'static,
) -> FieldKeyAction {
    let weak = weak.clone();
    Rc::new(move |key: FieldKey, window: &mut Window, cx: &mut App| {
        weak.update(cx, |shell, cx| {
            change(shell, key, window, cx);
            cx.notify();
        })
        .ok();
    })
}

/// Wraps a change to the shell's state as a handler that takes one string, such as a chip's name.
fn text_action(
    weak: &WeakEntity<Shell>,
    change: impl Fn(&mut Shell, &str, &mut Window, &mut Context<Shell>) + 'static,
) -> Rc<dyn Fn(&str, &mut Window, &mut App)> {
    let weak = weak.clone();
    Rc::new(move |value: &str, window: &mut Window, cx: &mut App| {
        let value = value.to_string();
        weak.update(cx, |shell, cx| {
            change(shell, &value, window, cx);
            cx.notify();
        })
        .ok();
    })
}

/// What Ajustes → Biblioteca's controls do in the shell.
fn settings_library_actions(
    weak: &WeakEntity<Shell>,
) -> settings_library_screen::SettingsLibraryActions {
    settings_library_screen::SettingsLibraryActions {
        back: window_action(weak, |shell, _window, _cx| {
            shell.state.select_screen(Screen::Settings);
        }),
        open_folder: Rc::new(|path: &str, _window: &mut Window, _cx: &mut App| {
            let launcher = mirk_platform::backends().launcher;
            if let Err(error) = commands::open_folder(launcher.as_ref(), Path::new(path)) {
                eprintln!("the folder could not be opened: {error}");
            }
        }),
        ask_removal: {
            let weak = weak.clone();
            Rc::new(move |id: i64, window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.state.folders_error = None;
                    let plan = match shell.store.as_ref() {
                        Some(store) => commands::folder_removal(store, id)
                            .map(|view| view.map(state::folder_removal_from_view))
                            .map_err(|error| error.to_string()),
                        None => Err(shell.t().get("app.outsideTauri")),
                    };
                    match plan {
                        Ok(Some(removal)) => {
                            shell.settings_library.removal = Some(removal);
                            shell.settings_library.refusal = None;
                            let handle = shell.settings_library.modal_focus.clone();
                            window.focus(&handle, cx);
                        }
                        // The folder is already gone: there is nothing to confirm, so the list is
                        // re-read and the answer corrected rather than announced.
                        Ok(None) => {
                            if let Some(store) = shell.store.as_ref() {
                                shell.state.load_folders(store);
                            }
                        }
                        Err(message) => shell.state.folders_error = Some(message),
                    }
                    cx.notify();
                })
                .ok();
            })
        },
        confirm_removal: window_action(weak, |shell, _window, _cx| {
            // The modal closes before the call, so a failure cannot leave a stale confirmation on
            // screen over a store that has already changed.
            let Some(pending) = shell.settings_library.removal.take() else {
                return;
            };
            let outcome = match shell.store.as_ref() {
                Some(store) => commands::remove_folder(store, pending.folder.id)
                    .map(|_| ())
                    .map_err(|error| error.to_string()),
                None => Err(shell.t().get("app.outsideTauri")),
            };
            match outcome {
                Ok(()) => {
                    if let Some(store) = shell.store.as_ref() {
                        shell.state.load_folders(store);
                        shell.state.load_library(store);
                    }
                }
                Err(message) => shell.state.folders_error = Some(message),
            }
        }),
        cancel_removal: window_action(weak, |shell, _window, _cx| {
            shell.settings_library.removal = None;
        }),
        close_refusal: window_action(weak, |shell, _window, _cx| {
            shell.settings_library.refusal = None;
        }),
        scan: window_action(weak, |shell, window, cx| {
            run_scan(shell, window, cx);
        }),
        toggle_manual: window_action(weak, |shell, _window, _cx| {
            shell.settings_library.manual_open = !shell.settings_library.manual_open;
        }),
        folder_focus: window_action(weak, |shell, window, cx| {
            let handle = shell.settings_library.folder_focus.clone();
            window.focus(&handle, cx);
        }),
        folder_key: field_key_action(weak, |shell, key, window, cx| {
            text_input::apply_field_key(&mut shell.settings_library.folder, &key);
            if key == FieldKey::Enter {
                run_scan(shell, window, cx);
            }
        }),
    }
}

/// Scans the folder the Biblioteca sub-screen holds (R22, R25).
///
/// A folder a watched one already covers is refused before anything is scanned, and the modal names
/// the folder that covers it. A scan that runs refreshes both views it can change: the library it
/// added documents to and the folder list that named it.
fn run_scan(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    if !settings_library_screen::can_scan(
        shell.settings_library.scanning,
        &shell.settings_library.folder,
    ) {
        return;
    }
    let path = shell.settings_library.folder.trim().to_string();
    let folders = shell.state.folders.clone().unwrap_or_default();
    if let Some(refusal) = settings_library_screen::refusal_for(&folders, &path) {
        shell.settings_library.refusal = Some(refusal);
        shell.settings_library.removal = None;
        let handle = shell.settings_library.modal_focus.clone();
        window.focus(&handle, cx);
        cx.notify();
        return;
    }
    shell.settings_library.refusal = None;
    shell.settings_library.scanning = true;
    shell.settings_library.scan_error = None;
    shell.settings_library.scan_report = None;

    let outcome = match shell.store.as_ref() {
        Some(store) => {
            let identity = mirk_platform::backends().file_identity;
            commands::scan_path(store, identity.as_ref(), Path::new(&path))
                .map(state::scan_report_from_view)
                .map_err(state::failure_from_reason)
        }
        None => Err(mirk_library_model::library::failure_reason(
            Some(&shell.t().get("app.outsideTauri")),
            None,
        )),
    };
    match outcome {
        Ok(report) => {
            shell.settings_library.scan_report = Some(report);
            if let Some(store) = shell.store.as_ref() {
                shell.state.load_library(store);
                shell.state.load_folders(store);
            }
        }
        Err(failure) => {
            eprintln!("the folder could not be scanned: {}", failure.reason);
            shell.settings_library.scan_error = Some(failure);
        }
    }
    shell.settings_library.scanning = false;
}

/// Sizes the GPUI window to the layout the reader just chose (S3, S20).
///
/// The store already holds the choice (`commands::set_window_layout`); this is the window taking it
/// now rather than on the next launch, the way the desktop shell applies it. Full screen maximizes
/// the window, which is what the compositor honours; a preset leaves the maximize state first and
/// then asks for the exact size the layout pins.
fn apply_window_layout(window: &mut Window, layout: WindowLayout) {
    match app_layout(layout) {
        mirk_app::layout::WindowLayout::Auto => {
            if !window.is_maximized() {
                window.zoom_window();
            }
        }
        preset => {
            if window.is_maximized() {
                window.zoom_window();
            }
            if let Some((width, height)) = preset.window_size() {
                window.resize(size(px(width as f32), px(height as f32)));
            }
        }
    }
}

/// The interface model's layout as `mirk_app::layout`'s own enum.
fn app_layout(layout: WindowLayout) -> mirk_app::layout::WindowLayout {
    match layout {
        WindowLayout::Columns2 => mirk_app::layout::WindowLayout::Columns2,
        WindowLayout::Columns3 => mirk_app::layout::WindowLayout::Columns3,
        WindowLayout::Columns4 => mirk_app::layout::WindowLayout::Columns4,
        WindowLayout::Auto => mirk_app::layout::WindowLayout::Auto,
    }
}

/// Saves the editor's title and chips through the one command the store offers (R31, R42).
fn save_editor_title(shell: &mut Shell, t: &Translate) {
    let Some((title, chips)) = shell
        .editor
        .as_mut()
        .and_then(|editor| editor.state.title_to_save(t))
    else {
        return;
    };
    let Some(id) = shell.editor.as_ref().map(|editor| editor.state.id()) else {
        return;
    };
    let outcome = match shell.store.as_ref() {
        None => Err(t.get("app.outsideTauri")),
        Some(store) => {
            commands::set_document_naming(store, id, Some(&title), Some(chips))
                .map_err(|error| error.to_string())
        }
    };
    let Some(editor) = shell.editor.as_mut() else {
        return;
    };
    match outcome {
        Ok(()) => {
            editor.state.title_error = None;
            editor.state.accept_title(title);
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => editor.state.title_error = Some(message),
    }
}

/// Runs one cover action and applies what it left behind, or keeps its failure on the editor.
fn run_editor_cover_action(
    shell: &mut Shell,
    t: &Translate,
    operation: impl FnOnce(&Store, &Path, i64) -> Result<(), String>,
    image_state: Option<(bool, bool)>,
) {
    let Some(editor) = shell.editor.as_ref() else {
        return;
    };
    let id = editor.state.id();
    let outcome = match (shell.store.as_ref(), shell.data_directory.as_deref()) {
        (Some(store), Some(directory)) => operation(store, directory, id),
        _ => Err(t.get("app.outsideTauri")),
    };
    let Some(editor) = shell.editor.as_mut() else {
        return;
    };
    match outcome {
        Ok(()) => {
            editor.state.cover_error = None;
            if let Some((has, active)) = image_state {
                editor.state.accept_cover_image(has, active);
            }
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => editor.state.cover_error = Some(message),
    }
}

/// Saves the cover page the editor's field means (R32, R20).
fn save_editor_cover_page(shell: &mut Shell, t: &Translate) {
    let Some(page) = shell
        .editor
        .as_mut()
        .and_then(|editor| editor.state.cover_page_choice(t))
    else {
        return;
    };
    let Some(id) = shell.editor.as_ref().map(|editor| editor.state.id()) else {
        return;
    };
    let outcome = match shell.store.as_ref() {
        None => Err(t.get("app.outsideTauri")),
        Some(store) => commands::set_cover_page(store, id, page).map_err(|error| error.to_string()),
    };
    let Some(editor) = shell.editor.as_mut() else {
        return;
    };
    match outcome {
        Ok(()) => {
            editor.state.cover_error = None;
            editor.state.accept_cover_page(page);
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => editor.state.cover_error = Some(message),
    }
}

/// Restores the document's own title and closes the editor (R31).
fn restore_editor_title(shell: &mut Shell, t: &Translate) {
    let Some(editor) = shell.editor.as_mut() else {
        return;
    };
    editor.state.restore_open = false;
    let id = editor.state.id();
    let outcome = match shell.store.as_ref() {
        None => Err(t.get("app.outsideTauri")),
        Some(store) => commands::set_document_naming(store, id, None, None)
            .map_err(|error| error.to_string()),
    };
    match outcome {
        Ok(()) => {
            shell.editor = None;
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.title_error = Some(message);
            }
        }
    }
}

/// What the document editor's controls do in the shell.
fn editor_actions(weak: &WeakEntity<Shell>, t: Translate) -> EditorActions {
    EditorActions {
        close: window_action(weak, |shell, _window, _cx| {
            shell.editor = None;
        }),
        title_focus: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_ref() {
                let handle = editor.title_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        title_key: field_key_action(weak, move |shell, key, _window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.title_key(&key);
            }
            if key == FieldKey::Enter {
                let t = shell.t();
                save_editor_title(shell, &t);
                cx.notify();
            }
        }),
        save_title: window_action(weak, move |shell, _window, cx| {
            let t = shell.t();
            save_editor_title(shell, &t);
            cx.notify();
        }),
        discard_text: window_action(weak, |shell, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.discard_text();
            }
        }),
        ask_restore: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.restore_open = true;
                let handle = editor.restore_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        cancel_restore: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.restore_open = false;
                let handle = editor.modal_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        confirm_restore: window_action(weak, move |shell, _window, cx| {
            restore_editor_title(shell, &t);
            cx.notify();
        }),
        author_focus: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.suggestions_open = true;
                let handle = editor.author_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        author_key: field_key_action(weak, |shell, key, _window, _cx| {
            let known = library_authors(&shell.state.entries, shell.state.locale.as_str());
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.author_key(&key, &known);
            }
        }),
        pick_author: text_action(weak, |shell, name, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.pick_author(name);
            }
        }),
        remove_author: text_action(weak, |shell, name, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.remove_author(name);
            }
        }),
        page_focus: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_ref() {
                let handle = editor.page_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        page_key: field_key_action(weak, move |shell, key, _window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.page_key(&key);
            }
            if key == FieldKey::Enter {
                let t = shell.t();
                save_editor_cover_page(shell, &t);
                cx.notify();
            }
        }),
        save_page: window_action(weak, move |shell, _window, cx| {
            let t = shell.t();
            save_editor_cover_page(shell, &t);
            cx.notify();
        }),
        use_image: window_action(weak, move |shell, _window, cx| {
            run_editor_cover_action(
                shell,
                &t,
                |store, _directory, id| {
                    commands::use_cover_image(store, id).map_err(|error| error.to_string())
                },
                Some((true, true)),
            );
            cx.notify();
        }),
        remove_image: window_action(weak, move |shell, _window, cx| {
            run_editor_cover_action(
                shell,
                &t,
                |store, directory, id| {
                    commands::set_cover_image(store, id, directory, None)
                        .map_err(|error| error.to_string())
                },
                Some((false, false)),
            );
            cx.notify();
        }),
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t();
        let nav_mode = self.state.nav_mode();
        let view = self.state.view;
        let maximized = self.state.full_screen() == Some(true);

        let screen_area = self.screen_area(window, cx);
        let weak = cx.entity().downgrade();
        let select_weak = weak.clone();
        let on_select = move |screen: Screen, _window: &mut Window, cx: &mut App| {
            let weak = select_weak.clone();
            weak.update(cx, |shell, cx| {
                shell.select_screen(screen);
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

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::canvas())
            .text_color(theme::fg())
            .font_family(theme::FONT_SANS)
            .text_size(theme::text_base())
            .child(window_bar::render(t, maximized))
            .child(body);

        // The document editor sits over everything, and the restore confirmation over it (R18).
        if let Some(editor) = self.editor.as_ref() {
            let known = library_authors(&self.state.entries, self.state.locale.as_str());
            let actions = editor_actions(&weak, t);
            for modal in document_editor::modals(
                editor,
                &self.state.entries,
                &known,
                self.covers_dir.as_deref(),
                self.state.window_width,
                t,
                &actions,
                window,
            ) {
                root = root.child(modal);
            }
        }

        // Ajustes → Biblioteca's confirmation and refusal sit over the whole window (R26, R27).
        if self.state.view == View::Settings(SettingsSection::Library) {
            let actions = settings_library_actions(&weak);
            for modal in settings_library_screen::modals(&self.settings_library, t, &actions) {
                root = root.child(modal);
            }
        }

        root
    }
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
