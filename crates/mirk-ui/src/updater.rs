//! The signed updater: check, download, verify, install and relaunch (T12B, S1).
//!
//! This is the GPUI shell's replacement for `tauri-plugin-updater` + `tauri-plugin-process`, and it
//! keeps the contract those two established:
//!
//! * The endpoint and public key are the ones `crates/mirk-desktop/tauri.conf.json` carries
//!   (`plugins.updater.endpoints[0]` and `plugins.updater.pubkey`), and the manifest is the
//!   `latest.json` that `.github/workflows/release-manifest.yml` publishes through
//!   `scripts/updater-manifest.sh`.
//! * The manifest's `signature` is a minisign signature, base64-encoded once more on top of the `.sig`
//!   file text, over the artifact's BLAKE2b-512 prehash (the Tauri CLI signs with minisign's prehashed
//!   mode; `minisign-verify`'s `verify(..., true)` also accepts the legacy raw mode, exactly as
//!   `tauri-plugin-updater` 2.14.1 does). The verifier is `minisign-verify` 0.3.0, the same crate and
//!   version the Tauri plugin used, so the accepted format cannot drift.
//! * A download that fails signature verification is discarded before anything is written to the
//!   install target. The refusal carries the catalogue's `update-rejected` sentence.
//!
//! Install support is deliberately honest per bundle kind:
//!
//! * **AppImage** (`$APPIMAGE` names the running file): the verified payload must be an ELF
//!   executable; it is written to a temporary file beside the AppImage, given the old file's mode and
//!   atomically renamed over it. Relaunch starts that path.
//! * **deb / rpm** (the executable is owned by `dpkg` or `rpm`): the verified package must carry the
//!   matching package magic; it is installed with `dpkg -i` / `rpm -U` through `pkexec`, the
//!   zenity/kdialog password prompt plus `sudo -S`, or terminal `sudo`, in that order — the same
//!   attempt chain the Tauri plugin used. Relaunch starts the executable's path again.
//! * **Unmanaged / development build** (anything else, including non-Linux targets): a check still
//!   reports what GitHub announces, but an install is refused before downloading anything, with the
//!   `update-write` sentence, because there is no installed package to replace in place.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine;
use mirk_ui_model::update::{percent_of, UpdateOffer, UpdateState};
use minisign_verify::{PublicKey, Signature};

/// The update manifest endpoint, copied from `crates/mirk-desktop/tauri.conf.json`.
pub const ENDPOINT: &str =
    "https://github.com/TomasCuevas/mirk/releases/latest/download/latest.json";

/// The minisign public key, copied from `crates/mirk-desktop/tauri.conf.json`
/// (`plugins.updater.pubkey`): base64 of the two-line minisign `.pub` file.
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEIyMEFBRjZERjgxQ0M1MEYKUldRUHhSejRiYThLc243cUU5WnRNbGdjODFlcmM0VUlXeGRZYTVJOStzaTJ0UkIybkdyWTJrbE8K";

/// The largest artifact the shell will buffer in memory while verifying it (AppImages are ~90 MB).
const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

/// A fresh temporary name's counter, so two downloads in one process never share a path.
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// How the running copy would replace itself, decided from the environment and its executable path.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InstallFlavor {
    /// The running copy is an AppImage (`$APPIMAGE` points at the file).
    AppImage,
    /// The running executable belongs to a Debian package.
    Deb,
    /// The running executable belongs to an RPM package.
    Rpm,
    /// A development build or another unmanaged layout; an install is refused.
    Unmanaged,
}

impl InstallFlavor {
    /// The manifest key suffix Tauri used (`linux-x86_64-{suffix}`), or `None` for the generic key.
    fn key_suffix(self) -> Option<&'static str> {
        match self {
            InstallFlavor::AppImage => Some("appimage"),
            InstallFlavor::Deb => Some("deb"),
            InstallFlavor::Rpm => Some("rpm"),
            InstallFlavor::Unmanaged => None,
        }
    }
}

/// A version the manifest offered, with what installing it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedUpdate {
    /// The words the screen shows: version and release notes.
    pub offer: UpdateOffer,
    /// The artifact URL the manifest points at.
    pub url: String,
    /// The base64-wrapped minisign signature the manifest carries.
    pub signature: String,
    /// The bundle flavor the manifest entry was selected for.
    pub flavor: InstallFlavor,
}

/// A failed check or install: the backend's raw words for the log and the catalogue code to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateFailure {
    /// The technical detail, never rendered directly.
    pub reason: String,
    /// The catalogue code (`update-offline`, `update-refused`, `update-rejected`, `update-write`).
    pub code: &'static str,
}

impl UpdateFailure {
    /// A failure with its catalogue code and raw reason.
    pub fn new(code: &'static str, reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            code,
        }
    }
}

impl fmt::Display for UpdateFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.reason)
    }
}

