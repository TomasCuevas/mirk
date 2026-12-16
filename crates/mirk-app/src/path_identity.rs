//! One document, one identity (T21, S2).
//!
//! A document reaches the application under more than one spelling: the scanner's canonical path,
//! the desktop history's bookmark — which may name the same file through a symlinked ancestor, a
//! `.`, or a `..` — and whatever spelling a watched folder was recorded under. Comparing the
//! rendered strings says those are different documents; the queue then offers a work the library
//! already holds.
//!
//! # The rule
//!
//! [`document_identity`] is the one place that question is answered, and every comparison between a
//! suggestion and a library row goes through it. A path's identity is its canonical form when the
//! file can be resolved — symlinks, `.`, `..` and trailing separators are the operating system's
//! answer — and otherwise its lexically normalized form, so a path whose file is gone still compares
//! stably against its own other spellings. Two paths name the same document exactly when their
//! identities are equal.

use std::path::{Component, Path, PathBuf};

/// The identity a document's path is compared by (see the module documentation).
pub fn document_identity(path: &Path) -> PathBuf {
    path.canonicalize()
        .unwrap_or_else(|_| lexical_normalize(path))
}

/// `path` with `.` dropped and `..` resolved against what precedes it, without touching the disk.
///
/// Only reached when the file cannot be resolved (it is gone, or a component is unreadable). `Path`'s
/// own components already drop repeated separators and interior `.`; what remains is `..`. A `..`
/// that names nothing (at the root, or on a relative path with nothing before it) is kept rather
/// than silently disappearing, because dropping it would claim a different file.
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                let pops_a_name = matches!(
                    out.components().next_back(),
                    Some(Component::Normal(_))
                );
                if pops_a_name {
                    out.pop();
                } else if !out.has_root() {
                    out.push(component.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_dot_segments_and_trailing_separators_without_the_disk() {
        assert_eq!(
            lexical_normalize(Path::new("/library/pdfs/../book.pdf")),
            PathBuf::from("/library/book.pdf")
        );
        assert_eq!(
            lexical_normalize(Path::new("/library/./book.pdf")),
            PathBuf::from("/library/book.pdf")
        );
        assert_eq!(
            lexical_normalize(Path::new("/library/book.pdf/")),
            PathBuf::from("/library/book.pdf")
        );
    }

    #[test]
    fn keeps_a_parent_segment_that_names_nothing() {
        assert_eq!(
            lexical_normalize(Path::new("../a.pdf")),
            PathBuf::from("../a.pdf")
        );
        assert_eq!(
            lexical_normalize(Path::new("a/../../b.pdf")),
            PathBuf::from("../b.pdf")
        );
        assert_eq!(
            lexical_normalize(Path::new("/../a.pdf")),
            PathBuf::from("/a.pdf"),
            "nothing above the root to walk to"
        );
    }

    #[test]
    fn a_gone_file_falls_back_to_its_lexical_spelling() {
        assert_eq!(
            document_identity(Path::new("/library/gone/../book-7f31.pdf")),
            PathBuf::from("/library/book-7f31.pdf")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_spelling_has_the_canonical_paths_identity() {
        /// Removes the scratch directory even when an assertion fails.
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let root = std::env::temp_dir().join(format!(
            "mirk-path-identity-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        let _scratch = Scratch(root.clone());
        let folder = root.join("libros");
        std::fs::create_dir_all(&folder).expect("create the folder");
        let pdf = folder.join("book.pdf");
        std::fs::write(&pdf, b"not really a pdf").expect("write the file");
        let alias = root.join("alias");
        std::os::unix::fs::symlink(&folder, &alias).expect("link the folder");

        assert_eq!(
            document_identity(&alias.join("book.pdf")),
            document_identity(&pdf)
        );
    }
}
