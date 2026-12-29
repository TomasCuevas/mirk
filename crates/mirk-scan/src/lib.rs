//! Watched-folder scanning for `mirk` (T6).
//!
//! A scan turns a folder the user nominated into rows in [`mirk_store::Store`]: it walks the folder
//! recursively, finds PDFs, counts their pages with a real parser, reads their metadata, and
//! persists each one. It is **read-only over the PDFs** — nothing here modifies a document.
//!
//! # Real page counting, not a byte scan
//!
//! Page counts come from [`pdfium`], never from counting `/Type /Page` in the file's bytes. That
//! naive method returns `0` for a document whose page objects live in a FlateDecode-compressed
//! object stream — a normal, increasingly common shape — which is risk **R2**. The acceptance test
//! asserts the real count *and* that the naive method is wrong on the same fixture, so the fixture
//! cannot quietly stop proving anything.
//!
//! `pdfium` is a native library loaded at runtime, not linked at build time, so it is fetched rather
//! than committed: `scripts/fetch-pdfium.sh` populates `vendor/pdfium/lib` (gitignored, ~8 MB per
//! platform). **The test suite requires it**, because proving real page counting means parsing real
//! PDFs; a missing library fails the tests with an actionable message instead of passing without
//! checking anything.
//!
//! # An installed application carries the library inside its own package
//!
//! `vendor/pdfium` and `$MIRK_PDFIUM_LIB` are development facts: an installed application has
//! neither, so resolving a page count from those alone would leave a released build unable to count
//! a single page. The desktop crate therefore declares the library as a bundle resource and hands
//! this crate the resource directory it landed in ([`set_packaged_pdfium_directory`]); the packaged
//! location is one more candidate in [`resolve_pdfium_library_with_packaged`], ranked between the
//! explicit override and the development checkout. Development is unchanged: when no packaged copy
//! exists, resolution falls through to `vendor/pdfium/lib` exactly as before, so a developer sets
//! nothing.
//!
//! Every entry point that parses loads it first, so a library that cannot be found or loaded fails
//! the whole call with one actionable [`MirkError::ComponentUnavailable`] (see
//! [`resolve_pdfium_library`]) rather than producing one identical failure per document or, worse, a
//! page count of `0`. Discovery is the exception on purpose: walking a folder is filesystem work and
//! must not need a native parser.
//!
//! # Unknown is `None`, never `0`
//!
//! A PDF that cannot be parsed (corrupt, encrypted, unreadable, vanished mid-scan) appears in the
//! report as a [`ScanFailure`] with its path and reason, and its stored `pages` stays `None`. `0`
//! would be indistinguishable from a real page count and would render as "0 % read" — a wrong
//! fact rather than an absent one. A discovered PDF is still stored so the library knows it exists.
//!
//! # Filesystem robustness
//!
//! The watched root is canonicalised; symlinks found *inside* it are **not** followed, so a symlink
//! loop cannot hang the scan. They are listed as skipped rather than dropped silently, because a
//! folder that contributes nothing has to be explainable. A permission-denied directory, an entry
//! that cannot be read, and a file that disappears between discovery and parsing are all reported
//! rather than fatal. The walk is iterative, so a deep tree cannot exhaust the stack.
//!
//! # Identity is the provider's business
//!
//! A failure to determine a document's identity does not fail the document: it is counted and stored
//! without one, and the store resolves it by path. The limitation that follows is worth stating — a
//! document that *moves* while its identity cannot be determined is stored as a new row, because
//! identity is the only thing that lets the library follow a move.
//!
//! # Paths are opaque
//!
//! Paths are never split, trimmed, shell-quoted or Unicode-normalised (risk **R7**). Spaces,
//! accents and multi-byte UTF-8 survive byte-for-byte into the store.
//!
//! # Layering (S7)
//!
//! `mirk-scan` depends only on [`mirk_core`], [`mirk_store`] and the PDF parser — **not** on
//! `mirk-platform`. The [`mirk_core::FileIdentity`] provider is injected, so a scan can run with a
//! deterministic fake and the crate stays testable without a filesystem backend.
//!
//! # What is deliberately deferred
//!
//! Size/mtime-based incremental rescan and the metadata columns it needs (`size`, `mtime`,
//! `discovered_via`, `platform`, `status`); the application that consumes [`WatchOutcome`]s and
//! decides what to show the user; and scanning a folder the user has not nominated. Each is a
//! separate work unit, not an omission here.
//!
//! # Reader pages (T10A)
//!
//! This crate is also the one place that touches pdfium on the reader's behalf: [`document_geometry`]
//! reads a document's page count and each page's size in points in one load, and [`render_page`]
//! renders one page at a requested device-pixel size as an RGBA buffer for a texture. The cover path
//! ([`cover_for`]) is unchanged and shares pdfium, the page lookup and the render lock with them.

use std::path::{Path, PathBuf};

use mirk_core::{CoverSource, Document, FileIdentity, MirkError};
use mirk_store::Store;
use pdfium_render::prelude::{
    PdfDocument, PdfDocumentMetadataTagType, PdfPage, Pdfium, PdfiumError, PdfiumInternalError,
};

mod cover;
mod page;
pub mod pdf_write;
mod watch;

use crate::pdf_write::{decode_data_url, read_file_metadata, MirkCover};

pub use cover::{cover_for, CoverOutcome, COVER_WIDTH};
pub use page::{
    count_words, document_geometry, page_reading_time_ms, render_page, required_reading_ms,
    DocumentGeometry, GeometryOutcome, PageBitmap, PageSize, PageTarget, RenderOutcome,
    MIN_PAGE_READING_MS, READING_WORDS_PER_MINUTE,
};
pub use watch::{WatchBridge, WatchOutcome};

/// The closed catalogue of causes the interface translates (`odd/tasks/error-phrases.md`).
///
/// **S2: a failure is labelled by its cause, never by parsing text.** Rust writes the code beside the
/// human reason, and the interface looks the sentence up; the day a dependency rewords its message,
/// the code is what keeps the sentence right. **S1:** the human reason is for the log and is never
/// rendered. **S3:** a cause none of these names is [`UNKNOWN`] — never silent.
///
/// The names are the spec's, verbatim, and the list is closed. Two of its rows have no producer here
/// and are deliberately absent: `folder-covered` and `folder-contains-covered` are decisions about
/// *watching* a folder, made in the desktop layer before a scan starts.
pub mod reason {
    /// `io::ErrorKind::PermissionDenied` while walking a folder.
    pub const FOLDER_PERMISSION: &str = "folder-permission";
    /// `io::ErrorKind::NotFound` on a folder the walk reached.
    pub const FOLDER_MISSING: &str = "folder-missing";
    /// The path the scan was asked for is a file.
    pub const FOLDER_NOT_A_DIRECTORY: &str = "folder-not-a-directory";
    /// A directory, a directory entry, or an entry's type could not be read.
    pub const FOLDER_UNREADABLE: &str = "folder-unreadable";
    /// `io::ErrorKind::StorageFull`.
    pub const DISK_FULL: &str = "disk-full";
    /// `io::ErrorKind::ReadOnlyFilesystem`.
    pub const DISK_READ_ONLY: &str = "disk-read-only";
    /// `io::ErrorKind::NotFound` when opening a document.
    pub const DOCUMENT_MISSING: &str = "document-missing";
    /// `io::ErrorKind::PermissionDenied` when opening a document.
    pub const DOCUMENT_PERMISSION: &str = "document-permission";
    /// pdfium refused the file: it is damaged or is not a PDF.
    pub const DOCUMENT_CORRUPT: &str = "document-corrupt";
    /// pdfium refused the file because it needs a password.
    pub const DOCUMENT_ENCRYPTED: &str = "document-encrypted";
    /// The document parsed, but there is no page to render a cover or a reading page from.
    pub const DOCUMENT_NO_PREVIEW: &str = "document-no-preview";
    /// `MirkError::ComponentUnavailable`: a native component is missing or could not be loaded.
    pub const COMPONENT_MISSING: &str = "component-missing";
    /// A write to the store failed.
    pub const STORE_WRITE: &str = "store-write";
    /// A reader adapter could not read a viewer's saved state.
    pub const PROVIDER_UNREADABLE: &str = "provider-unreadable";
    /// The catalogue names no cause, so the interface says the generic phrase.
    pub const UNKNOWN: &str = "unknown";
}

