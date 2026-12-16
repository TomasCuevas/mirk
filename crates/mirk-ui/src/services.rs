//! The two background services the shell keeps running for its whole life (T16).
//!
//! They are the same two loops the Tauri shell started from its `setup` hook: the ingestion loop
//! (`mirk_app::track`) that records what an external viewer reports as open, and the folder watch
//! (`mirk_app::watch`) that catches documents arriving while the application runs. Every decision
//! they make lives in `mirk-app`, pinned by its own tests; this module owns only the lifetime — the
//! tick, the launch sweep, the thread and the flag that ends it — exactly as the Tauri shell's
//! `main.rs` did.
//!
//! Each loop runs on a plain thread rather than GPUI's background executor: both sleep for seconds
//! between iterations and the watch thread blocks inside `mirk-scan`'s watcher by contract, and a
//! future that never yields would hold a background executor slot for the life of the process.
//! [`Stop`] is what makes quitting prompt: the wait between iterations wakes as soon as the quit
//! hook sets the flag, so [`Services::stop`] joins both threads in milliseconds rather than after a
//! whole five-second rearm interval.
//!
//! A loop that changes library rows does not wake the window from its own thread: the shell's own
//! fifteen-second refresh calls [`state::AppState::refresh_periodic`], which re-reads the library
//! and the suggestion queue, so a document the watch counted appears at the next refresh and a
//! position the sweep recorded shows on its card there too.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use mirk_app::{commands, track, watch};
use mirk_store::{Store, WatchedFolder};

/// The signal that ends a background loop, and the wait that makes quitting prompt.
struct Stop {
    /// Set once, by the quit hook; never cleared.
    flag: AtomicBool,
    /// Guards [`Self::signal`] so setting the flag cannot race a wait that has not started yet.
    ready: Mutex<()>,
    /// Notified when the flag is set, waking [`Stop::wait`] out of its sleep.
    signal: Condvar,
}

impl Stop {
    /// A stop signal nobody has set.
    fn new() -> Self {
        Self {
            flag: AtomicBool::new(false),
            ready: Mutex::new(()),
            signal: Condvar::new(),
        }
    }

    /// Waits up to `duration` for the loop's next tick, returning whether the loop must end.
    ///
    /// The flag is checked under the lock before waiting, so a stop request that arrives just
    /// before the wait begins is never missed; a poisoned lock is taken as it is, because a panic
    /// on another thread must not stop this loop from ending.
    fn wait(&self, duration: Duration) -> bool {
        let guard = self
            .ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.flag.load(Ordering::SeqCst) {
            return true;
        }
        let guard = self
            .signal
            .wait_timeout(guard, duration)
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .0;
        drop(guard);
        self.flag.load(Ordering::SeqCst)
    }

    /// Ends every loop waiting on this signal.
    fn end(&self) {
        self.flag.store(true, Ordering::SeqCst);
        let _guard = self
            .ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.signal.notify_all();
    }
}

/// The two background loops the shell keeps running, with the signal that ends them.
pub struct Services {
    /// Set by [`Services::stop`]; the loops read it on every wait.
    stop: Arc<Stop>,
    /// The ingestion loop's thread, or `None` when it could not be spawned.
    tracking: Option<JoinHandle<()>>,
    /// The watch rearm loop's thread, or `None` when it could not be spawned.
    watching: Option<JoinHandle<()>>,
}

impl Services {
    /// Starts both loops, each on a thread of its own.
    ///
    /// A thread that cannot be spawned is reported and leaves the other running: a machine that
    /// refuses one thread is not a reason to lose the other service as well (S6).
    pub fn start() -> Self {
        let stop = Arc::new(Stop::new());
        Self {
            tracking: spawn("mirk-track", Arc::clone(&stop), run_tracking),
            watching: spawn("mirk-rearm", Arc::clone(&stop), run_watching),
            stop,
        }
    }

    /// Ends both loops and waits for them, so the stores they own are closed before this returns.
    ///
    /// A panicking loop is reported by the join rather than re-raised: the application is quitting,
    /// and a panic in a background service must not take the quit path with it.
    pub fn stop(&mut self) {
        self.stop.end();
        for (name, thread) in [
            ("mirk-track", self.tracking.take()),
            ("mirk-rearm", self.watching.take()),
        ] {
            if let Some(thread) = thread {
                if thread.join().is_err() {
                    eprintln!("the {name} thread ended unexpectedly");
                }
            }
        }
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        // Best effort: a shell dropped without the quit hook still ends both loops.
        self.stop.end();
    }
}

/// Spawns one loop thread named `name`, reporting a spawn that fails instead of panicking.
fn spawn(name: &str, stop: Arc<Stop>, body: fn(Arc<Stop>)) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.to_string())
        .spawn(move || body(stop))
        .map_err(|error| eprintln!("the {name} thread could not start: {error}"))
        .ok()
}

/// Opens the store and reads the folders it holds, naming whichever half failed.
///
/// The store is opened through the shell's own opener, so the services, the window and every
/// background pass resolve the same database the same way. A store that cannot be opened and a
/// folder list that cannot be read are one outcome here: the watch rearm pass either has the
/// folders or has one honest line to print and a tick to wait.
fn open_with_folders() -> Result<(Store, Vec<WatchedFolder>), String> {
    let store = crate::open_store().map_err(|failure| failure.reason)?;
    let folders = store.folders().map_err(|error| error.to_string())?;
    Ok((store, folders))
}

