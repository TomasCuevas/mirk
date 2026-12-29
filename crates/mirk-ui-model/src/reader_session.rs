//! What a reading session is worth recording, and for how long (L4, R3b).
//!
//! The owner's rule: *count time only while the reader is visible and focused, and pause after twenty
//! minutes without interaction.* The two halves are separate on purpose. Visibility is a fact the window
//! reports, so a hidden or unfocused reader stops the clock the moment it happens. Idleness is a fact
//! nobody reports, so it is inferred from the last interaction: a reader who scrolled twice and walked
//! away is not still reading twenty-five minutes later, and the session must not claim they were.
//!
//! The pause begins where the limit passed, not where the reader came back. Somebody who returns after an
//! hour contributes the twenty minutes before the pause and nothing in between; the hour is not credited
//! to whoever happened to be at the keyboard next.
//!
//! What this module owns is the accounting: no store, no IPC and no DOM. The clock is injected, so the
//! twenty minutes are checked in a millisecond instead of waited out.
//!
//! The units are the store's: `started_at`, `ended_at` and every visit's `observed_at` leave as Unix
//! seconds, because that is how `reading_sessions` and `page_visits` record an instant; `active_ms` and
//! every visit's `visible_ms` leave as milliseconds, because that is how the schema records a duration.

/// Twenty minutes without interaction ends the accrual, however visible the window still is.
pub const IDLE_PAUSE_MS: i64 = 20 * 60 * 1000;

/// One page this session showed, with the time it spent on screen while the clock was running.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SessionVisit {
    /// Zero-based, exactly as `progress.page` and `page_visits.page` are.
    pub page: u32,
    /// Unix seconds.
    pub observed_at: i64,
    /// Visible-and-focused milliseconds this page spent on screen.
    pub visible_ms: i64,
    /// Minimum visible milliseconds this page needs before it counts, or `None` when the reader
    /// could not calculate it while the page was current (the history read applies the floor).
    pub required_ms: Option<i64>,
}

/// The facts one session contributes, in the units the store writes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SessionFacts {
    /// Unix seconds.
    pub started_at: i64,
    /// Unix seconds. The clock can be corrected backwards, so this may be earlier than `started_at`.
    pub ended_at: i64,
    /// Visible-and-focused milliseconds actually spent reading; never negative.
    pub active_ms: i64,
    pub visits: Vec<SessionVisit>,
}

/// One reading session's clock and visits.
///
/// It starts inactive: nothing is counted until the reader's own window says it is on screen, so an
/// application that is never shown records no reading it did not do.
pub struct ReadingSession {
    /// The clock to read, in milliseconds. Injected so the twenty minutes can be driven instead of
    /// waited out.
    now: Box<dyn FnMut() -> i64>,
    idle_pause_ms: i64,
    started_at_ms: i64,
    /// The instant accrual has been integrated up to. Everything before it is already counted.
    integrated_to: i64,
    /// The last interaction, before which the idle limit is measured.
    last_interaction: i64,
    active: bool,
    accrued: i64,
    /// The visit the clock is currently attributing time to.
    current: Option<usize>,
    visits: Vec<VisitState>,
    finished: Option<SessionFacts>,
}

/// One visit while the session is still running: its instant in milliseconds, the store's seconds
/// computed at [`ReadingSession::finish`].
struct VisitState {
    page: u32,
    observed_at_ms: i64,
    visible_ms: i64,
    required_ms: Option<i64>,
}

/// An interval as Unix seconds, the unit both tables store an instant in.
fn seconds(ms: i64) -> i64 {
    ms.div_euclid(1000)
}

impl ReadingSession {
    /// Starts a session at the clock's now, pausing after [`IDLE_PAUSE_MS`].
    pub fn new(now: impl FnMut() -> i64 + 'static) -> Self {
        Self::with_idle_pause(now, IDLE_PAUSE_MS)
    }