/// The code for an I/O cause met while walking a folder.
///
/// The four kinds the catalogue names are read from `ErrorKind`, which is the cause itself; everything
/// else is the folder's own “could not be read” row. Public so the desktop's scan command reuses this
/// rule instead of restating it.
pub fn folder_reason_code(kind: std::io::ErrorKind) -> &'static str {
    match kind {
        std::io::ErrorKind::PermissionDenied => reason::FOLDER_PERMISSION,
        std::io::ErrorKind::NotFound => reason::FOLDER_MISSING,
        std::io::ErrorKind::StorageFull => reason::DISK_FULL,
        std::io::ErrorKind::ReadOnlyFilesystem => reason::DISK_READ_ONLY,
        _ => reason::FOLDER_UNREADABLE,
    }
}

/// The code for an I/O cause met while opening one document.
///
/// A missing or unreadable *file* is its own pair of rows: “the folder is gone” would be a false
/// statement about a folder that is right there, which is why the two mappings are separate.
pub fn document_reason_code(kind: std::io::ErrorKind) -> &'static str {
    match kind {
        std::io::ErrorKind::NotFound => reason::DOCUMENT_MISSING,
        std::io::ErrorKind::PermissionDenied => reason::DOCUMENT_PERMISSION,
        std::io::ErrorKind::StorageFull => reason::DISK_FULL,
        std::io::ErrorKind::ReadOnlyFilesystem => reason::DISK_READ_ONLY,
        _ => reason::UNKNOWN,
    }
}

/// The code for a [`MirkError`] a scan reports as a whole, chosen by variant and never by text.
///
/// Two variants are read through the shape the scanner produces and not through their message:
/// `Storage` is a failed write of the watch row or of a document (`store-write`), and `InvalidPath`
/// is this crate's “the watched folder is not a directory” refusal — the only `InvalidPath`
/// [`Scanner::discover`] raises. `PathCoveredByWatchedFolder` is included because the desktop's scan
/// command produces it before scanning; the catalogue's other watch-shape row
/// (`folder-contains-covered`) has no producer in this build and is not invented here.
pub fn error_reason_code(error: &MirkError) -> &'static str {
    match error {
        MirkError::Io(error) => folder_reason_code(error.kind()),
        MirkError::ComponentUnavailable { .. } => reason::COMPONENT_MISSING,
        MirkError::PathCoveredByWatchedFolder { .. } => "folder-covered",
        MirkError::InvalidPath(_) => reason::FOLDER_NOT_A_DIRECTORY,
        MirkError::Storage(_) => reason::STORE_WRITE,
        MirkError::Adapter { .. } => reason::PROVIDER_UNREADABLE,
        _ => reason::UNKNOWN,
    }
}

/// The remedies named by every pdfium failure, so the error is actionable on its own and a caller
/// never has to guess what to install.
///
/// The third remedy is the one an end user of a packaged build can act on: `scripts/fetch-pdfium.sh`
/// and `$MIRK_PDFIUM_LIB` only mean something to someone running from a checkout.
const PDFIUM_REMEDIES: &str = "fetch it with scripts/fetch-pdfium.sh, set MIRK_PDFIUM_LIB to the \
     library file or its directory, or reinstall the application if this is a packaged build";

/// Where the pdfium native library should be loaded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfiumLibrary {
    /// A specific library file, for example `libpdfium.so` or `pdfium.dll`.
    File(PathBuf),
    /// A directory containing the platform's library file, for example `vendor/pdfium/lib`.
    Directory(PathBuf),
    /// The system library path — the last resort when neither an explicit path nor the vendor
    /// directory is available.
    System,
}

/// Resolves which pdfium library to load when there is no packaged copy of it — the development
/// chain, unchanged.
///
/// This is [`resolve_pdfium_library_with_packaged`] with the packaged candidate absent, which is
/// exactly what a checkout has: no bundle, no resource directory, nothing installed to carry the
/// library. It is kept as its own entry point because development resolution is the case a person
/// running `cargo test` needs, and because the development contract — `$MIRK_PDFIUM_LIB`, then
/// `vendor/pdfium/lib`, then the system path — is worth being able to name without mentioning
/// packaging at all.
///
/// `explicit` is the value of `$MIRK_PDFIUM_LIB`; the caller reads the environment and passes it in,
/// so this function reads no process state and can be tested without mutating it (an earlier review
/// in this project flagged in-process environment mutation as a race). `vendor` is the directory
/// `scripts/fetch-pdfium.sh` populates.
pub fn resolve_pdfium_library(
    explicit: Option<&Path>,
    vendor: &Path,
) -> Result<PdfiumLibrary, MirkError> {
    resolve_pdfium_library_with_packaged(explicit, None, vendor)
}

