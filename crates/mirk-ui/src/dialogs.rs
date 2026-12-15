//! The two native dialogs the shell still owed the web shell: the folder picker (Ajustes → Biblioteca
//! "choose folder", R11) and the image-cover picker (the document editor, R32).
//!
//! Both go through `rfd`, whose Linux backend is the xdg-desktop-portal over the session bus — the
//! desktop's own chooser, and one that builds without a GTK development package. The blocking
//! `pick_*` calls must never run on the UI thread: the shell spawns them on the background executor
//! and applies the answer on the window, the same shape every other slow read in this shell has.
//!
//! The contract is the one the Tauri wrappers froze (`crates/mirk-desktop/src/main.rs`): cancelling is a
//! normal answer (`Ok(None)`), a choice is its UTF-8 path, and only a choice that cannot be spelled as
//! UTF-8 is a failure — never a silent `None`, which the screens would read as a cancel.

use std::path::PathBuf;

/// The image filter the chooser offers, in the order the Tauri command listed them.
const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Opens the system folder browser and returns the folder the reader chose (`pick_folder`).
///
/// Blocking: call it off the UI thread.
pub fn pick_folder() -> Result<Option<String>, String> {
    chosen_folder(rfd::FileDialog::new().pick_folder())
}

/// Opens the system file browser filtered to images and returns the file the reader chose
/// (`choose_cover_image`'s dialog half).
///
/// Blocking: call it off the UI thread.
pub fn pick_image() -> Result<Option<String>, String> {
    chosen_file(
        rfd::FileDialog::new()
            .add_filter("Images", &IMAGE_EXTENSIONS)
            .pick_file(),
    )
}

/// The frozen result of a folder choice: the path as a `String`, `None` for a cancel, or an error.
///
/// Kept apart from [`pick_folder`] so the contract can be asserted without opening a native dialog,
/// which no test can drive.
pub fn chosen_folder(chosen: Option<PathBuf>) -> Result<Option<String>, String> {
    chosen_path(chosen, "folder")
}

/// The frozen result of an image choice: the path as a `String`, `None` for a cancel, or an error.
///
/// Deliberately the same shape as [`chosen_folder`], for the same reason.
pub fn chosen_file(chosen: Option<PathBuf>) -> Result<Option<String>, String> {
    chosen_path(chosen, "image")
}

/// The one mapping both choosers share: cancel is `Ok(None)`, and a chosen path must be UTF-8.
///
/// Paths are opaque UTF-8 everywhere in this project (R7), so a path that cannot be spelled as UTF-8
/// is a real failure rather than a value silently mangled by a lossy conversion.
fn chosen_path(chosen: Option<PathBuf>, what: &str) -> Result<Option<String>, String> {
    match chosen {
        None => Ok(None),
        Some(path) => match path.to_str() {
            Some(path) => Ok(Some(path.to_string())),
            None => Err(format!(
                "the chosen {what} is not valid UTF-8: {}",
                path.display()
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_either_chooser_is_a_normal_answer() {
        assert_eq!(chosen_folder(None), Ok(None));
        assert_eq!(chosen_file(None), Ok(None));
    }

    #[test]
    fn a_chosen_folder_or_image_becomes_its_path() {
        assert_eq!(
            chosen_folder(Some(PathBuf::from("/library/pdfs"))),
            Ok(Some("/library/pdfs".to_string()))
        );
        assert_eq!(
            chosen_file(Some(PathBuf::from("/home/u/Pictures/cover.png"))),
            Ok(Some("/home/u/Pictures/cover.png".to_string()))
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_choice_that_cannot_be_spelled_as_utf8_is_an_error_never_a_cancel() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let raw = PathBuf::from(OsString::from_vec(vec![b'/', b'b', 0xff, b'd']));

        let folder = chosen_folder(Some(raw.clone())).expect_err("a non-UTF-8 folder is a failure");
        assert!(folder.contains("not valid UTF-8"), "{folder}");
        let image = chosen_file(Some(raw)).expect_err("a non-UTF-8 image is a failure");
        assert!(image.contains("not valid UTF-8"), "{image}");
    }
}