/// Why a transfer failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// The network could not be reached (connection, DNS, TLS, timeout).
    Offline(String),
    /// The server answered with a non-success HTTP status.
    Http(u16),
    /// Any other transport failure (bad URL, malformed response).
    Invalid(String),
}

/// The one HTTP capability the updater needs: fetch a URL's bytes, reporting progress chunks.
pub trait Transport {
    /// Fetches `url`; `on_chunk` receives bytes received so far and the announced total, if any.
    fn get(
        &self,
        url: &str,
        on_chunk: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, TransportError>;
}

/// The production transport: `ureq` over rustls, synchronous and with no async runtime.
pub struct HttpTransport {
    /// A pooled agent with bounded connect and read timeouts.
    agent: ureq::Agent,
}

impl HttpTransport {
    /// Builds the agent with timeouts that fail offline checks promptly without cutting a download.
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .timeout_per_read(Some(Duration::from_secs(60)))
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

/// Maps a `ureq` error to the updater's own offline / HTTP / invalid split.
fn map_ureq(url: &str, error: ureq::Error) -> TransportError {
    match error {
        ureq::Error::StatusCode(status) => TransportError::Http(status),
        ureq::Error::Timeout(_)
        | ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::Tls(_)
        | ureq::Error::Io(_)
        | ureq::Error::Rustls(_) => TransportError::Offline(format!("{url}: {error}")),
        other => TransportError::Invalid(format!("{url}: {other}")),
    }
}

impl Transport for HttpTransport {
    fn get(
        &self,
        url: &str,
        on_chunk: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, TransportError> {
        let mut response = self
            .agent
            .get(url)
            .header("Accept", "application/json, application/octet-stream")
            .call()
            .map_err(|error| map_ureq(url, error))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(TransportError::Http(status));
        }
        let total = response.body().content_length();
        let mut reader = response
            .body_mut()
            .with_config()
            .limit(MAX_DOWNLOAD_BYTES)
            .reader();
        let mut data = Vec::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    data.extend_from_slice(&buffer[..read]);
                    on_chunk(data.len() as u64, total);
                }
                Err(error) => {
                    return Err(TransportError::Offline(format!(
                        "reading {url} failed: {error}"
                    )));
                }
            }
        }
        Ok(data)
    }
}

/// The `latest.json` manifest's shape: version, optional notes and the platform table.
#[derive(serde::Deserialize)]
struct Manifest {
    /// The announced version, with or without a leading `v`.
    version: String,
    /// The release body; empty or missing becomes `None`.
    #[serde(default)]
    notes: Option<String>,
    /// Platform key (`linux-x86_64-deb`, `linux-x86_64`, ...) to artifact + signature.
    #[serde(default)]
    platforms: BTreeMap<String, PlatformEntry>,
}

/// One artifact in the manifest's platform table, the shape `scripts/updater-manifest.sh` writes.
#[derive(serde::Deserialize)]
struct PlatformEntry {
    /// The public download URL.
    url: String,
    /// The base64-wrapped minisign signature.
    signature: String,
}

/// The `{os}-{arch}` target prefix Tauri and the release manifest use.
fn target_base() -> Option<String> {
    let os = if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "x86") {
        "i686"
    } else if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "arm") {
        "armv7"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "riscv64") {
        "riscv64"
    } else {
        return None;
    };
    Some(format!("{os}-{arch}"))
}

/// The manifest entry for this build's flavor, falling back to the generic `{os}-{arch}` key.
fn platform_entry<'a>(manifest: &'a Manifest, flavor: InstallFlavor) -> Option<&'a PlatformEntry> {
    let base = target_base()?;
    if let Some(suffix) = flavor.key_suffix() {
        if let Some(entry) = manifest.platforms.get(&format!("{base}-{suffix}")) {
            return Some(entry);
        }
    }
    manifest.platforms.get(&base)
}

/// One semantic version, enough to reproduce the Tauri updater's "strictly newer" rule.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Version {
    /// Major number.
    major: u64,
    /// Minor number.
    minor: u64,
    /// Patch number.
    patch: u64,
    /// Pre-release identifiers (empty for a release).
    pre: Vec<String>,
}

/// Parses `major.minor.patch[-pre][+build]`, ignoring a leading `v` as Tauri's parser did.
fn parse_version(text: &str) -> Option<Version> {
    let text = text.trim().trim_start_matches('v');
    let without_build = text.split('+').next()?;
    let (core, pre_text) = match without_build.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre_text {
        Some("") => return None,
        Some(pre) => pre.split('.').map(str::to_string).collect(),
        None => Vec::new(),
    };
    Some(Version {
        major,
        minor,
        patch,
        pre,
    })
}

/// SemVer precedence for two parsed versions.
fn compare_versions(left: &Version, right: &Version) -> std::cmp::Ordering {
    (left.major, left.minor, left.patch)
        .cmp(&(right.major, right.minor, right.patch))
        .then_with(|| compare_prerelease(&left.pre, &right.pre))
}