/// Resolves which pdfium library to load from every candidate the caller knows about.
///
/// Pure, like [`resolve_pdfium_library`]: the candidates arrive as arguments, so nothing here reads
/// the environment, the process's resource directory or any other process state, and a test can
/// drive every branch without mutating a shared cell.
///
/// Resolution order, and why it is this order:
///
/// 1. **`explicit`** — an existing file or directory wins outright. It is the caller's deliberate
///    override, so it outranks everything a default would pick. A path that does **not** exist is
///    an error rather than a fallback, even when a lower candidate would have worked: the caller
///    asked for that library specifically, and quietly ignoring a stale setting would hide the
///    misconfiguration behind a library they did not think they were using.
/// 2. **`packaged`** — the directory an installed application carries the library in. It outranks
///    the development checkout because a released build must load the copy that shipped with it,
///    not one that happens to sit in whatever directory it was started from; and it is
///    `Option<&Path>` because the location only exists in an installed app, so a caller outside one
///    passes `None`.
/// 3. **`vendor`** — `vendor/pdfium/lib`, what `scripts/fetch-pdfium.sh` populates. This is the
///    development path: it is chosen whenever the first two candidates are absent, which is what
///    keeps a developer from having to set anything.
/// 4. **the system library path** — the last resort, for a machine that installed pdfium itself.
///
/// A candidate that does not exist is skipped, never silently substituted: the returned
/// [`PdfiumLibrary`] names the place the library will be loaded from, so a load failure can be
/// traced back to the exact directory [`bind_pdfium`] was given.
pub fn resolve_pdfium_library_with_packaged(
    explicit: Option<&Path>,
    packaged: Option<&Path>,
    vendor: &Path,
) -> Result<PdfiumLibrary, MirkError> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Ok(PdfiumLibrary::File(path.to_path_buf()));
        }
        if path.is_dir() {
            return Ok(PdfiumLibrary::Directory(path.to_path_buf()));
        }
        return Err(pdfium_unavailable(format!(
            "the configured MIRK_PDFIUM_LIB path does not exist: {}",
            path.display()
        )));
    }

    if let Some(directory) = packaged {
        if directory.is_dir() {
            return Ok(PdfiumLibrary::Directory(directory.to_path_buf()));
        }
    }

    if vendor.is_dir() {
        Ok(PdfiumLibrary::Directory(vendor.to_path_buf()))
    } else {
        Ok(PdfiumLibrary::System)
    }
}

/// The single, actionable error reported when the pdfium library cannot be found or loaded.
///
/// It carries the underlying cause, so "the library is missing" and "the library is the wrong
/// architecture" are different messages rather than one shrug. It is a *component* failure, not
/// [`MirkError::NotSupported`]: page counting is implemented on every platform `mirk` targets, and it
/// is the native library that is absent.
fn pdfium_unavailable(cause: impl std::fmt::Display) -> MirkError {
    MirkError::ComponentUnavailable {
        component: "pdfium",
        message: format!("{cause}; {PDFIUM_REMEDIES}"),
    }
}

/// The repository-local pdfium directory, `vendor/pdfium/lib`.
///
/// Resolved from `CARGO_MANIFEST_DIR` rather than the current working directory: `cargo test` runs
/// with the crate directory as its working directory, so a cwd-relative path would not find it.
fn vendor_pdfium_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/lib")
}

/// The directory an installed application keeps the bundled pdfium in, as reported by the desktop
/// crate at startup.
///
/// This is process state on purpose, and it lives here rather than in
/// [`resolve_pdfium_library_with_packaged`] so that the resolver stays pure. The only way to learn
/// where a package put its resources is to ask the packaging layer, which happens once in the
/// shell's packaging setup (`crates/mirk-ui/src/packaging.rs`); every scan, watch event and
/// cover render then resolves against the same answer instead of reaching for a window handle it
/// does not have.
///
/// `None` when nothing was recorded — a test, a library user that is not the desktop app, or a
/// development run where the resource directory holds no bundled library. `None` means "no packaged
/// candidate", not "pdfium is missing": resolution falls through to the vendor directory and then
/// the system path exactly as it did before packaging existed.
static PACKAGED_PDFIUM_DIRECTORY: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

/// Records where the installed application keeps its bundled pdfium, for every later binding.
///
/// Called once from the shell's packaging setup, with the directory the bundle's resources were
/// copied to (see `scripts/package-linux.sh`). Passing `None` — or never calling this — leaves
/// resolution on the development chain, so a test or a non-desktop consumer is unaffected.
///
/// A second call is ignored rather than fatal: the value describes one installed layout for the life
/// of the process, and a caller that sets it twice has nothing to correct.
pub fn set_packaged_pdfium_directory(directory: Option<PathBuf>) {
    let _ = PACKAGED_PDFIUM_DIRECTORY.set(directory);
}

/// The packaged directory recorded by [`set_packaged_pdfium_directory`], if any.
fn packaged_pdfium_directory() -> Option<PathBuf> {
    PACKAGED_PDFIUM_DIRECTORY.get().cloned().flatten()
}

/// Loads and initializes the pdfium library described by `library`.
///
/// Every failure — a wrong path, a wrong architecture, a corrupt file — collapses to the same
/// actionable [`pdfium_unavailable`] error: the underlying `pdfium-render` message is not a
/// `&'static str` and the caller cannot act on it beyond the two remedies anyway.
fn bind_pdfium(library: &PdfiumLibrary) -> Result<Pdfium, MirkError> {
    let bindings = match library {
        PdfiumLibrary::File(path) => Pdfium::bind_to_library(path),
        PdfiumLibrary::Directory(directory) => {
            Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(directory))
        }
        PdfiumLibrary::System => Pdfium::bind_to_system_library(),
    };

    bindings
        .map(Pdfium::new)
        .map_err(|error| pdfium_unavailable(format!("{error:?}")))
}

/// Binds the pdfium native library the same way every scan does.
///
/// The cover path (R32) runs outside a scan pass — a card asks for a cover on demand — but it must
/// resolve the library by exactly the same rules as page counting, so this reuses
/// [`resolve_pdfium_library`] and the vendor directory instead of growing a second discovery path.
/// Tests call it too, so a cover test and a scan test cannot disagree about where pdfium comes from.
///
/// A library that cannot be found or loaded is one actionable [`MirkError::ComponentUnavailable`],
/// exactly as [`Scanner::scan`] reports it.
pub fn bind_pdfium_library() -> Result<Pdfium, MirkError> {
    bind_pdfium_specifying(
        std::env::var_os("MIRK_PDFIUM_LIB")
            .map(PathBuf::from)
            .as_deref(),
    )
}

/// [`bind_pdfium_library`]'s testable core: the explicit library path is a parameter rather than
/// process state, so resolution can be exercised without mutating the environment.
///
/// The packaged candidate is read from [`PACKAGED_PDFIUM_DIRECTORY`] here rather than being passed
/// through every caller, so a packaged application resolves from its own resources without any
/// scan, watch or cover call site having to know that packaging exists.
fn bind_pdfium_specifying(explicit: Option<&Path>) -> Result<Pdfium, MirkError> {
    let packaged = packaged_pdfium_directory();
    let library = resolve_pdfium_library_with_packaged(
        explicit,
        packaged.as_deref(),
        &vendor_pdfium_directory(),
    )?;
    bind_pdfium(&library)
}

/// A PDF whose page count and metadata were read and persisted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountedDocument {
    /// Absolute path of the document.
    pub path: PathBuf,
    /// Real page count, from the PDF parser. Never `0` — an uncountable document is not counted.
    pub pages: u32,
    /// The Info dictionary's `Title`, when it exists.
    pub title: Option<String>,
    /// The Info dictionary's `Author`, when it exists.
    pub author: Option<String>,
}

/// A path the scan could not turn into a counted document, and why.
///
/// A failure is never fatal: it is reported and the scan continues. When the path names a
/// discovered PDF, the document is still stored, with `pages` left `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanFailure {
    /// The path that failed. For a directory this is the directory that could not be read.
    pub path: PathBuf,
    /// A human-readable, non-fatal description. **The log's, not the interface's** (S1).
    pub reason: String,
    /// The catalogue code for the cause (S2), from the `reason` module. The interface renders the
    /// sentence for this and never `reason`.
    pub reason_code: &'static str,
}

