//! Where a packaged build keeps the pdfium native library (T13, S5).
//!
//! The packages this repository builds put the executable at `usr/bin/mirk-ui` and the bundled
//! library at `usr/lib/Mirk/pdfium/` — the same resource layout the Tauri bundle used (L6 of
//! `odd/tasks/ci-and-release.md`). A deb/rpm install and an AppImage mount therefore differ only in
//! their prefix, which is the parent of `usr`, so the executable's own path is enough to find the
//! bundled directory without a window handle or a packaging API.

use std::path::{Path, PathBuf};

/// The directory a packaged build keeps pdfium in, relative to the `usr` prefix of the executable.
const PACKAGED_PDFIUM_FROM_PREFIX: &[&str] = &["lib", "Mirk", "pdfium"];

/// The bundled pdfium directory that belongs to `executable`, when it exists.
///
/// `executable` lives at `<prefix>/usr/bin/mirk-ui` for an installed deb/rpm package and inside an
/// AppImage mount alike, so `<prefix>/usr/lib/Mirk/pdfium` is the one candidate. A development build
/// at `<repo>/target/debug/mirk-ui` has no such directory and returns `None`, leaving the resolver on
/// the `vendor/pdfium/lib` chain.
pub fn packaged_pdfium_candidate(executable: &Path) -> Option<PathBuf> {
    let usr = executable.parent()?.parent()?;
    let mut candidate = usr.to_path_buf();
    for segment in PACKAGED_PDFIUM_FROM_PREFIX {
        candidate.push(segment);
    }
    candidate.is_dir().then_some(candidate)
}

/// Records the packaged pdfium directory, when this build has one, for every later binding.
pub fn register_packaged_pdfium() {
    let packaged = std::env::current_exe()
        .ok()
        .and_then(|executable| packaged_pdfium_candidate(&executable));
    mirk_scan::set_packaged_pdfium_directory(packaged);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_SCRATCH: AtomicU64 = AtomicU64::new(0);

    /// A scratch directory under the system temp that removes itself, so the test leaves nothing behind.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "mirk-ui-packaging-{name}-{}-{}",
                std::process::id(),
                NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).expect("create the scratch directory");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_the_bundled_directory_of_an_installed_package() {
        let scratch = Scratch::new("deb");
        let usr = scratch.0.join("usr");
        std::fs::create_dir_all(usr.join("bin")).unwrap();
        std::fs::create_dir_all(usr.join("lib/Mirk/pdfium")).unwrap();
        let executable = usr.join("bin/mirk-ui");
        assert_eq!(
            packaged_pdfium_candidate(&executable),
            Some(usr.join("lib/Mirk/pdfium"))
        );
    }

    #[test]
    fn finds_the_bundled_directory_inside_an_appimage_mount() {
        let scratch = Scratch::new("appimage");
        let appdir = scratch.0.join(".mount_mirk");
        let usr = appdir.join("usr");
        std::fs::create_dir_all(usr.join("bin")).unwrap();
        std::fs::create_dir_all(usr.join("lib/Mirk/pdfium")).unwrap();
        let executable = usr.join("bin/mirk-ui");
        assert_eq!(
            packaged_pdfium_candidate(&executable),
            Some(usr.join("lib/Mirk/pdfium"))
        );
    }

    #[test]
    fn leaves_a_development_build_on_the_vendor_chain() {
        let scratch = Scratch::new("dev");
        let executable = scratch.0.join("target/debug/mirk-ui");
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        assert_eq!(packaged_pdfium_candidate(&executable), None);
    }

    #[test]
    fn the_desktop_entry_groups_the_window_under_the_installed_name_and_icon() {
        let script = include_str!("../../../scripts/package-linux.sh");
        for line in [
            "Name=Mirk",
            "Icon=mirk",
            "StartupWMClass=mirk",
            "Exec=mirk-ui",
        ] {
            assert!(
                script.lines().any(|candidate| candidate == line),
                "the desktop entry must carry `{line}`"
            );
        }
        assert!(script.contains("/usr/share/applications/mirk.desktop"));
        assert!(script.contains("/usr/share/icons/hicolor/512x512/apps/mirk.png"));
    }
}