/// Pre-release precedence: a release beats any pre-release; identifiers compare numerically when both
/// are numeric, numeric before alphanumeric, otherwise lexically, with the shorter list lower.
fn compare_prerelease(left: &[String], right: &[String]) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if left.is_empty() && right.is_empty() {
        return Ordering::Equal;
    }
    if left.is_empty() {
        return Ordering::Greater;
    }
    if right.is_empty() {
        return Ordering::Less;
    }
    for (a, b) in left.iter().zip(right.iter()) {
        let a_num = a.parse::<u64>().ok();
        let b_num = b.parse::<u64>().ok();
        let ordering = match (a_num, b_num) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => a.cmp(b),
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    left.len().cmp(&right.len())
}

/// Turns a transport failure into the failure the update state can show.
fn transport_failure(error: TransportError, what: &str) -> UpdateFailure {
    match error {
        TransportError::Offline(reason) => {
            UpdateFailure::new("update-offline", format!("{what}: {reason}"))
        }
        TransportError::Http(status) => {
            UpdateFailure::new("update-refused", format!("{what}: HTTP {status}"))
        }
        TransportError::Invalid(reason) => {
            UpdateFailure::new("update-refused", format!("{what}: {reason}"))
        }
    }
}

/// Decodes base64 into a UTF-8 string; the pubkey and signature fields wrap text.
fn decode_base64_text(encoded: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .map_err(|error| format!("base64 decode failed: {error}"))?;
    String::from_utf8(bytes).map_err(|error| format!("the decoded value is not UTF-8: {error}"))
}

/// Verifies a Tauri-format minisign signature over `data` against a base64-wrapped `.pub` key.
///
/// Mirrors `tauri-plugin-updater`'s `verify_signature`: decode the outer base64 of both fields, decode
/// the minisign public key and signature, then verify with `allow_legacy = true` (prehashed
/// BLAKE2b-512 signatures are the Tauri CLI's default; legacy raw signatures are still accepted).
pub fn verify_signature(data: &[u8], signature_b64: &str, pubkey_b64: &str) -> Result<(), String> {
    let public_key_text = decode_base64_text(pubkey_b64)?;
    let public_key = PublicKey::decode(&public_key_text)
        .map_err(|error| format!("the update public key is invalid: {error}"))?;
    let signature_text = decode_base64_text(signature_b64)?;
    let signature = Signature::decode(&signature_text)
        .map_err(|error| format!("the update signature is invalid: {error}"))?;
    public_key
        .verify(data, &signature, true)
        .map_err(|error| format!("the update signature did not verify: {error}"))
}

/// Asks the manifest for a newer version.
///
/// A manifest at or below `current_version` is `Ok(None)`. Any failure carries the catalogue code the
/// screen renders: transport failures as `update-offline`, HTTP or unusable manifests as
/// `update-refused`.
pub fn check(
    current_version: &str,
    endpoint: &str,
    flavor: InstallFlavor,
    transport: &dyn Transport,
) -> Result<Option<OfferedUpdate>, UpdateFailure> {
    let mut ignore = |_: u64, _: Option<u64>| {};
    let bytes = transport
        .get(endpoint, &mut ignore)
        .map_err(|error| transport_failure(error, "the update manifest"))?;
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|error| {
        UpdateFailure::new(
            "update-refused",
            format!("the update manifest is not valid JSON: {error}"),
        )
    })?;
    let announced = parse_version(&manifest.version).ok_or_else(|| {
        UpdateFailure::new(
            "update-refused",
            format!("the manifest announced an unusable version `{}`", manifest.version),
        )
    })?;
    let current = parse_version(current_version).ok_or_else(|| {
        UpdateFailure::new(
            "update-refused",
            format!("this build's version `{current_version}` is not semantic"),
        )
    })?;
    if compare_versions(&announced, &current) != std::cmp::Ordering::Greater {
        return Ok(None);
    }
    let entry = platform_entry(&manifest, flavor).ok_or_else(|| {
        UpdateFailure::new(
            "update-refused",
            format!("the update manifest has no entry for this build ({flavor:?})"),
        )
    })?;
    let notes = manifest
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|notes| !notes.is_empty())
        .map(str::to_string);
    let version = manifest
        .version
        .trim()
        .trim_start_matches('v')
        .to_string();
    Ok(Some(OfferedUpdate {
        offer: UpdateOffer { version, notes },
        url: entry.url.clone(),
        signature: entry.signature.clone(),
        flavor,
    }))
}

/// Downloads the offered artifact, reports the downloaded share, then verifies its signature.
///
/// The bytes are held in memory and only returned after the signature verifies; a refused download
/// never reaches the filesystem.
pub fn download_and_verify(
    update: &OfferedUpdate,
    pubkey: &str,
    transport: &dyn Transport,
    progress: &mut dyn FnMut(Option<u32>),
) -> Result<Vec<u8>, UpdateFailure> {
    let bytes = transport
        .get(&update.url, &mut |downloaded, total| {
            progress(percent_of(downloaded as f64, total.map(|value| value as f64)));
        })
        .map_err(|error| transport_failure(error, "the update download"))?;
    verify_signature(&bytes, &update.signature, pubkey).map_err(|reason| {
        UpdateFailure::new(
            "update-rejected",
            format!("the update failed signature verification: {reason}"),
        )
    })?;
    Ok(bytes)
}