/// The counted documents and failures produced by inspecting a set of paths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanOutcome {
    /// Documents whose page count and metadata were read and persisted.
    pub counted: Vec<CountedDocument>,
    /// Paths that could not be counted, or could not be persisted.
    pub failures: Vec<ScanFailure>,
}

/// The PDFs found under a watched root, before any of them is parsed.
///
/// Discovery and parsing are separate so that "the file vanished between the two" is an ordinary
/// reported failure rather than a special case inside the walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    /// The canonicalised watched root.
    pub root: PathBuf,
    /// PDF-extension files found, sorted by path. Includes files that may fail to parse later.
    pub pdfs: Vec<PathBuf>,
    /// Paths deliberately **not** followed: symlinks found inside the watched root. Reported so a
    /// symlinked folder that contributed nothing can be explained, instead of being invisible.
    pub skipped: Vec<PathBuf>,
    /// Directories and entries that could not be read, with why.
    pub failures: Vec<ScanFailure>,
}

/// The outcome of scanning one watched folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanReport {
    /// The canonicalised watched root.
    pub root: PathBuf,
    /// Every PDF-extension path discovered, sorted by path.
    pub discovered: Vec<PathBuf>,
    /// PDFs whose page count and metadata were read and persisted.
    pub counted: Vec<CountedDocument>,
    /// Paths deliberately not followed (symlinks inside the root).
    pub skipped: Vec<PathBuf>,
    /// Unreadable directories plus PDFs that could not be counted or persisted.
    pub failures: Vec<ScanFailure>,
}

impl ScanReport {
    /// How many PDFs were discovered.
    pub fn discovered_count(&self) -> usize {
        self.discovered.len()
    }

    /// How many PDFs were counted and persisted.
    pub fn counted_count(&self) -> usize {
        self.counted.len()
    }

    /// How many failures were reported. A failure does not abort the scan.
    pub fn failure_count(&self) -> usize {
        self.failures.len()
    }

    /// How many paths were deliberately not followed.
    pub fn skipped_count(&self) -> usize {
        self.skipped.len()
    }
}

/// Scans watched folders into a [`Store`], using an injected [`FileIdentity`].
///
/// The scanner borrows both collaborators, so it is cheap to construct and cannot outlive them.
/// The pdfium native library is bound per public call rather than held for the scanner's lifetime,
/// so a process can safely hold several scanners and the native library is released as soon as a
/// call returns.
pub struct Scanner<'a> {
    store: &'a Store,
    identity: &'a dyn FileIdentity,
    /// The value of `$MIRK_PDFIUM_LIB`, read once when the scanner is built and passed to the pure
    /// resolver. `None` means "not configured".
    explicit_pdfium: Option<PathBuf>,
}

impl<'a> Scanner<'a> {
    /// Builds a scanner over `store`, deriving document identity from `identity`.
    ///
    /// The pdfium library location is read from `$MIRK_PDFIUM_LIB` here, once, rather than inside
    /// the resolver; tests can then drive resolution without mutating the process environment.
    pub fn new(store: &'a Store, identity: &'a dyn FileIdentity) -> Self {
        Self::with_pdfium_library(
            store,
            identity,
            std::env::var_os("MIRK_PDFIUM_LIB").map(PathBuf::from),
        )
    }

    /// Builds a scanner that resolves pdfium from `explicit` instead of `$MIRK_PDFIUM_LIB`.
    ///
    /// An explicit path that does not exist is a hard error, not a fallback, so a caller can prove
    /// the missing-library path without mutating process state.
    pub fn with_pdfium_library(
        store: &'a Store,
        identity: &'a dyn FileIdentity,
        explicit: Option<PathBuf>,
    ) -> Self {
        Self {
            store,
            identity,
            explicit_pdfium: explicit,
        }
    }

    /// Resolves and binds the pdfium native library for this scanner.
    ///
    /// Crate-visible so [`WatchBridge`] can probe the library before it starts watching, turning a
    /// missing library into one actionable error instead of one failure per event. The instance this
    /// returns must not outlive the work it was bound for: pdfium is single-threaded behind a
    /// process-wide lock that is held while any instance is alive, so a binding that stayed alive
    /// would block every other pdfium caller in the process (see `watch`'s module documentation).
    pub(crate) fn pdfium(&self) -> Result<Pdfium, MirkError> {
        bind_pdfium_specifying(self.explicit_pdfium.as_deref())
    }

    /// Records `folder`, walks it, counts and persists every PDF found, and returns a report.
    ///
    /// The folder is canonicalised before it is recorded, and recorded idempotently, so scanning
    /// the same folder twice leaves one `folders` row and the same documents. Returns an error only
    /// when the pdfium library cannot be loaded, the folder itself cannot be used (it does not
    /// exist, or is not a directory) or the store cannot be written; every per-file problem is a
    /// [`ScanFailure`] in the report.
    pub fn scan(&self, folder: impl AsRef<Path>) -> Result<ScanReport, MirkError> {
        // Bind once for the whole scan, so a missing or unloadable library is reported before the
        // folder is recorded and before any document is inspected.
        let pdfium = self.pdfium()?;
        let discovery = self.discover_with(folder)?;
        self.store.record_folder(&discovery.root, true)?;

        let outcome = self.count_and_persist_with(&pdfium, &discovery.pdfs);
        let mut failures = discovery.failures;
        failures.extend(outcome.failures);

        Ok(ScanReport {
            root: discovery.root,
            discovered: discovery.pdfs,
            counted: outcome.counted,
            skipped: discovery.skipped,
            failures,
        })
    }

    /// Walks `folder` and returns the PDFs under it, without parsing or persisting anything.
    ///
    /// This is pure filesystem work and deliberately does **not** need the pdfium library: listing
    /// what is in a folder has to keep working when page counting cannot run at all. The root is
    /// canonicalised and symlinks inside it are not followed; unreadable directories are collected
    /// as failures rather than aborting the walk. [`Scanner::scan`] binds the library before it
    /// walks, so a missing library is still one actionable error rather than a folder recorded for
    /// nothing.
    pub fn discover(&self, folder: impl AsRef<Path>) -> Result<Discovery, MirkError> {
        self.discover_with(folder)
    }

