//! The reusable background folder-scan service (S10, T7).
//!
//! The scanner walks folders and parses PDFs off the UI thread so the window keeps painting while a
//! scan runs. Each run has a generation: cancelling invalidates that generation, so a late answer
//! from a cancelled run is ignored by the flow that asked for it. A folder that holds no PDFs is
//! never recorded, and a cancelled run that already recorded a new folder is rolled back by the
//! shell — never a pre-existing folder.
//!
//! The service stays reusable by later screens (the merged Ajustes scan): [`FolderScan::start`],
//! [`FolderScan::cancel`], [`FolderScan::accept`] and the [`ScanEvent`] / [`ScanCompletion`] types
//! are its documented public surface.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use mirk_app::commands;
use mirk_store::WatchedFolder;

/// The minimum time the onboarding scan screen stays visible after the scan starts (S10).
///
/// A tiny folder finishes in a few milliseconds; holding the scanning step for 2.4 s lets the reader
/// see what is happening before the result replaces it. The scan itself is not delayed — only the
/// UI's transition to Ready / No PDFs.
pub const ONBOARDING_SCAN_MIN_VISIBLE: std::time::Duration =
    std::time::Duration::from_millis(2_400);

/// How much longer the scanning screen must remain after `elapsed` has passed since the scan started.
pub fn onboarding_scan_hold(elapsed: std::time::Duration) -> std::time::Duration {
    ONBOARDING_SCAN_MIN_VISIBLE.saturating_sub(elapsed)
}

/// The generation that tags one background scan.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Generation(pub u64);

/// What a background scan reports when it stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanCompletion {
    /// The scan walked the folder and finished. `discovered` is the number of PDFs found (0 when the
    /// folder has none); `counted` is how many were parsed and persisted. An empty folder was never
    /// recorded as watched.
    Finished {
        path: String,
        root: String,
        discovered: usize,
        counted: usize,
    },
    /// Cancellation arrived before the scan wrote anything.
    Cancelled { path: String },
    /// The folder could not be scanned; `reason_code` names the catalogue sentence.
    Failed {
        path: String,
        reason: String,
        reason_code: String,
    },
}

/// A completion tagged with the run that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanEvent {
    pub generation: Generation,
    pub completion: ScanCompletion,
}

/// Every generation the current owner started, with the one that is still current.
#[derive(Default, Debug)]
pub struct ScanGate {
    next: u64,
    active: Option<Generation>,
}

impl ScanGate {
    /// Starts a generation and makes it the current one.
    pub fn begin(&mut self) -> Generation {
        self.next += 1;
        let generation = Generation(self.next);
        self.active = Some(generation);
        generation
    }

    /// Drops the current generation, making every later answer from it stale.
    pub fn cancel(&mut self) -> Option<Generation> {
        self.active.take()
    }

    /// Accepts an answer only when it comes from the current generation; accepting ends the run.
    pub fn accept(&mut self, generation: Generation) -> bool {
        if self.active == Some(generation) {
            self.active = None;
            true
        } else {
            false
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }
}

/// A running scan the shell polls on its foreground loop.
pub struct PendingScan {
    pub generation: Generation,
    pub receiver: Receiver<ScanCompletion>,
}

/// Picks the watched folder a cancelled scan created, or `None` when only a pre-existing folder
/// matches.
///
/// Rollback is deliberately conservative: a folder whose id was already recorded before the scan
/// started is never a target, so a cancelled onboarding scan cannot remove an existing library.
pub fn newly_recorded_folder(
    folders: &[WatchedFolder],
    preexisting_ids: &[i64],
    root: &str,
) -> Option<i64> {
    let root = Path::new(root);
    folders
        .iter()
        .find(|folder| folder.path == root && !preexisting_ids.contains(&folder.id))
        .map(|folder| folder.id)
}

/// The background scan service the shell keeps.
pub struct FolderScan {
    gate: ScanGate,
    active_cancel: Option<Arc<AtomicBool>>,
    active_path: Option<String>,
}

impl FolderScan {
    pub fn new() -> Self {
        Self {
            gate: ScanGate::default(),
            active_cancel: None,
            active_path: None,
        }
    }

    /// Invalidates the current run and asks its worker to stop before it writes anything.
    pub fn cancel(&mut self) {
        if let Some(flag) = self.active_cancel.take() {
            flag.store(true, Ordering::SeqCst);
        }
        self.active_path = None;
        self.gate.cancel();
    }

    /// Whether an answer from `generation` is the current run, and consumes it when it is.
    pub fn accept(&mut self, generation: Generation) -> bool {
        let accepted = self.gate.accept(generation);
        if accepted {
            self.active_cancel = None;
            self.active_path = None;
        }
        accepted
    }

    pub fn is_running(&self) -> bool {
        self.gate.is_active()
    }