/// Installs an update from the manifest: verify the download, then apply it for `flavor`.
///
/// Refuses an unmanaged build and a missing install target before any network call. A bad signature
/// is refused before `install_payload` can touch the install target.
pub fn install_update(
    update: &OfferedUpdate,
    pubkey: &str,
    flavor: InstallFlavor,
    appimage: Option<&Path>,
    current_exe: Option<&Path>,
    transport: &dyn Transport,
    progress: &mut dyn FnMut(Option<u32>),
) -> Result<PathBuf, UpdateFailure> {
    match flavor {
        InstallFlavor::Unmanaged => {
            return Err(UpdateFailure::new(
                "update-write",
                "this build is not running from an AppImage or a deb/rpm package; install the new version manually",
            ));
        }
        InstallFlavor::AppImage => {
            if appimage.is_none() {
                return Err(UpdateFailure::new(
                    "update-write",
                    "the running AppImage path is not known",
                ));
            }
        }
        InstallFlavor::Deb | InstallFlavor::Rpm => {
            if current_exe.is_none() {
                return Err(UpdateFailure::new(
                    "update-write",
                    "the running executable path is not known",
                ));
            }
        }
    }
    let bytes = download_and_verify(update, pubkey, transport, progress)?;
    install_payload(flavor, &bytes, appimage, current_exe)
}

/// Applies verified payload bytes for one install flavor.
///
/// * AppImage: validates the ELF header, writes a sibling temporary file with the old mode, and
///   atomically renames it over the AppImage. Any failure removes the temporary file and leaves the
///   old AppImage untouched.
/// * Deb/Rpm: validates the package magic, writes a temporary package, runs the matching package
///   installer with privilege escalation, and removes the temporary package afterwards.
/// * Anything else: refused with `update-write`.
///
/// Returns the executable path relaunch must start.
pub fn install_payload(
    flavor: InstallFlavor,
    bytes: &[u8],
    appimage: Option<&Path>,
    current_exe: Option<&Path>,
) -> Result<PathBuf, UpdateFailure> {
    match flavor {
        InstallFlavor::AppImage => {
            let target = appimage.ok_or_else(|| {
                UpdateFailure::new("update-write", "the running AppImage path is not known")
            })?;
            if !bytes.starts_with(b"\x7fELF") {
                return Err(UpdateFailure::new(
                    "update-rejected",
                    "the downloaded AppImage is not an ELF executable",
                ));
            }
            replace_appimage(target, bytes)?;
            Ok(target.to_path_buf())
        }
        InstallFlavor::Deb => {
            let executable = current_exe.ok_or_else(|| {
                UpdateFailure::new("update-write", "the running executable path is not known")
            })?;
            if !is_deb(bytes) {
                return Err(UpdateFailure::new(
                    "update-rejected",
                    "the downloaded Debian package has no deb archive header",
                ));
            }
            install_package(PackageKind::Deb, bytes, executable)
        }
        InstallFlavor::Rpm => {
            let executable = current_exe.ok_or_else(|| {
                UpdateFailure::new("update-write", "the running executable path is not known")
            })?;
            if !is_rpm(bytes) {
                return Err(UpdateFailure::new(
                    "update-rejected",
                    "the downloaded RPM package has no RPM header",
                ));
            }
            install_package(PackageKind::Rpm, bytes, executable)
        }
        InstallFlavor::Unmanaged => Err(UpdateFailure::new(
            "update-write",
            "this build is not running from an AppImage or a deb/rpm package; install the new version manually",
        )),
    }
}

/// Whether `bytes` starts with the ar header plus `debian-binary`, the same check Tauri's `infer` did.
fn is_deb(bytes: &[u8]) -> bool {
    bytes.len() > 20 && &bytes[..21] == b"!<arch>\ndebian-binary"
}

/// Whether `bytes` starts with the RPM lead magic.
fn is_rpm(bytes: &[u8]) -> bool {
    bytes.len() > 96 && &bytes[..4] == [0xED, 0xAB, 0xEE, 0xDB]
}

/// Replaces the running AppImage atomically with `bytes`, preserving its permissions.
fn replace_appimage(target: &Path, bytes: &[u8]) -> Result<(), UpdateFailure> {
    let metadata = fs::metadata(target).map_err(|error| {
        UpdateFailure::new(
            "update-write",
            format!("the AppImage {} could not be read: {error}", target.display()),
        )
    })?;
    let parent = target.parent().ok_or_else(|| {
        UpdateFailure::new(
            "update-write",
            format!("the AppImage {} has no parent directory", target.display()),
        )
    })?;
    let temp = unique_temp_path(parent, "tmp", ".mirk-update");
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()?;
            fs::set_permissions(&temp, metadata.permissions())?;
            Ok(())
        });
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(UpdateFailure::new(
            "update-write",
            format!("the new AppImage could not be written: {error}"),
        ));
    }
    if let Err(error) = fs::rename(&temp, target) {
        let _ = fs::remove_file(&temp);
        return Err(UpdateFailure::new(
            "update-write",
            format!("the new AppImage could not be moved into place: {error}"),
        ));
    }
    Ok(())
}