    /// The filesystem walk behind [`Scanner::discover`], with no library check.
    fn discover_with(&self, folder: impl AsRef<Path>) -> Result<Discovery, MirkError> {
        let root = folder.as_ref().canonicalize()?;
        if !root.is_dir() {
            return Err(MirkError::InvalidPath(format!(
                "the watched folder is not a directory: {}",
                root.display()
            )));
        }

        let mut pdfs = Vec::new();
        let mut skipped = Vec::new();
        let mut failures = Vec::new();
        let mut pending = vec![root.clone()];

        while let Some(directory) = pending.pop() {
            let entries = match std::fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) => {
                    failures.push(ScanFailure {
                        path: directory,
                        reason: format!("cannot read the directory: {error}"),
                        reason_code: folder_reason_code(error.kind()),
                    });
                    continue;
                }
            };

            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        // The operation is “read one entry of a directory that exists”, so a vanished
                        // path here is a folder whose contents could not be read — not a folder that
                        // is no longer at its own path.
                        failures.push(ScanFailure {
                            path: directory.clone(),
                            reason: format!("cannot read a directory entry: {error}"),
                            reason_code: reason::FOLDER_UNREADABLE,
                        });
                        continue;
                    }
                };

                let file_type = match entry.file_type() {
                    Ok(file_type) => file_type,
                    Err(error) => {
                        failures.push(ScanFailure {
                            path: entry.path(),
                            reason: format!("cannot read the entry's type: {error}"),
                            reason_code: reason::FOLDER_UNREADABLE,
                        });
                        continue;
                    }
                };

                let path = entry.path();

                // Symlinks found inside the watched root are never followed: the root itself was
                // canonicalised, and following a link back up the tree would loop forever. They are
                // reported rather than silently dropped, so a folder that contributed nothing is
                // explainable instead of invisible.
                if file_type.is_symlink() {
                    skipped.push(path);
                    continue;
                }

                if file_type.is_dir() {
                    pending.push(path);
                } else if file_type.is_file() {
                    match extension_of(&path) {
                        Extension::Pdf => pdfs.push(path),
                        // A name this store cannot represent is reported rather than skipped: a file
                        // that vanishes from the report is indistinguishable from a file that is not
                        // there, which is the failure mode this project exists to avoid.
                        Extension::Undecodable => failures.push(ScanFailure {
                            path,
                            reason:
                                "the file name is not valid UTF-8, so its path cannot be stored"
                                    .to_string(),
                            // The catalogue names no cause for a name this build cannot represent;
                            // the interface says the generic phrase rather than the raw sentence.
                            reason_code: reason::UNKNOWN,
                        }),
                        Extension::Other => {}
                    }
                }
            }
        }

        pdfs.sort();
        skipped.sort();
        Ok(Discovery {
            root,
            pdfs,
            skipped,
            failures,
        })
    }

    /// Counts and persists exactly `paths`, skipping discovery entirely.
    ///
    /// Exposed because discovery and parsing are separate steps in reality as well as here: a file
    /// can be discovered and then disappear before it is read. Callers that only have a known list
    /// of files (a retry, a single-file refresh) can use this directly. Per-path problems are
    /// reported in the outcome; the only error returned is the one actionable failure of the whole
    /// batch — pdfium could not be loaded, which would otherwise be one identical failure per path.
    pub fn count_and_persist(&self, paths: &[PathBuf]) -> Result<ScanOutcome, MirkError> {
        let pdfium = self.pdfium()?;
        Ok(self.count_and_persist_with(&pdfium, paths))
    }

    /// The per-path loop behind [`Scanner::count_and_persist`], with pdfium already loaded.
    ///
    /// Crate-visible so [`WatchBridge`] can bind the library for one event, call this with that
    /// binding, and release it before the watcher waits for the next event: a binding kept across
    /// events would hold pdfium's process-wide lock for as long as the watch ran.
    pub(crate) fn count_and_persist_with(&self, pdfium: &Pdfium, paths: &[PathBuf]) -> ScanOutcome {
        let mut outcome = ScanOutcome::default();

        for path in paths {
            // Identity first: it is cheap on POSIX, and a failure to determine it is not fatal.
            // Without one the document is still resolved by path, which the store supports.
            let identity = self.identity.identity(path).ok();

            match inspect(pdfium, path) {
                Ok(inspection) => {
                    let mut document = Document::new(path.clone());
                    document.identity = identity;
                    document.pages = Some(inspection.pages);
                    document.title = inspection.title.clone();
                    document.author = inspection.author.clone();

                    match self.upsert_for_import(&document) {
                        Ok((id, was_new)) => {
                            self.apply_cover_for_new_document(id, was_new, path, &mut outcome);
                            outcome.counted.push(CountedDocument {
                                path: path.clone(),
                                pages: inspection.pages,
                                title: inspection.title,
                                author: inspection.author,
                            });
                        }
                        Err(error) => outcome.failures.push(ScanFailure {
                            path: path.clone(),
                            reason: format!("cannot persist the document: {error}"),
                            // The cause is the store's write, whatever the driver said inside it.
                            reason_code: reason::STORE_WRITE,
                        }),
                    }
                }
                Err(failure) => {
                    // The document exists but cannot be counted. Store it with an unknown page
                    // count so the library still knows about it — and never with 0.
                    let mut document = Document::new(path.clone());
                    document.identity = identity;
                    match self.upsert_for_import(&document) {
                        Ok((id, was_new)) => {
                            self.apply_cover_for_new_document(id, was_new, path, &mut outcome);
                        }
                        Err(error) => {
                            outcome.failures.push(ScanFailure {
                                path: path.clone(),
                                reason: format!("cannot persist the document: {error}"),
                                reason_code: reason::STORE_WRITE,
                            });
                            continue;
                        }
                    }
                    outcome.failures.push(ScanFailure {
                        path: path.clone(),
                        reason: failure.reason,
                        reason_code: failure.reason_code,
                    });
                }
            }
        }

        outcome
    }

    /// Upserts `document` and reports whether it was a new row, so import-only metadata is applied
    /// exactly once.
    fn upsert_for_import(&self, document: &Document) -> Result<(i64, bool), MirkError> {
        let existed = self.store.document_exists(document)?;
        let id = self.store.upsert_document(document)?;
        Ok((id, !existed))
    }

    /// Applies the Mirk cover keys a newly imported PDF carries, if any.
    ///
    /// Page covers always apply. Image covers are decoded and written into the store's data
    /// directory's covers folder, and are skipped when the store has no data directory (an in-memory
    /// store). Metadata read errors — legacy, malformed or encrypted PDFs — are ignored so the import
    /// still records the document.
    fn apply_cover_for_new_document(
        &self,
        id: i64,
        was_new: bool,
        path: &Path,
        outcome: &mut ScanOutcome,
    ) {
        if !was_new {
            return;
        }
        if let Err(error) = self.apply_embedded_cover(id, path) {
            outcome.failures.push(ScanFailure {
                path: path.to_path_buf(),
                reason: format!("cannot apply the file's Mirk cover: {error}"),
                reason_code: reason::STORE_WRITE,
            });
        }
    }

    fn apply_embedded_cover(&self, id: i64, path: &Path) -> Result<(), MirkError> {
        let metadata = match read_file_metadata(path) {
            Ok(metadata) => metadata,
            Err(_) => return Ok(()),
        };
        let Some(cover) = metadata.cover else {
            return Ok(());
        };
        match cover {
            MirkCover::Page(page) => self.store.set_cover_page(id, Some(page)),
            MirkCover::Image { data_url } => {
                let Some(data_directory) = self.store.data_directory() else {
                    return Ok(());
                };
                let Some((mime, bytes)) = decode_data_url(&data_url) else {
                    return Ok(());
                };
                let Some(extension) = cover_image_extension(&mime) else {
                    return Ok(());
                };
                if bytes.is_empty() {
                    return Ok(());
                }
                let covers = data_directory.join("covers");
                std::fs::create_dir_all(&covers)?;
                let file_name = format!("{id}-cover.{extension}");
                write_cover_atomically(&covers.join(&file_name), &bytes)?;
                self.store.set_cover_image(id, Some(&file_name))?;
                self.store.set_cover_source(id, CoverSource::Image)?;
                Ok(())
            }
        }
    }
}