/// Runs the ingestion loop until the stop signal: one catch-up sweep at launch, then a tick every
/// [`track::POLL_INTERVAL`].
///
/// The launch sweep records positions written while the application was closed; the tick records
/// what an external viewer reports as open, re-runs the launch sweep when the library's set of
/// documents changed, and feeds the reviewable suggestion queue from the same open-document
/// detector. Every failure is reported and the loop goes on: a store that is briefly busy must not
/// end tracking.
fn run_tracking(stop: Arc<Stop>) {
    let detector = mirk_platform::backends().open_documents;
    let providers = mirk_platform::progress_providers();

    // The tick loop's memory of the library's document set. Removing a watched folder takes its
    // documents and their positions with it (R27); when a rescan re-adds them, this is what
    // notices the set changed and runs the launch sweep again, so the readings come back from the
    // viewer instead of staying at 0%.
    let mut watch = track::LibraryWatch::default();

    // S5: catch up once, over every known document, so a position written while the application
    // was closed is recorded instead of lost.
    match crate::open_store() {
        Ok(store) => {
            report_tracking(&track::sweep_library(&store, &providers));
            // The sweep just observed this exact set, so seeding the watch keeps the first tick,
            // three seconds later, from re-reading the history for a set that has not changed.
            watch.seed(&store);
        }
        Err(failure) => {
            eprintln!(
                "the launch sweep could not open the store: {}",
                failure.reason
            );
        }
    }

    loop {
        if stop.wait(track::POLL_INTERVAL) {
            break;
        }
        match crate::open_store() {
            Ok(store) => {
                // A re-added document is a new set of documents: sweep it as the launch does.
                // When the set has not changed this is `None`, so the history is read once per
                // sweep and never once per three-second tick.
                if let Some(sweep) = watch.refresh(&store, &providers) {
                    report_tracking(&sweep);
                }
                report_tracking(&track::track_open_documents(
                    &store,
                    detector.as_ref(),
                    &providers,
                ));
                // R4: the same detector feeds the reviewable suggestion queue. This is a second
                // walk of `/proc` on this tick and it is deliberate: the queue is populated only
                // from what the application actually observed open, and the two callers want
                // different things from the same snapshot.
                if let Err(error) = commands::observe_open_documents(&store, detector.as_ref()) {
                    eprintln!("suggestion detection: {error}");
                }
            }
            Err(failure) => {
                eprintln!(
                    "the ingestion tick could not open the store: {}",
                    failure.reason
                );
            }
        }
    }
}

/// Runs the folder watch's rearm loop until the stop signal.
///
/// Every [`watch::REARM_INTERVAL`] the stored folders are compared with the set the armed watch was
/// built for; when they differ the old watch is stopped and a new one armed. Every time the watch
/// is (re)armed, [`watch::catch_up`] counts the documents that arrived while the application was
/// closed — the watch only reports changes from the moment it arms, so without the pass a document
/// added between two launches would stay invisible forever.
///
/// A store that cannot be read is reported and retried: an application that stopped watching
/// because a database was briefly busy would go stale without saying so.
fn run_watching(stop: Arc<Stop>) {
    let mut armed: Option<watch::Armed> = None;

    loop {
        match open_with_folders() {
            Ok((store, folders)) => {
                let current = watch::targets(&folders);
                let stale = armed
                    .as_ref()
                    .map(|previous| watch::is_stale(previous.targets(), &current))
                    .unwrap_or(true);
                if stale {
                    // Stopping joins the old thread, so the store it owned is closed before the
                    // next watch opens its own. No folder means no thread to run.
                    if let Some(previous) = armed.take() {
                        previous.stop();
                    }
                    if current.is_empty() {
                        // A silent "nothing to watch" is indistinguishable from a broken watcher,
                        // and this feature already failed twice by being silent. One line when the
                        // set becomes empty is the trace that says which of the two the reader is
                        // looking at.
                        eprintln!(
                            "watching nothing: the library has no enabled folder to watch, so a \
                             document added while the application runs will not be seen"
                        );
                    } else {
                        for target in &current {
                            eprintln!(
                                "watching: {} ({})",
                                target.path.display(),
                                if target.recursive {
                                    "recursive"
                                } else {
                                    "this folder only"
                                }
                            );
                        }
                        armed = Some(watch::Armed::start(store, current));
                        // S6: the watch only sees changes from the moment it arms, so the documents
                        // that arrived while the application was closed are counted here. After the
                        // watch is armed, never before: a document created while this pass runs is
                        // then reported by the watch instead of falling into the gap between the
                        // two. It runs on its own connection because the armed thread owns the
                        // store it was given.
                        match crate::open_store() {
                            Ok(store) => watch::catch_up(&store, &folders),
                            Err(failure) => eprintln!(
                                "the launch catch-up pass could not open the store: {}",
                                failure.reason
                            ),
                        }
                    }
                }
            }
            Err(error) => eprintln!("the watched folders could not be read: {error}"),
        }

        if stop.wait(watch::REARM_INTERVAL) {
            break;
        }
    }

    // Stopping joins the watch thread, so the store it owns is closed before the application goes
    // away rather than being dropped by the OS when the process ends.
    if let Some(armed) = armed.take() {
        armed.stop();
    }
}

/// Writes one pass's outcome to stderr.
///
/// Missing capabilities and failures are logged apart, because they are different facts: one says
/// this machine cannot answer the question, the other says the answer went wrong. There is no
/// screen for either, so stderr is where they go.
fn report_tracking(report: &track::TrackReport) {
    for missing in &report.missing_capabilities {
        eprintln!(
            "missing capability ({}): {}",
            missing.source, missing.reason
        );
    }
    for failure in &report.failures {
        eprintln!("ingestion: {failure}");
    }
}