    /// Starts scanning `path` on a worker thread.
    ///
    /// The caller polls the returned receiver on the UI event loop and reports the completion back
    /// through [`FolderScan::accept`]. Cancelling sets the worker's flag; the worker checks it before
    /// discovery and before persisting, so a cancelled run that had not written yet leaves the store
    /// untouched. A run that already committed is rolled back by the shell using
    /// [`newly_recorded_folder`], never by deleting a pre-existing folder.
    pub fn start(&mut self, path: String) -> Result<PendingScan, String> {
        self.cancel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::channel();
        let worker_path = path.clone();
        let worker_cancel = Arc::clone(&cancelled);
        std::thread::Builder::new()
            .name("mirk-folder-scan".to_string())
            .spawn(move || {
                let completion = scan_off_thread(worker_path, worker_cancel);
                let _ = sender.send(completion);
            })
            .map_err(|error| format!("the folder scan worker could not start: {error}"))?;
        let generation = self.gate.begin();
        self.active_cancel = Some(cancelled);
        self.active_path = Some(path);
        Ok(PendingScan {
            generation,
            receiver,
        })
    }
}

impl Default for FolderScan {
    fn default() -> Self {
        Self::new()
    }
}

/// Opens its own store on the worker thread and runs the zero-safe scan command.
fn scan_off_thread(path: String, cancelled: Arc<AtomicBool>) -> ScanCompletion {
    if cancelled.load(Ordering::SeqCst) {
        return ScanCompletion::Cancelled { path };
    }
    let store = match crate::open_store() {
        Ok(store) => store,
        Err(failure) => {
            return ScanCompletion::Failed {
                path,
                reason: failure.reason,
                reason_code: failure.reason_code.unwrap_or_else(|| "unknown".to_string()),
            }
        }
    };
    let identity = mirk_platform::backends().file_identity;
    let is_cancelled = || cancelled.load(Ordering::SeqCst);
    match commands::scan_path_if_any_pdf(&store, identity.as_ref(), Path::new(&path), &is_cancelled)
    {
        Ok(None) => ScanCompletion::Cancelled { path },
        Ok(Some(report)) => ScanCompletion::Finished {
            path,
            root: report.root.clone(),
            discovered: report.discovered.len(),
            counted: report.counted.len(),
        },
        Err(failure) => ScanCompletion::Failed {
            path,
            reason: failure.reason,
            reason_code: failure.reason_code,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn folder(id: i64, path: &str) -> WatchedFolder {
        WatchedFolder {
            id,
            path: PathBuf::from(path),
            recursive: true,
            enabled: true,
        }
    }

    #[test]
    fn a_scan_generation_is_accepted_once_and_a_cancelled_one_is_never_accepted() {
        let mut gate = ScanGate::default();
        let first = gate.begin();
        assert!(gate.is_active());
        assert!(!gate.accept(Generation(first.0 + 1)));
        assert!(gate.accept(first));
        assert!(!gate.accept(first));

        let second = gate.begin();
        assert!(gate.accept(second));
        let third = gate.begin();
        assert_eq!(gate.cancel(), Some(third));
        assert!(!gate.accept(third));
        let fourth = gate.begin();
        assert_ne!(fourth, third);
        assert!(gate.accept(fourth));
    }

    #[test]
    fn cancelling_a_running_scan_drops_its_path_and_invalidates_late_completions() {
        let mut service = FolderScan::new();
        let generation = service.gate.begin();
        service.active_path = Some("/libros".to_string());
        assert!(service.is_running());
        assert_eq!(service.active_path.as_deref(), Some("/libros"));

        service.cancel();
        assert!(!service.is_running());
        assert_eq!(service.active_path, None);
        assert!(!service.accept(generation));
    }

    #[test]
    fn the_onboarding_scan_screen_has_a_minimum_visible_time() {
        use std::time::Duration;
        assert_eq!(
            onboarding_scan_hold(Duration::from_millis(100)),
            Duration::from_millis(2_300)
        );
        assert_eq!(
            onboarding_scan_hold(Duration::from_millis(2_400)),
            Duration::ZERO
        );
        assert_eq!(
            onboarding_scan_hold(Duration::from_millis(4_000)),
            Duration::ZERO
        );
    }

    #[test]
    fn rollback_targets_only_the_folder_the_cancelled_scan_created() {
        let folders = [
            folder(1, "/library/existing"),
            folder(2, "/library/new-scan"),
            folder(3, "/library/other"),
        ];
        assert_eq!(
            newly_recorded_folder(&folders, &[1, 3], "/library/new-scan"),
            Some(2)
        );
        assert_eq!(
            newly_recorded_folder(&folders, &[1, 2], "/library/new-scan"),
            None,
            "a pre-existing folder is never a rollback target"
        );
        assert_eq!(
            newly_recorded_folder(&folders, &[1, 2], "/library/missing"),
            None
        );
    }
}