/// The file extension for an image cover MIME type published in a PDF's Mirk keys.
fn cover_image_extension(mime: &str) -> Option<&'static str> {
    match mime.to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/bmp" => Some("bmp"),
        _ => None,
    }
}

/// Writes `bytes` through a sibling temporary file and a rename, matching `set_cover_image`.
fn write_cover_atomically(path: &Path, bytes: &[u8]) -> Result<(), MirkError> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes)?;
    if let Err(error) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(())
}

/// What a single readable PDF contributes.
struct Inspection {
    pages: u32,
    title: Option<String>,
    author: Option<String>,
}

/// A failure with the catalogue code for its cause, before it becomes a [`ScanFailure`] or a
/// [`CoverOutcome::Unavailable`].
///
/// One shape for the whole crate, so “the reason is for the log and the code is for the interface” is
/// stated once (S1, S2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cause {
    pub(crate) reason: String,
    pub(crate) reason_code: &'static str,
}

impl Cause {
    pub(crate) fn new(reason: impl Into<String>, reason_code: &'static str) -> Self {
        Self {
            reason: reason.into(),
            reason_code,
        }
    }
}

/// The catalogue code for a pdfium load failure, chosen from what pdfium reports.
///
/// `IoError` carries the [`std::io::Error`] itself, so a missing file and a permission denial are read
/// from `ErrorKind` rather than from the rendered message. A password or security refusal is its own
/// row; every other refusal — a format error, a damaged document — is the damaged-PDF sentence.
pub(crate) fn pdfium_reason_code(error: &PdfiumError) -> &'static str {
    match error {
        PdfiumError::IoError(error) => document_reason_code(error.kind()),
        PdfiumError::PdfiumLibraryInternalError(
            PdfiumInternalError::PasswordError | PdfiumInternalError::SecurityError,
        ) => reason::DOCUMENT_ENCRYPTED,
        _ => reason::DOCUMENT_CORRUPT,
    }
}

/// Opens `document` with pdfium, naming the cause in catalogue terms when it cannot be parsed.
///
/// The one place the “cannot parse the PDF” mapping lives, so a scan, a cover and a reader page
/// classify a missing, damaged or encrypted file with the same code (S2) and the same words for the
/// log (S1).
pub(crate) fn open_document<'a>(
    pdfium: &'a Pdfium,
    document: &Path,
) -> Result<PdfDocument<'a>, Cause> {
    pdfium.load_pdf_from_file(document, None).map_err(|error| {
        Cause::new(
            format!("cannot parse the PDF: {error}"),
            pdfium_reason_code(&error),
        )
    })
}

/// The page at zero-based `page` of `document`, or the cause for a page it does not have.
///
/// Shared by the cover renderer and the reader's page renderer so “there is no page” and “the page
/// cannot be read” keep one reason and one catalogue code. A document with no page at all is the
/// catalogue's own no-preview row; a page number the document does not have is pdfium's refusal read
/// by name (`PageIndexOutOfBounds`), which no catalogue row names — and anything else is a page that
/// is there and cannot be read, the damaged-PDF sentence.
///
/// The index type is pdfium's own `u16`, so a value past its range is refused by name instead of
/// panicking inside the binding. R32's borrow trap is kept in mind here: the page handle is bound to
/// a name before it is used, because `pages.get(i)` returns a page that outlives the collection
/// borrow it came from.
pub(crate) fn page_at<'a>(document: &PdfDocument<'a>, page: u32) -> Result<PdfPage<'a>, Cause> {
    let pages = document.pages();
    if pages.is_empty() {
        // A document with no page has nothing to render, which is its own catalogue sentence.
        return Err(Cause::new(
            "the PDF contains no pages",
            reason::DOCUMENT_NO_PREVIEW,
        ));
    }

    let index = u16::try_from(page).map_err(|_| {
        Cause::new(
            format!("page {page} is beyond the supported range"),
            reason::UNKNOWN,
        )
    })?;

    let page_handle = pages.get(index).map_err(|error| {
        let reason_code = match error {
            PdfiumError::PageIndexOutOfBounds => reason::UNKNOWN,
            _ => reason::DOCUMENT_CORRUPT,
        };
        Cause::new(format!("cannot read page {page}: {error}"), reason_code)
    })?;

    Ok(page_handle)
}

/// Reads the page count and metadata of one PDF, or explains why it cannot.
///
/// pdfium refuses a document that is encrypted and given no password, so an encrypted PDF never
/// reaches the page count: it is reported as a failure instead. A document that loads but reports
/// no pages is a failure too, never a `0`-page book — and the catalogue has no row for it, so it says
/// the generic phrase.
fn inspect(pdfium: &Pdfium, path: &Path) -> Result<Inspection, Cause> {
    let document = open_document(pdfium, path)?;

    let pages = document.pages().len();
    if pages == 0 {
        // A "PDF" that parses but has no pages cannot be read; it is a failure, not a 0-page book.
        return Err(Cause::new("the PDF contains no pages", reason::UNKNOWN));
    }

    let metadata = document.metadata();
    let title = metadata
        .get(PdfDocumentMetadataTagType::Title)
        .map(|tag| tag.value().to_string());
    let author = metadata
        .get(PdfDocumentMetadataTagType::Author)
        .map(|tag| tag.value().to_string());

    Ok(Inspection {
        pages: u32::from(pages),
        title,
        author,
    })
}

/// What a path's extension says about the file.
enum Extension {
    /// A PDF, by extension (case-insensitive).
    Pdf,
    /// Not a PDF, or no extension at all.
    Other,
    /// The extension is present but not valid UTF-8, so the path cannot be stored in the first
    /// place. Distinguished from [`Extension::Other`] because this one must be *reported*.
    Undecodable,
}

/// Classifies a path by its extension.
fn extension_of(path: &Path) -> Extension {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) if extension.eq_ignore_ascii_case("pdf") => Extension::Pdf,
        Some(_) => Extension::Other,
        None if path.extension().is_some() => Extension::Undecodable,
        None => Extension::Other,
    }
}

#[cfg(test)]
mod tests {
    //! S5: the packaged candidate is a fact of resolution, so it is tested on the pure resolver —
    //! no process state, no native library, no Tauri application. These fixtures are directories
    //! that *look like* a library directory; nothing here loads pdfium, and nothing here needs the
    //! ~8 MB file to be present. The development chain is covered by `tests/scanner.rs`, which stays
    //! untouched: a test that had to change to accommodate packaging would be the warning sign.