/// A path in `directory` no concurrent run or test shares, created on demand.
fn unique_temp_path(directory: &Path, extension: &str, prefix: &str) -> PathBuf {
    let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    directory.join(format!(
        "{prefix}-{}-{serial}.{extension}",
        std::process::id()
    ))
}

/// Which package installer a verified package runs through.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PackageKind {
    /// `dpkg -i`.
    Deb,
    /// `rpm -U`.
    Rpm,
}

impl PackageKind {
    /// The package manager binary and its install flag.
    fn command(self) -> (&'static str, &'static str) {
        match self {
            PackageKind::Deb => ("dpkg", "-i"),
            PackageKind::Rpm => ("rpm", "-U"),
        }
    }

    /// The temporary file's extension.
    fn extension(self) -> &'static str {
        match self {
            PackageKind::Deb => "deb",
            PackageKind::Rpm => "rpm",
        }
    }
}

/// Writes the verified package to a temporary file, installs it, and removes the temporary file.
fn install_package(
    kind: PackageKind,
    bytes: &[u8],
    executable: &Path,
) -> Result<PathBuf, UpdateFailure> {
    let temp = unique_temp_path(&std::env::temp_dir(), kind.extension(), "mirk-update");
    if let Err(error) = fs::write(&temp, bytes) {
        let _ = fs::remove_file(&temp);
        return Err(UpdateFailure::new(
            "update-write",
            format!("the update package could not be written: {error}"),
        ));
    }
    let outcome = run_package_installer(kind, &temp);
    let _ = fs::remove_file(&temp);
    outcome?;
    Ok(executable.to_path_buf())
}

/// Runs the package manager with privilege escalation, mirroring Tauri's attempt chain.
///
/// 1. `pkexec` (the desktop's graphical polkit prompt).
/// 2. `zenity`/`kdialog` password prompt + `sudo -S`.
/// 3. plain `sudo` in the inherited terminal.
fn run_package_installer(kind: PackageKind, package: &Path) -> Result<(), UpdateFailure> {
    let (program, flag) = kind.command();

    // 1. pkexec
    if let Ok(status) = Command::new("pkexec")
        .arg(program)
        .arg(flag)
        .arg(package)
        .stdin(Stdio::null())
        .status()
    {
        if status.success() {
            return Ok(());
        }
    }

    // 2. zenity/kdialog password + sudo -S
    if let Some(password) = graphical_password() {
        let spawned = Command::new("sudo")
            .arg("-S")
            .arg(program)
            .arg(flag)
            .arg(package)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = spawned {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = writeln!(stdin, "{password}");
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return Ok(());
                }
            }
        }
    }

    // 3. terminal sudo
    match Command::new("sudo")
        .arg(program)
        .arg(flag)
        .arg(package)
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(UpdateFailure::new(
            "update-write",
            format!("{program} {flag} exited with {status}"),
        )),
        Err(error) => Err(UpdateFailure::new(
            "update-write",
            format!("{program} {flag} could not be started: {error}"),
        )),
    }
}

/// Reads a password from zenity or kdialog for the `sudo -S` fallback; `None` when cancelled/absent.
fn graphical_password() -> Option<String> {
    let prompts: [(&str, &[&str]); 2] = [
        (
            "zenity",
            &[
                "--password",
                "--title=Authentication Required",
                "--text=Enter your password to install the update:",
            ],
        ),
        (
            "kdialog",
            &["--password", "Enter your password to install the update:"],
        ),
    ];
    for (program, args) in prompts {
        if let Ok(output) = Command::new(program).args(args).output() {
            if output.status.success() {
                let password = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !password.is_empty() {
                    return Some(password);
                }
            }
        }
    }
    None
}

/// Turns a failure into the screen's `Failed` state, carrying the catalogue code.
pub fn failure_state(failure: UpdateFailure) -> UpdateState {
    UpdateState::Failed {
        reason: failure.reason,
        reason_code: Some(failure.code.to_string()),
    }
}

