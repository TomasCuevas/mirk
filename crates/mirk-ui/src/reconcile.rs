//! The layout reconcile loop: keeping the stored layout and the window's real shape in step (S2, T12).
//!
//! The window manager's own gestures change the window without asking the application — dragging a
//! maximised window by its bar unmaximises it — so once a second the shell compares the window's real
//! shape with what the store says, through [`mirk_app::layout::reconcile`]: the same rule the Tauri
//! shell ran in its own loop, so both shells read the window's shape the same way and neither keeps a
//! second table of what a layout is.
//!
//! Two consecutive disagreeing ticks are needed before anything is done about one. A single
//! disagreement can be a layout being applied or the middle of the gesture itself, and acting there
//! would fight either; a second tick a second later cannot be either. [`ReconcileDebounce`] is that
//! rule, as a value, so a test can step it.

use mirk_app::commands;
use mirk_app::layout::{self, WindowLayout};
use mirk_store::Store;

/// The debounce over one disagreement: the correction fires on the second consecutive tick only.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ReconcileDebounce {
    /// Whether the previous tick disagreed without acting on it.
    disagreed: bool,
}

impl ReconcileDebounce {
    /// Nothing seen yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// One tick's answer: `Some` is the layout to apply now, `None` says do nothing yet.
    ///
    /// `reconciled` is [`mirk_app::layout::reconcile`]'s answer for this tick — `None` when the window
    /// and the store already agree. An agreeing tick clears the count, so two disagreements that are
    /// not consecutive never fire, and the tick that fires starts the count again from nothing.
    pub fn tick(&mut self, reconciled: Option<WindowLayout>) -> Option<WindowLayout> {
        let Some(reconciled) = reconciled else {
            // The window and the store agree on this tick, so any earlier disagreement was not part of
            // a consecutive pair.
            self.disagreed = false;
            return None;
        };
        if !self.disagreed {
            self.disagreed = true;
            return None;
        }
        // The second consecutive disagreement: act, and start counting again, so a correction the
        // window manager takes a moment to apply is not fought.
        self.disagreed = false;
        Some(reconciled)
    }

    /// Drops a pending disagreement without acting on it, for a tick whose reads failed.
    pub fn reset(&mut self) {
        self.disagreed = false;
    }
}

/// What the store says about the layout: the layout in force and the windowed preset to come back to.
///
/// `mirk_app::layout` owns both the setting keys and the fallback ([`layout::preset`]), so the shell
/// reads the two the way the Tauri reconcile loop did and cannot disagree with the desktop process
/// about which rows restore returns to. A store that cannot be read is an error so the caller retries
/// on the next tick rather than correcting the window from a made-up layout.
pub fn stored_facts(store: &Store) -> Result<(WindowLayout, WindowLayout), String> {
    let stored = commands::get_window_layout(store).map_err(|error| error.to_string())?;
    // A stored value this build does not know, and nothing stored, are both the build's own default
    // — the same fallback the launch reads.
    let layout = stored
        .as_deref()
        .and_then(WindowLayout::parse)
        .unwrap_or(layout::DEFAULT_LAYOUT);
    let preset = store
        .get_setting(layout::PRESET_SETTING)
        .map_err(|error| error.to_string())?;
    Ok((layout, layout::preset(preset.as_deref())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_disagreeing_tick_waits_and_the_second_applies_the_correction_once() {
        let mut debounce = ReconcileDebounce::new();
        let corrected = Some(WindowLayout::Columns3);

        assert_eq!(
            debounce.tick(corrected),
            None,
            "a single disagreement can be a layout being applied or a drag in flight"
        );
        assert_eq!(
            debounce.tick(corrected),
            Some(WindowLayout::Columns3),
            "the second consecutive disagreement is acted on"
        );
        assert_eq!(
            debounce.tick(corrected),
            None,
            "the count starts again after acting, so it does not fight the apply"
        );
        assert_eq!(debounce.tick(corrected), Some(WindowLayout::Columns3));
    }

    #[test]
    fn an_agreeing_tick_or_a_failed_read_clears_the_pending_disagreement() {
        let mut debounce = ReconcileDebounce::new();
        let corrected = Some(WindowLayout::Columns2);

        assert_eq!(debounce.tick(corrected), None);
        assert_eq!(
            debounce.tick(None),
            None,
            "the window and the store agree on this tick"
        );
        assert_eq!(
            debounce.tick(corrected),
            None,
            "two disagreements separated by an agreeing tick are not consecutive"
        );

        debounce.reset();
        assert_eq!(debounce.tick(corrected), None);
        assert_eq!(debounce.tick(corrected), Some(WindowLayout::Columns2));
    }

    #[test]
    fn a_fresh_store_reads_full_screen_with_three_per_row_to_restore() {
        let store = Store::open_in_memory().expect("open an in-memory store");
        assert_eq!(
            stored_facts(&store).expect("read the layout facts"),
            (WindowLayout::Auto, WindowLayout::Columns3)
        );
    }

    #[test]
    fn the_stored_layout_and_the_remembered_preset_are_read_as_two_separate_facts() {
        let store = Store::open_in_memory().expect("open an in-memory store");
        commands::set_window_layout(&store, "columns-2").expect("store columns-2");
        store
            .set_setting(layout::PRESET_SETTING, "columns-4")
            .expect("store the preset");

        assert_eq!(
            stored_facts(&store).expect("read the layout facts"),
            (WindowLayout::Columns2, WindowLayout::Columns4)
        );

        // A value this build does not know is no layout and no preset, as `mirk_app::layout` decides.
        commands::set_window_layout(&store, "columns-2").expect("store a known layout");
        store
            .set_setting(layout::LAYOUT_SETTING, "grid")
            .expect("store an unknown layout");
        store
            .set_setting(layout::PRESET_SETTING, "auto")
            .expect("store full screen as a preset");
        assert_eq!(
            stored_facts(&store).expect("read the layout facts"),
            (WindowLayout::Auto, WindowLayout::Columns3)
        );
    }
}
