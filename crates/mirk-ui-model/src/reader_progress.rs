//! When the reader's page becomes a stored fact.
//!
//! A continuous reader turns tens of pages a minute, and every page turn is a candidate for
//! `progress.page`. Writing each one would be a database write per scroll tick on a document somebody is
//! reading, and the last write of a burst is the only one anybody can observe. So the page is written
//! after it has been stable for a moment, and never twice for the same page.
//!
//! What this module owns is that decision and nothing else: no store, no IPC, no timer policy of its own.
//! The clock is injected, so the rule is testable without waiting for it.

/// How long a page must stay on screen before it is worth a write.
pub const QUIET_MS: u64 = 1200;

/// The parts of a clock this module needs, injected so a test can drive them.
///
/// `set_timeout` arranges a wake-up `ms` from now and answers the handle `clear_timeout` cancels. The
/// clock carries no handler on purpose: a Rust closure could not borrow the recorder it belongs to, so
/// the host that owns the clock calls [`PageRecorder::timeout_elapsed`] when the wake-up elapses — the
/// explicit method the TypeScript closure's `setTimeout(handler, ms)` became, with no new semantics.
pub trait RecorderClock {
    /// Arranges for the host to report the elapse of `ms`, and answers the handle that cancels it.
    fn set_timeout(&mut self, ms: u64) -> u64;
    /// Cancels a wake-up by the handle `set_timeout` answered.
    fn clear_timeout(&mut self, handle: u64);
}

/// Writes one page as the document's progress.
pub type PageWriter = Box<dyn FnMut(u32) -> Result<(), String>>;

/// The debounced page writer.
///
/// The page is zero-based, exactly as `progress.page` is: the reader's own numbering starts at one, so the
/// conversion happens where the number is read, not here — a recorder that guessed would send page 0 for
/// page 1 and nobody would notice until a resume opened one page early.
pub struct PageRecorder {
    write: PageWriter,
    quiet_ms: u64,
    /// The page waiting to be written, or `None` when nothing is pending.
    pending: Option<u32>,
    /// The last page this recorder committed, so a re-observe of it is not a second write.
    written: Option<u32>,
    timer: Option<u64>,
    stopped: bool,
}

impl PageRecorder {
    /// Builds the recorder over `write`, with the quiet period the reader's page is given (`QUIET_MS`
    /// when `quiet_ms` is `None`).
    pub fn new(write: PageWriter, quiet_ms: Option<u64>) -> Self {
        Self {
            write,
            quiet_ms: quiet_ms.unwrap_or(QUIET_MS),
            pending: None,
            written: None,
            timer: None,
            stopped: false,
        }
    }

    /// Cancels the pending wake-up, if any.
    fn cancel(&mut self, clock: &mut dyn RecorderClock) {
        if let Some(handle) = self.timer.take() {
            clock.clear_timeout(handle);
        }
    }

    /// Writes a page once, swallowing a failed write.
    ///
    /// A failed write is swallowed deliberately: `progress` is a convenience for the next open, and a
    /// reader whose page could not be stored must not be interrupted, told, or retried into a queue that
    /// grows with every page turn. The page stays unrecorded and the next successful write is the
    /// correction; nothing is retried in a loop, because a document the store cannot write is not a reason
    /// to spend the reader's battery on it — but a failure that says nothing cost a whole debugging
    /// session, so it says its reason and stops there.
    fn commit(&mut self, page: u32) {
        if self.written == Some(page) {
            return;
        }
        self.written = Some(page);
        if let Err(error) = (self.write)(page) {
            eprintln!("mirk: the page could not be stored: {error}");
        }
    }

    /// A page is on screen now: it becomes the pending page and the quiet period starts over.
    pub fn observe(&mut self, page: u32, clock: &mut dyn RecorderClock) {
        if self.stopped || self.written == Some(page) {
            return;
        }
        self.pending = Some(page);
        self.cancel(clock);
        self.timer = Some(clock.set_timeout(self.quiet_ms));
    }

    /// The quiet period of the pending page elapsed: write it, once.
    pub fn timeout_elapsed(&mut self) {
        self.timer = None;
        if let Some(target) = self.pending.take() {
            self.commit(target);
        }
    }

    /// Writes whatever is pending right now. Called when the reader closes, so the last page is not lost.
    pub fn flush(&mut self, clock: &mut dyn RecorderClock) {
        self.cancel(clock);
        if let Some(target) = self.pending.take() {
            self.commit(target);
        }
    }