/// The AppImage path exported by the AppImage runtime, when it names an existing file.
fn appimage_path() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let value = std::env::var_os("APPIMAGE")?;
        if value.is_empty() {
            return None;
        }
        let path = PathBuf::from(value);
        if path.is_file() {
            Some(path)
        } else {
            None
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Whether `program` owns `executable` in its package database (silent and non-fatal).
fn package_manager_owns(program: &str, flag: &str, executable: &Path) -> bool {
    Command::new(program)
        .arg(flag)
        .arg(executable)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// How this running copy is installed, from `$APPIMAGE` or the package database owning the executable.
pub fn detect_flavor() -> InstallFlavor {
    #[cfg(target_os = "linux")]
    {
        if appimage_path().is_some() {
            return InstallFlavor::AppImage;
        }
        if let Ok(executable) = std::env::current_exe() {
            if package_manager_owns("dpkg", "-S", &executable) {
                return InstallFlavor::Deb;
            }
            if package_manager_owns("rpm", "-qf", &executable) {
                return InstallFlavor::Rpm;
            }
        }
    }
    InstallFlavor::Unmanaged
}

/// The production check: this build's version, the configured endpoint and key, the runtime flavor.
pub fn check_current() -> Result<Option<OfferedUpdate>, UpdateFailure> {
    let transport = HttpTransport::new();
    check(
        env!("CARGO_PKG_VERSION"),
        ENDPOINT,
        detect_flavor(),
        &transport,
    )
}

/// The production install: detects the runtime flavor and paths, then installs through `ureq`.
pub fn install_current(
    update: &OfferedUpdate,
    progress: &mut dyn FnMut(Option<u32>),
) -> Result<PathBuf, UpdateFailure> {
    let flavor = detect_flavor();
    let appimage = appimage_path();
    let executable = std::env::current_exe().ok();
    let transport = HttpTransport::new();
    install_update(
        update,
        PUBLIC_KEY,
        flavor,
        appimage.as_deref(),
        executable.as_deref(),
        &transport,
        progress,
    )
}

/// Starts the installed copy with the same arguments; the caller quits the old process.
pub fn relaunch(executable: &Path) -> Result<(), UpdateFailure> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    Command::new(executable)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|error| {
            UpdateFailure::new(
                "update-write",
                format!(
                    "the updated application {} could not be started: {error}",
                    executable.display()
                ),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::{Locale, Translate};
    use mirk_ui_model::update::{checked, update_line};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The test keypair's public half, base64 of the whole minisign `.pub` file, as
    /// `tauri.conf.json` stores its key.
    const TEST_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IE1SS1RFU1QxClJXUk5Va3RVUlZOVU1Ub0E4bVY0RDhZb1ZnL0VOWE55eGNOQ3VhR2ZsZXRDem5ubVNsaTF3NVlzCg==";
    /// The manifest's `signature` field: base64 of the minisign `.sig` file over [`TEST_ARTIFACT`].
    const TEST_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUlVSTlVrdFVSVk5VTVhXcVFDb2VOZnh1clMyazJSVTNvcGxVZjFRVmZyTG5yRFQwQVRITmwyRVIvUFNzeFBTM0w5VktuUUdmSmhadURuMUxvK2R6dEpzTHdYNjQ3ejVFQ2drPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzAwMDAwMDAwCWZpbGU6bWlyay10ZXN0LkFwcEltYWdlCXZlcnNpb246MC40LjAKQm9oeUhiTE5JTERsRlRmRDk0Y0hValhQbUNydEZ5VHFzOUVSa3BzUE0yakFsNmZ3Vk9ERzloMXBCZEZZd1NDdDRJYmFFZHBPcVNRRGFxbm1HRFBEQlE9PQo=";
    /// The bytes the test signature covers: a valid ELF header and a marker payload.
    const TEST_ARTIFACT: &[u8] = b"\x7fELF\x02\x01\x01\x00mirk updater test payload";
    const MANIFEST_URL: &str = "https://example.invalid/latest.json";
    const ARTIFACT_URL: &str = "https://example.invalid/mirk-test.AppImage";

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "mirk-ui-updater-{label}-{}-{serial}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create the scratch directory");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct FakeTransport {
        manifest: Vec<u8>,
        artifact: Vec<u8>,
        fail_manifest: Option<TransportError>,
        calls: Cell<usize>,
    }

    impl FakeTransport {
        fn serving(manifest: &[u8], artifact: &[u8]) -> Self {
            Self {
                manifest: manifest.to_vec(),
                artifact: artifact.to_vec(),
                fail_manifest: None,
                calls: Cell::new(0),
            }
        }

        fn offline() -> Self {
            Self {
                manifest: Vec::new(),
                artifact: Vec::new(),
                fail_manifest: Some(TransportError::Offline("no route to host".to_string())),
                calls: Cell::new(0),
            }
        }
    }

    impl Transport for FakeTransport {
        fn get(
            &self,
            url: &str,
            on_chunk: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<Vec<u8>, TransportError> {
            self.calls.set(self.calls.get() + 1);
            if url == MANIFEST_URL {
                if let Some(error) = &self.fail_manifest {
                    return Err(error.clone());
                }
                return Ok(self.manifest.clone());
            }
            if url == ARTIFACT_URL {
                let total = self.artifact.len() as u64;
                let split = self.artifact.len() / 2;
                on_chunk(split as u64, Some(total));
                on_chunk(total, Some(total));
                return Ok(self.artifact.clone());
            }
            Err(TransportError::Http(404))
        }
    }

    fn manifest_bytes(version: &str, notes: &str, platform_key: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": version,
            "notes": notes,
            "pub_date": "2026-01-01T00:00:00Z",
            "platforms": {
                platform_key: {
                    "url": ARTIFACT_URL,
                    "signature": TEST_SIGNATURE,
                }
            }
        }))
        .expect("encode the fixture manifest")
    }

    fn english_line(state: &UpdateState) -> String {
        let t: Translate = Locale::En.translate();
        update_line(state, &t)
    }

    #[test]
    fn a_valid_signature_offers_the_newer_version_and_installs_it_into_the_appimage() {
        let dir = TempDir::new("install");
        let target = dir.path().join("mirk.AppImage");
        fs::write(&target, b"old appimage bytes").expect("write the old appimage");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755))
                .expect("set the old appimage mode");
        }

        let transport = FakeTransport::serving(
            &manifest_bytes("0.4.0", "Faster covers.", "linux-x86_64-appimage"),
            TEST_ARTIFACT,
        );
        let offered = check(
            "0.3.0",
            MANIFEST_URL,
            InstallFlavor::AppImage,
            &transport,
        )
        .expect("the check answers")
        .expect("a newer version is offered");
        assert_eq!(offered.offer.version, "0.4.0");
        assert_eq!(offered.offer.notes.as_deref(), Some("Faster covers."));

        let mut percents = Vec::new();
        let mut progress = |percent: Option<u32>| percents.push(percent);
        let relaunch = install_update(
            &offered,
            TEST_PUBKEY,
            InstallFlavor::AppImage,
            Some(&target),
            None,
            &transport,
            &mut progress,
        )
        .expect("the validly signed update installs");

        assert_eq!(relaunch, target);
        assert_eq!(
            fs::read(&target).expect("read the installed appimage"),
            TEST_ARTIFACT
        );
        let split = (TEST_ARTIFACT.len() / 2) as f64;
        let total = TEST_ARTIFACT.len() as f64;
        assert_eq!(
            percents,
            vec![
                Some((split / total * 100.0).floor() as u32),
                Some(100)
            ]
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&target)
                .expect("stat the installed appimage")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o755, "the executable mode survives the replacement");
        }
        // No temporary copy is left beside the replaced file.
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .expect("list the scratch directory")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name() != "mirk.AppImage")
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn a_bad_signature_is_refused_with_the_rejecting_sentence_and_installs_nothing() {
        let dir = TempDir::new("bad-signature");
        let target = dir.path().join("mirk.AppImage");
        fs::write(&target, b"old appimage bytes").expect("write the old appimage");

        let manifest = manifest_bytes("0.4.0", "", "linux-x86_64-appimage");
        let transport = FakeTransport::serving(&manifest, b"\x7fELFtampered payload");
        let offered = check(
            "0.3.0",
            MANIFEST_URL,
            InstallFlavor::AppImage,
            &transport,
        )
        .expect("the check answers")
        .expect("a newer version is offered");

        let failure = install_update(
            &offered,
            TEST_PUBKEY,
            InstallFlavor::AppImage,
            Some(&target),
            None,
            &transport,
            &mut |_| {},
        )
        .expect_err("a tampered download is refused");
        assert_eq!(failure.code, "update-rejected");
        assert_eq!(
            fs::read(&target).expect("read the untouched appimage"),
            b"old appimage bytes"
        );
        let t = Locale::En.translate();
        assert_eq!(
            english_line(&failure_state(failure)),
            t.with(
                "settings.update.failed",
                &[("reason", &t.get("error.update-rejected"))]
            )
        );
        assert!(dir.path().join("mirk.AppImage").exists());
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .expect("list the scratch directory")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name() != "mirk.AppImage")
            .collect();
        assert!(
            leftovers.is_empty(),
            "the refused download is discarded: {leftovers:?}"
        );
    }

    #[test]
    fn an_offline_check_says_there_is_no_connection() {
        let transport = FakeTransport::offline();
        let failure = check(
            "0.3.0",
            MANIFEST_URL,
            InstallFlavor::AppImage,
            &transport,
        )
        .expect_err("an offline check fails");
        assert_eq!(failure.code, "update-offline");
        let t = Locale::En.translate();
        assert_eq!(
            english_line(&failure_state(failure)),
            t.with(
                "settings.update.failed",
                &[("reason", &t.get("error.update-offline"))]
            )
        );
    }

    #[test]
    fn the_running_version_is_never_offered_to_itself_and_empty_notes_stay_absent() {
        let transport = FakeTransport::serving(
            &manifest_bytes("0.3.0", "", "linux-x86_64-appimage"),
            TEST_ARTIFACT,
        );
        assert_eq!(
            check(
                "0.3.0",
                MANIFEST_URL,
                InstallFlavor::AppImage,
                &transport,
            ),
            Ok(None)
        );
        assert_eq!(
            checked(None),
            UpdateState::Current,
            "same version reads as up to date"
        );

        let newer = FakeTransport::serving(
            &manifest_bytes("0.4.0", "", "linux-x86_64-appimage"),
            TEST_ARTIFACT,
        );
        let offered = check(
            "0.3.0",
            MANIFEST_URL,
            InstallFlavor::AppImage,
            &newer,
        )
        .expect("the check answers")
        .expect("a newer version is offered");
        assert_eq!(offered.offer.notes, None);
    }

    #[test]
    fn the_manifest_entry_follows_the_bundle_flavor_with_the_generic_key_as_fallback() {
        let manifest = serde_json::to_vec(&serde_json::json!({
            "version": "0.4.0",
            "notes": "",
            "platforms": {
                "linux-x86_64-appimage": {"url": "https://example.invalid/app.AppImage", "signature": TEST_SIGNATURE},
                "linux-x86_64-deb": {"url": "https://example.invalid/app.deb", "signature": TEST_SIGNATURE}
            }
        }))
        .expect("encode the fixture manifest");

        let transport = FakeTransport::serving(&manifest, TEST_ARTIFACT);
        let deb = check(
            "0.3.0",
            MANIFEST_URL,
            InstallFlavor::Deb,
            &transport,
        )
        .expect("the check answers")
        .expect("a deb install is offered");
        assert_eq!(deb.url, "https://example.invalid/app.deb");
        assert_eq!(deb.flavor, InstallFlavor::Deb);

        let fallback = FakeTransport::serving(
            &manifest_bytes("0.4.0", "", "linux-x86_64"),
            TEST_ARTIFACT,
        );
        let offered = check(
            "0.3.0",
            MANIFEST_URL,
            InstallFlavor::Rpm,
            &fallback,
        )
        .expect("the check answers")
        .expect("the generic key answers a missing flavor");
        assert_eq!(offered.url, ARTIFACT_URL);
        assert_eq!(offered.flavor, InstallFlavor::Rpm);
    }

    #[test]
    fn an_unmanaged_development_build_refuses_to_install_without_downloading() {
        let offered = OfferedUpdate {
            offer: UpdateOffer {
                version: "0.4.0".to_string(),
                notes: None,
            },
            url: ARTIFACT_URL.to_string(),
            signature: TEST_SIGNATURE.to_string(),
            flavor: InstallFlavor::Unmanaged,
        };
        let transport = FakeTransport::serving(
            &manifest_bytes("0.4.0", "", "linux-x86_64"),
            TEST_ARTIFACT,
        );

        let failure = install_update(
            &offered,
            TEST_PUBKEY,
            InstallFlavor::Unmanaged,
            None,
            None,
            &transport,
            &mut |_| {},
        )
        .expect_err("a development build is not installed in place");
        assert_eq!(failure.code, "update-write");
        assert_eq!(transport.calls.get(), 0, "nothing was downloaded");
        let t = Locale::En.translate();
        assert_eq!(
            english_line(&failure_state(failure)),
            t.with(
                "settings.update.failed",
                &[("reason", &t.get("error.update-write"))]
            )
        );
    }

    #[test]
    fn an_appimage_payload_that_is_not_an_elf_is_rejected_and_leaves_the_target_alone() {
        let dir = TempDir::new("not-elf");
        let target = dir.path().join("mirk.AppImage");
        fs::write(&target, b"old appimage bytes").expect("write the old appimage");

        let failure =
            install_payload(InstallFlavor::AppImage, b"not an elf", Some(&target), None)
                .expect_err("a non-ELF payload is refused");
        assert_eq!(failure.code, "update-rejected");
        assert_eq!(
            fs::read(&target).expect("read the untouched appimage"),
            b"old appimage bytes"
        );
    }

    #[test]
    fn an_appimage_replacement_that_cannot_be_written_is_a_write_failure() {
        let dir = TempDir::new("write-failure");
        let missing = dir.path().join("missing").join("mirk.AppImage");
        let failure = install_payload(
            InstallFlavor::AppImage,
            TEST_ARTIFACT,
            Some(&missing),
            None,
        )
        .expect_err("a missing target directory fails the write");
        assert_eq!(failure.code, "update-write");
        assert!(!missing.exists());
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .expect("list the scratch directory")
            .filter_map(Result::ok)
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn semantic_versions_order_numerically_and_release_beats_prerelease() {
        let newer = |a: &str, b: &str| {
            compare_versions(&parse_version(a).unwrap(), &parse_version(b).unwrap())
                == std::cmp::Ordering::Greater
        };
        assert!(newer("0.10.0", "0.9.0"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(newer("v0.4.0", "0.3.0"));
        assert!(newer("0.4.0", "0.4.0-rc.1"));
        assert!(!newer("0.4.0-rc.2", "0.4.0-rc.10"));
        assert!(newer("0.4.0-rc.10", "0.4.0-rc.2"));
        assert_eq!(parse_version("not-a-version"), None);
    }
}