    /// Starts a session at the clock's now, pausing after `idle_pause_ms` without interaction.
    ///
    /// A visit's `visible_ms` is the time that page spent on screen while the clock was running, so the
    /// sum of a session's visits never exceeds its `active_ms`: time spent between pages, or with no page
    /// at all, belongs to the session and to no page.
    pub fn with_idle_pause(now: impl FnMut() -> i64 + 'static, idle_pause_ms: i64) -> Self {
        let mut now: Box<dyn FnMut() -> i64> = Box::new(now);
        let started_at_ms = now();
        Self {
            now,
            idle_pause_ms,
            started_at_ms,
            integrated_to: started_at_ms,
            last_interaction: started_at_ms,
            active: false,
            accrued: 0,
            current: None,
            visits: Vec::new(),
            finished: None,
        }
    }

    /// Charges the interval between the last integration and `at`, capped at the instant the idle limit
    /// passed. A clock corrected backwards contributes nothing rather than a negative interval.
    fn integrate(&mut self, at: i64) {
        if !self.active {
            self.integrated_to = self.integrated_to.max(at);
            return;
        }
        let idle_boundary = self.last_interaction.saturating_add(self.idle_pause_ms);
        let stop = at.min(idle_boundary);
        if stop > self.integrated_to {
            let delta = stop - self.integrated_to;
            self.accrued += delta;
            if let Some(index) = self.current {
                if let Some(visit) = self.visits.get_mut(index) {
                    visit.visible_ms += delta;
                }
            }
            self.integrated_to = stop;
        }
    }

    /// The reader did something: a scroll, a key, a pointer, a page turn. Only this lifts an idle pause.
    pub fn interact(&mut self) {
        if self.finished.is_some() {
            return;
        }
        let at = (self.now)();
        self.integrate(at);
        self.last_interaction = at;
        // Time between the idle pause and this interaction is not reading: resume at the interaction.
        self.integrated_to = self.integrated_to.max(at);
    }

    /// The window is visible and focused, or it is not.
    pub fn set_active(&mut self, active: bool) {
        if self.finished.is_some() {
            return;
        }
        let at = (self.now)();
        self.integrate(at);
        self.active = active;
        // Coming back is a beginning, not a debt: the hidden interval is not counted towards anything.
        self.integrated_to = self.integrated_to.max(at);
    }

    /// The page on screen now, zero-based. The same page again is not a second visit.
    pub fn page(&mut self, page: u32) {
        if self.finished.is_some() {
            return;
        }
        let at = (self.now)();
        self.integrate(at);
        if let Some(index) = self.current {
            if self.visits.get(index).map(|visit| visit.page) == Some(page) {
                return;
            }
        }
        self.visits.push(VisitState {
            page,
            observed_at_ms: at,
            visible_ms: 0,
            required_ms: None,
        });
        self.current = Some(self.visits.len() - 1);
    }

    /// Attaches the required reading time for `page` to the current visit when that visit is still
    /// showing `page`. A late answer for a page the reader already left is ignored: that visit keeps
    /// `None` and the history read uses the floor for it.
    pub fn set_page_required_ms(&mut self, page: u32, required_ms: i64) {
        if self.finished.is_some() || required_ms < 0 {
            return;
        }
        let Some(index) = self.current else {
            return;
        };
        let Some(visit) = self.visits.get_mut(index) else {
            return;
        };
        if visit.page == page {
            visit.required_ms = Some(required_ms);
        }
    }