    /// Stops the pending write without writing it.
    pub fn stop(&mut self, clock: &mut dyn RecorderClock) {
        self.stopped = true;
        self.cancel(clock);
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A clock the test moves by hand. `advance` is the host: when the wake-up the recorder scheduled
    /// has elapsed, it tells the recorder its quiet period is over.
    struct FakeClock {
        now: u64,
        next_handle: u64,
        timers: Vec<(u64, u64)>,
    }

    impl FakeClock {
        fn new() -> Self {
            Self {
                now: 0,
                next_handle: 0,
                timers: Vec::new(),
            }
        }
    }

    impl RecorderClock for FakeClock {
        fn set_timeout(&mut self, ms: u64) -> u64 {
            self.next_handle += 1;
            let handle = self.next_handle;
            self.timers.push((handle, self.now + ms));
            handle
        }

        fn clear_timeout(&mut self, handle: u64) {
            self.timers.retain(|(candidate, _)| *candidate != handle);
        }
    }

    struct Fixture {
        record: PageRecorder,
        clock: FakeClock,
        written: Rc<RefCell<Vec<u32>>>,
        fail: Rc<Cell<bool>>,
    }

    impl Fixture {
        fn observe(&mut self, page: u32) {
            self.record.observe(page, &mut self.clock);
        }

        fn advance(&mut self, ms: u64) {
            self.clock.now += ms;
            let due = self
                .clock
                .timers
                .iter()
                .any(|(_, at)| *at <= self.clock.now);
            if due {
                self.clock.timers.clear();
                self.record.timeout_elapsed();
            }
        }

        fn flush(&mut self) {
            self.record.flush(&mut self.clock);
        }

        fn stop(&mut self) {
            self.record.stop(&mut self.clock);
        }

        fn written(&self) -> Vec<u32> {
            self.written.borrow().clone()
        }
    }

    /// A recorder over a fake clock, with every written page recorded in order.
    fn recorder(quiet_ms: u64) -> Fixture {
        let written = Rc::new(RefCell::new(Vec::new()));
        let fail = Rc::new(Cell::new(false));
        let record = PageRecorder::new(
            Box::new({
                let written = Rc::clone(&written);
                let fail = Rc::clone(&fail);
                move |page: u32| {
                    if fail.get() {
                        return Err("the store refused the page".to_string());
                    }
                    written.borrow_mut().push(page);
                    Ok(())
                }
            }),
            Some(quiet_ms),
        );
        Fixture {
            record,
            clock: FakeClock::new(),
            written,
            fail,
        }
    }

    #[test]
    fn writes_a_page_only_after_it_has_been_on_screen_for_the_quiet_period() {
        let mut f = recorder(100);

        f.observe(4);
        f.advance(99);
        assert!(f.written().is_empty());

        f.advance(1);
        assert_eq!(f.written(), vec![4]);
    }

    #[test]
    fn writes_the_page_the_reader_stopped_on_not_every_page_they_turned_through() {
        let mut f = recorder(100);

        f.observe(1);
        f.advance(40);
        f.observe(2);
        f.advance(40);
        f.observe(3);
        f.advance(40);

        assert!(f.written().is_empty());
        f.advance(100);
        assert_eq!(f.written(), vec![3]);
    }

    #[test]
    fn does_not_write_the_same_page_twice() {
        let mut f = recorder(10);

        f.observe(7);
        f.advance(20);
        f.observe(7);
        f.advance(20);

        assert_eq!(f.written(), vec![7]);
    }

    #[test]
    fn writes_the_pending_page_when_the_reader_closes_without_waiting_for_the_quiet_period() {
        // The last page of a reading session is exactly the one a resume needs, and it is the one the quiet
        // period would still be holding when the window goes away.
        let mut f = recorder(60_000);

        f.observe(12);
        f.flush();

        assert_eq!(f.written(), vec![12]);
    }

    #[test]
    fn writes_nothing_on_a_close_when_the_page_was_already_written() {
        let mut f = recorder(10);

        f.observe(5);
        f.advance(20);
        f.flush();

        assert_eq!(f.written(), vec![5]);
    }

    #[test]
    fn keeps_the_reader_unbothered_when_a_write_fails_and_tries_the_next_page() {
        let mut f = recorder(10);

        f.fail.set(true);
        f.observe(2);
        f.advance(20);

        f.fail.set(false);
        f.observe(3);
        f.advance(20);

        // The page that failed stays unrecorded rather than being retried; the next one goes through.
        assert_eq!(f.written(), vec![3]);
    }

    #[test]
    fn writes_nothing_after_it_has_been_stopped() {
        let mut f = recorder(10);

        f.observe(9);
        f.stop();
        f.advance(50);
        f.flush();

        assert!(f.written().is_empty());
    }
}