    use super::{resolve_pdfium_library, resolve_pdfium_library_with_packaged};
    use crate::PdfiumLibrary;
    use mirk_core::MirkError;
    use std::path::PathBuf;

    /// A temporary directory holding one library-shaped directory per test.
    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("create a temporary directory");
            let root = dir.path().to_path_buf();
            Self { _dir: dir, root }
        }

        /// A directory that exists, named `name`.
        fn directory(&self, name: &str) -> PathBuf {
            let path = self.root.join(name);
            std::fs::create_dir_all(&path).expect("create the fixture directory");
            path
        }

        /// A directory that deliberately does not exist.
        fn absent(&self, name: &str) -> PathBuf {
            self.root.join(name)
        }
    }

    #[test]
    fn chooses_the_packaged_directory_when_it_is_the_only_candidate_that_exists() {
        let fixture = Fixture::new();
        let packaged = fixture.directory("resources/pdfium");
        let vendor = fixture.absent("vendor/pdfium/lib");

        let resolved =
            resolve_pdfium_library_with_packaged(None, Some(packaged.as_path()), &vendor)
                .expect("a packaged directory resolves without a development checkout");
        assert_eq!(
            resolved,
            PdfiumLibrary::Directory(packaged),
            "an installed application must load the copy that shipped with it"
        );
    }

    #[test]
    fn the_packaged_directory_outranks_the_development_checkout() {
        let fixture = Fixture::new();
        let packaged = fixture.directory("resources/pdfium");
        let vendor = fixture.directory("vendor/pdfium/lib");

        let resolved =
            resolve_pdfium_library_with_packaged(None, Some(packaged.as_path()), &vendor)
                .expect("both candidates exist, so resolution succeeds");
        assert_eq!(
            resolved,
            PdfiumLibrary::Directory(packaged),
            "a released build must not prefer a vendor directory that happens to sit next to it"
        );
    }

    #[test]
    fn an_explicit_library_still_wins_over_the_packaged_directory() {
        let fixture = Fixture::new();
        let packaged = fixture.directory("resources/pdfium");
        let vendor = fixture.directory("vendor/pdfium/lib");
        let library = fixture.root.join("chosen/libpdfium.so");
        std::fs::create_dir_all(library.parent().expect("the library has a parent"))
            .expect("create the library directory");
        std::fs::write(&library, b"a stand-in; resolution never loads it")
            .expect("write the stand-in library");

        let resolved =
            resolve_pdfium_library_with_packaged(Some(&library), Some(packaged.as_path()), &vendor)
                .expect("an existing explicit file resolves");
        assert_eq!(
            resolved,
            PdfiumLibrary::File(library),
            "$MIRK_PDFIUM_LIB is the caller's deliberate override and outranks the bundle"
        );
    }

    #[test]
    fn a_missing_explicit_library_is_an_error_that_names_the_remedy() {
        let fixture = Fixture::new();
        // A packaged copy *does* exist: the error must still be raised, because falling through
        // here would silently ignore a setting the caller believes is in force.
        let packaged = fixture.directory("resources/pdfium");
        let vendor = fixture.directory("vendor/pdfium/lib");
        let stale = fixture.absent("stale/libpdfium.so");

        let error =
            resolve_pdfium_library_with_packaged(Some(&stale), Some(packaged.as_path()), &vendor)
                .expect_err("a stale explicit path is an error, not a fallback");
        let MirkError::ComponentUnavailable { component, message } = error else {
            panic!("expected MirkError::ComponentUnavailable, got {error:?}");
        };
        assert_eq!(component, "pdfium");
        assert!(
            message.contains("does not exist"),
            "the error names the cause: {message}"
        );
        assert!(
            message.contains("fetch-pdfium.sh"),
            "names the fetch script: {message}"
        );
        assert!(
            message.contains("MIRK_PDFIUM_LIB"),
            "names the environment variable: {message}"
        );
        assert!(
            message.contains("reinstall"),
            "names the remedy an end user of a packaged build can act on: {message}"
        );
    }

    #[test]
    fn the_development_chain_is_unchanged_when_there_is_no_packaged_copy() {
        let fixture = Fixture::new();
        let absent_packaged = fixture.absent("resources/pdfium");
        let vendor = fixture.directory("vendor/pdfium/lib");

        // Both entry points agree, so packaging cannot have changed the developer's path.
        let packaged_aware =
            resolve_pdfium_library_with_packaged(None, Some(absent_packaged.as_path()), &vendor)
                .expect("the vendor directory resolves");
        assert_eq!(packaged_aware, PdfiumLibrary::Directory(vendor.clone()));
        assert_eq!(
            resolve_pdfium_library(None, &vendor).expect("the vendor directory resolves"),
            PdfiumLibrary::Directory(vendor),
        );
    }

    #[test]
    fn the_system_library_is_still_the_last_resort() {
        let fixture = Fixture::new();
        let absent_packaged = fixture.absent("resources/pdfium");
        let absent_vendor = fixture.absent("vendor/pdfium/lib");

        let resolved = resolve_pdfium_library_with_packaged(
            None,
            Some(absent_packaged.as_path()),
            &absent_vendor,
        )
        .expect("the system library is always the last resort");
        assert_eq!(resolved, PdfiumLibrary::System);
    }

    // --- S1/S2 of `odd/tasks/error-phrases.md`: every cause has its catalogue code -------------

    /// The names are the spec's, verbatim: the interface looks up `error.<code>`, so a typo here is a
    /// sentence nobody ever sees.
    #[test]
    fn every_code_this_crate_can_name_is_spelled_the_way_the_catalogue_spells_it() {
        use crate::reason;
        let table: [(&str, &str); 14] = [
            (reason::FOLDER_PERMISSION, "folder-permission"),
            (reason::FOLDER_MISSING, "folder-missing"),
            (reason::FOLDER_NOT_A_DIRECTORY, "folder-not-a-directory"),
            (reason::FOLDER_UNREADABLE, "folder-unreadable"),
            (reason::DISK_FULL, "disk-full"),
            (reason::DISK_READ_ONLY, "disk-read-only"),
            (reason::DOCUMENT_MISSING, "document-missing"),
            (reason::DOCUMENT_PERMISSION, "document-permission"),
            (reason::DOCUMENT_CORRUPT, "document-corrupt"),
            (reason::DOCUMENT_ENCRYPTED, "document-encrypted"),
            (reason::DOCUMENT_NO_PREVIEW, "document-no-preview"),
            (reason::COMPONENT_MISSING, "component-missing"),
            (reason::STORE_WRITE, "store-write"),
            (reason::UNKNOWN, "unknown"),
        ];
        for (code, expected) in table {
            assert_eq!(code, expected);
        }
    }

    /// The four `ErrorKind`s the catalogue names, plus the fallbacks, for the two contexts that read
    /// them. Nothing here looks at a rendered message.
    #[test]
    fn io_causes_map_to_the_catalogue_rows_by_kind() {
        use crate::reason;
        use std::io::ErrorKind;

        assert_eq!(
            crate::folder_reason_code(ErrorKind::PermissionDenied),
            reason::FOLDER_PERMISSION
        );
        assert_eq!(
            crate::folder_reason_code(ErrorKind::NotFound),
            reason::FOLDER_MISSING
        );
        assert_eq!(
            crate::folder_reason_code(ErrorKind::StorageFull),
            reason::DISK_FULL
        );
        assert_eq!(
            crate::folder_reason_code(ErrorKind::ReadOnlyFilesystem),
            reason::DISK_READ_ONLY
        );
        assert_eq!(
            crate::folder_reason_code(ErrorKind::InvalidData),
            reason::FOLDER_UNREADABLE
        );

        assert_eq!(
            crate::document_reason_code(ErrorKind::NotFound),
            reason::DOCUMENT_MISSING
        );
        assert_eq!(
            crate::document_reason_code(ErrorKind::PermissionDenied),
            reason::DOCUMENT_PERMISSION
        );
        assert_eq!(
            crate::document_reason_code(ErrorKind::StorageFull),
            reason::DISK_FULL
        );
        assert_eq!(
            crate::document_reason_code(ErrorKind::ReadOnlyFilesystem),
            reason::DISK_READ_ONLY
        );
        // The catalogue has no “a document could not be opened for another reason” row, and inventing
        // one from an I/O kind would tell the reader something this build does not know.
        assert_eq!(
            crate::document_reason_code(ErrorKind::InvalidData),
            reason::UNKNOWN
        );
    }

    /// `MirkError` variants, by shape — never by the sentence inside them.
    #[test]
    fn a_mirk_error_is_labelled_by_its_variant() {
        use crate::reason;
        use mirk_core::domain::Platform;

        assert_eq!(
            crate::error_reason_code(&MirkError::Io(std::io::Error::from(
                std::io::ErrorKind::PermissionDenied
            ))),
            reason::FOLDER_PERMISSION
        );
        assert_eq!(
            crate::error_reason_code(&MirkError::ComponentUnavailable {
                component: "pdfium",
                message: "the library is missing".to_string(),
            }),
            reason::COMPONENT_MISSING
        );
        assert_eq!(
            crate::error_reason_code(&MirkError::PathCoveredByWatchedFolder {
                path: "/library/pdfs".to_string(),
                covering: "/library".to_string(),
            }),
            "folder-covered"
        );
        assert_eq!(
            crate::error_reason_code(&MirkError::InvalidPath(
                "the watched folder is not a directory: /library/a.pdf".to_string()
            )),
            reason::FOLDER_NOT_A_DIRECTORY
        );
        assert_eq!(
            crate::error_reason_code(&MirkError::Storage("database is locked".to_string())),
            reason::STORE_WRITE
        );
        assert_eq!(
            crate::error_reason_code(&MirkError::Adapter {
                provider: "evince-gvfs",
                message: "unexpected end of file".to_string(),
            }),
            reason::PROVIDER_UNREADABLE
        );
        assert_eq!(
            crate::error_reason_code(&MirkError::NotSupported {
                capability: "open-document detection",
                platform: Platform::Other,
            }),
            reason::UNKNOWN
        );
    }

    /// pdfium's own refusals: the password and security errors are the encrypted row, an I/O error
    /// keeps the `ErrorKind`'s row, and every other refusal is a damaged PDF.
    #[test]
    fn pdfium_refusals_map_to_the_document_rows() {
        use crate::reason;
        use pdfium_render::prelude::{PdfiumError, PdfiumInternalError};
        use std::io::ErrorKind;

        let password = PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError);
        assert_eq!(
            crate::pdfium_reason_code(&password),
            reason::DOCUMENT_ENCRYPTED
        );
        let security = PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::SecurityError);
        assert_eq!(
            crate::pdfium_reason_code(&security),
            reason::DOCUMENT_ENCRYPTED
        );

        let format = PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::FormatError);
        assert_eq!(crate::pdfium_reason_code(&format), reason::DOCUMENT_CORRUPT);

        let denied = PdfiumError::IoError(std::io::Error::from(ErrorKind::PermissionDenied));
        assert_eq!(
            crate::pdfium_reason_code(&denied),
            reason::DOCUMENT_PERMISSION
        );
        let missing = PdfiumError::IoError(std::io::Error::from(ErrorKind::NotFound));
        assert_eq!(
            crate::pdfium_reason_code(&missing),
            reason::DOCUMENT_MISSING
        );

        // StorageFull and ReadOnlyFilesystem reach a document through the same `IoError`.
        let full = PdfiumError::IoError(std::io::Error::from(ErrorKind::StorageFull));
        assert_eq!(crate::pdfium_reason_code(&full), reason::DISK_FULL);
        let read_only = PdfiumError::IoError(std::io::Error::from(ErrorKind::ReadOnlyFilesystem));
        assert_eq!(
            crate::pdfium_reason_code(&read_only),
            reason::DISK_READ_ONLY
        );
    }

    /// A document that is not there, and one that is not a PDF, met through the real scan loop: the
    /// code survives `count_and_persist` into [`ScanFailure`] — which is what the webview receives.
    #[test]
    fn a_scan_failure_carries_the_code_of_the_cause_that_produced_it() {
        use crate::reason;
        use mirk_core::domain::Platform;
        use mirk_core::FileId;

        struct NoIdentity;

        impl crate::FileIdentity for NoIdentity {
            fn id(&self) -> &'static str {
                "none"
            }

            fn identity(&self, _path: &std::path::Path) -> Result<FileId, MirkError> {
                Err(MirkError::NotSupported {
                    capability: "file identity",
                    platform: Platform::Other,
                })
            }
        }

        let store = mirk_store::Store::open_in_memory().expect("an in-memory store");
        let scanner = crate::Scanner::with_pdfium_library(&store, &NoIdentity, None);
        let directory = tempfile::tempdir().expect("a temporary directory");
        let missing = directory.path().join("gone.pdf");
        let damaged = directory.path().join("damaged.pdf");
        std::fs::write(&damaged, b"not a PDF at all").expect("write the damaged fixture");

        let outcome = scanner
            .count_and_persist(&[missing, damaged])
            .expect("binding pdfium is the only failure of the batch");

        let codes: Vec<&str> = outcome
            .failures
            .iter()
            .map(|failure| failure.reason_code)
            .collect();
        assert_eq!(
            codes,
            vec![reason::DOCUMENT_MISSING, reason::DOCUMENT_CORRUPT]
        );
        // The raw cause still travels for the log; it is simply not what the interface renders.
        for failure in &outcome.failures {
            assert!(!failure.reason.is_empty(), "the log keeps a reason");
        }
    }

    /// `None` is what a caller outside an installed application passes, and it must behave exactly
    /// like the development resolver rather than pretending a packaged directory exists.
    #[test]
    fn no_packaged_candidate_is_not_an_error() {
        let fixture = Fixture::new();
        let vendor = fixture.directory("vendor/pdfium/lib");

        let resolved = resolve_pdfium_library_with_packaged(None, None, &vendor)
            .expect("a missing packaged candidate falls through");
        assert_eq!(resolved, PdfiumLibrary::Directory(vendor));
    }
}