    /// Closes the session and answers its facts. Calling it twice answers the same facts.
    pub fn finish(&mut self) -> SessionFacts {
        if let Some(facts) = &self.finished {
            return facts.clone();
        }
        let at = (self.now)();
        self.integrate(at);
        let facts = SessionFacts {
            started_at: seconds(self.started_at_ms),
            ended_at: seconds(at),
            active_ms: self.accrued.max(0),
            visits: self
                .visits
                .iter()
                .map(|visit| SessionVisit {
                    page: visit.page,
                    observed_at: seconds(visit.observed_at_ms),
                    visible_ms: visit.visible_ms.max(0),
                    required_ms: visit.required_ms,
                })
                .collect(),
        };
        self.finished = Some(facts.clone());
        facts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    const SECOND: i64 = 1000;
    const MINUTE: i64 = 60 * SECOND;

    /// A session whose clock the test moves by hand.
    struct Fixture {
        session: ReadingSession,
        now: Rc<Cell<i64>>,
    }

    impl Fixture {
        fn new() -> Self {
            let now = Rc::new(Cell::new(1_700_000_000 * SECOND));
            let session = ReadingSession::new({
                let now = Rc::clone(&now);
                move || now.get()
            });
            Self { session, now }
        }

        /// Lets `ms` pass with the session exactly as it is.
        fn advance(&mut self, ms: i64) {
            self.now.set(self.now.get() + ms);
        }

        /// Lets `ms` pass and reports an interaction at the end of it, as a scroll would.
        fn advance_with_interaction(&mut self, ms: i64) {
            self.advance(ms);
            self.session.interact();
        }
    }

    #[test]
    fn counts_time_only_while_the_reader_is_visible_and_focused() {
        let mut f = Fixture::new();
        f.session.set_active(true);

        f.advance(10 * SECOND);
        f.session.set_active(false);

        assert_eq!(f.session.finish().active_ms, 10 * SECOND);
    }

    #[test]
    fn does_not_count_the_gap_while_the_window_is_hidden_or_unfocused() {
        let mut f = Fixture::new();
        f.session.set_active(true);
        f.advance(5 * SECOND);

        f.session.set_active(false);
        f.advance(10 * MINUTE);
        f.session.set_active(true);

        f.advance(5 * SECOND);

        assert_eq!(f.session.finish().active_ms, 10 * SECOND);
    }

    #[test]
    fn stops_counting_after_twenty_minutes_without_interaction() {
        let mut f = Fixture::new();
        f.session.set_active(true);

        f.advance(30 * MINUTE);

        assert_eq!(f.session.finish().active_ms, IDLE_PAUSE_MS);
    }

    #[test]
    fn pauses_from_the_moment_the_idle_limit_passed_not_from_the_next_interaction() {
        let mut f = Fixture::new();
        f.session.set_active(true);

        f.advance(IDLE_PAUSE_MS + 5 * MINUTE);
        f.session.interact();
        f.advance(MINUTE);

        // The five minutes between the pause and the interaction are not reading; the minute after it is.
        assert_eq!(f.session.finish().active_ms, IDLE_PAUSE_MS + MINUTE);
    }

    #[test]
    fn accumulates_across_several_pauses_without_losing_or_double_counting_an_interval() {
        let mut f = Fixture::new();
        f.session.set_active(true);

        f.advance(3 * MINUTE);
        f.session.set_active(false);
        f.advance(2 * MINUTE);
        f.session.set_active(true);
        f.advance(4 * MINUTE);
        f.advance_with_interaction(MINUTE);
        f.advance(2 * MINUTE);

        assert_eq!(f.session.finish().active_ms, 10 * MINUTE);
    }

    #[test]
    fn records_one_visit_per_page_and_collapses_the_page_already_on_screen() {
        let mut f = Fixture::new();
        f.session.set_active(true);

        f.session.page(0);
        f.advance(SECOND);
        f.session.page(0);
        f.advance(SECOND);
        f.session.page(1);
        f.advance(SECOND);
        f.session.page(2);

        let visits: Vec<u32> = f
            .session
            .finish()
            .visits
            .iter()
            .map(|visit| visit.page)
            .collect();
        assert_eq!(visits, vec![0, 1, 2]);
    }

    #[test]
    fn records_a_new_visit_when_the_reader_comes_back_to_a_page() {
        let mut f = Fixture::new();
        f.session.set_active(true);

        f.session.page(0);
        f.advance(SECOND);
        f.session.page(1);
        f.advance(SECOND);
        f.session.page(0);

        let visits: Vec<u32> = f
            .session
            .finish()
            .visits
            .iter()
            .map(|visit| visit.page)
            .collect();
        assert_eq!(visits, vec![0, 1, 0]);
    }

    #[test]
    fn attributes_visible_time_to_the_page_that_was_on_screen_during_it() {
        let mut f = Fixture::new();
        f.session.set_active(true);

        f.session.page(0);
        f.advance(4 * SECOND);
        f.session.page(1);
        f.advance(6 * SECOND);

        let facts = f.session.finish();
        let visible: Vec<i64> = facts.visits.iter().map(|visit| visit.visible_ms).collect();
        assert_eq!(visible, vec![4 * SECOND, 6 * SECOND]);
        assert_eq!(visible.iter().sum::<i64>(), 10 * SECOND);
    }

    #[test]
    fn counts_nothing_for_a_page_on_screen_while_the_window_is_hidden() {
        let mut f = Fixture::new();
        f.session.set_active(true);
        f.session.page(0);
        f.advance(SECOND);

        f.session.set_active(false);
        f.advance(MINUTE);
        f.session.set_active(true);
        f.advance(SECOND);

        assert_eq!(f.session.finish().visits[0].visible_ms, 2 * SECOND);
    }

    #[test]
    fn reports_seconds_for_instants_and_milliseconds_for_durations() {
        let mut f = Fixture::new();
        f.session.set_active(true);
        f.session.page(3);
        f.advance(4 * SECOND);

        let facts = f.session.finish();
        assert_eq!(facts.started_at, 1_700_000_000);
        assert_eq!(facts.ended_at - facts.started_at, 4);
        assert_eq!(facts.active_ms, 4 * SECOND);
        assert_eq!(facts.visits[0].observed_at, facts.started_at);
        assert_eq!(facts.visits[0].visible_ms, 4 * SECOND);
    }

    #[test]
    fn never_reports_negative_time_when_the_clock_is_corrected_backwards() {
        let mut f = Fixture::new();
        f.session.set_active(true);
        f.session.page(0);
        f.advance_with_interaction(10 * SECOND);

        f.advance(-30 * SECOND);

        let facts = f.session.finish();
        assert!(facts.active_ms >= 0);
        assert_eq!(facts.active_ms, 10 * SECOND);
        assert!(facts.ended_at < facts.started_at);
        for visit in &facts.visits {
            assert!(visit.visible_ms >= 0);
        }
    }

    #[test]
    fn records_nothing_for_a_page_the_reader_never_showed() {
        let mut f = Fixture::new();
        f.session.set_active(true);
        f.advance(5 * SECOND);

        let facts = f.session.finish();
        assert!(facts.visits.is_empty());
        assert_eq!(facts.active_ms, 5 * SECOND);
    }

    #[test]
    fn a_visit_carries_the_required_time_attached_while_it_was_current() {
        let mut f = Fixture::new();
        f.session.set_active(true);
        f.session.page(0);
        f.advance(SECOND);
        f.session.set_page_required_ms(0, 4_200);
        f.advance(SECOND);
        f.session.page(1);
        f.advance(SECOND);
        // The answer for page 0 arrives after the reader left it: that visit keeps `None`.
        f.session.set_page_required_ms(0, 9_000);

        let facts = f.session.finish();
        assert_eq!(facts.visits[0].required_ms, Some(4_200));
        assert_eq!(facts.visits[1].required_ms, None);
    }

    #[test]
    fn an_unanswered_visit_keeps_no_required_time() {
        let mut f = Fixture::new();
        f.session.set_active(true);
        f.session.page(0);
        f.advance(2 * SECOND);

        assert_eq!(f.session.finish().visits[0].required_ms, None);
    }
}
