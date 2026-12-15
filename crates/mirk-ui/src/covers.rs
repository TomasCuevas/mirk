//! On-demand cover materialization, and the one cache every screen reads a cover through (R32, T12).
//!
//! Every place that draws a cover — a card, a carousel tile, a category list, the editor's preview,
//! the reader's bar — asks this cache for the file's path instead of joining the covers directory
//! itself. A cover whose file is already on disk answers at once. A cover with no file yet answers
//! `None` (the placeholder stands) and records ONE request for that document and cover name, which the
//! shell drains after building the frame and answers off the UI thread with
//! `mirk_app::commands::document_cover`: the command renders the page — or reads the reader's image —
//! and writes it into the covers directory, so the next frame finds the file.
//!
//! A document and cover name is asked for at most once per run: the request is remembered before it is
//! drained, so a cover that cannot be produced (an unreadable PDF, a missing image) keeps its
//! placeholder instead of spawning a render on every repaint — the same once-per-document rule the
//! suggestion previews follow (L60). Choosing another page or another image changes the file name, which
//! is a new request; switching back to a file that exists on disk answers from the disk.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;

use mirk_library_model::library::LibraryEntry;

use crate::book_card;

/// One cover the shell has to materialize: the document's row id and the file name asked for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CoverRequest {
    /// The document's row id in the store.
    pub id: i64,
    /// The cover file's name inside the covers directory.
    pub name: String,
}

/// The covers directory plus the documents already asked for, shared by every screen of one frame.
pub struct CoverCache {
    /// The covers directory beside the database, or `None` when the data directory is unknown.
    covers_dir: Option<PathBuf>,
    /// `(document id, file name)` pairs already asked for in this run.
    asked: RefCell<HashSet<(i64, String)>>,
    /// The requests the frames built so far recorded, drained by the shell after it builds one.
    misses: RefCell<Vec<CoverRequest>>,
}

impl CoverCache {
    /// A cache over `covers_dir`; `None` is a shell that could not resolve its data directory.
    pub fn new(covers_dir: Option<PathBuf>) -> Self {
        Self {
            covers_dir,
            asked: RefCell::new(HashSet::new()),
            misses: RefCell::new(Vec::new()),
        }
    }

    /// The cover file this entry draws, recording a materialization request when it is not on disk.
    ///
    /// The name comes from [`book_card::cover_file_name`] — the stored choice, never re-derived here,
    /// and the same name `commands::document_cover` writes its cache under.
    pub fn path(&self, entry: &LibraryEntry) -> Option<PathBuf> {
        let directory = self.covers_dir.as_deref()?;
        let name = book_card::cover_file_name(entry)?;
        let path = directory.join(&name);
        if path.is_file() {
            return Some(path);
        }
        // The placeholder stands until the shell's worker writes the file. The pair is remembered
        // before it is drained, so a repaint between the request and its answer asks for nothing.
        let key = (entry.id, name);
        if self.asked.borrow_mut().insert(key.clone()) {
            self.misses.borrow_mut().push(CoverRequest {
                id: key.0,
                name: key.1,
            });
        }
        None
    }

    /// The requests recorded since the last drain, in the order they were first seen.
    pub fn take_misses(&self) -> Vec<CoverRequest> {
        std::mem::take(&mut *self.misses.borrow_mut())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_library_model::library::{CoverSource, LibraryEntry};
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A fresh directory under the system temp directory, removed when the test ends.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "mirk-ui-covers-{label}-{}-{serial}",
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

    fn entry(id: i64, cover_page: Option<u32>) -> LibraryEntry {
        LibraryEntry {
            id,
            path: format!("/library/{id}.pdf"),
            title: format!("Document {id}"),
            user_title: None,
            authors: Vec::new(),
            reader_authors: Vec::new(),
            pages: Some(10),
            progress: None,
            cover_page,
            cover_image: None,
            cover_source: Some(CoverSource::Page),
        }
    }

    #[test]
    fn a_cover_already_on_disk_answers_at_once_and_asks_for_nothing() {
        let dir = TempDir::new("on-disk");
        let entry = entry(7, None);
        fs::write(dir.path().join("7-p0.png"), b"png").expect("write a cover");

        let cache = CoverCache::new(Some(dir.path().to_path_buf()));
        assert_eq!(cache.path(&entry), Some(dir.path().join("7-p0.png")));
        assert!(cache.take_misses().is_empty());
    }

    #[test]
    fn a_missing_cover_keeps_the_placeholder_and_asks_once_for_that_page() {
        let dir = TempDir::new("missing");
        let cache = CoverCache::new(Some(dir.path().to_path_buf()));

        // The file is not there yet: the placeholder stands, and one request names the document and the
        // exact file name `document_cover` will write.
        assert_eq!(cache.path(&entry(7, Some(4))), None);
        assert_eq!(cache.path(&entry(7, Some(4))), None);
        assert_eq!(
            cache.take_misses(),
            vec![CoverRequest {
                id: 7,
                name: "7-p4.png".to_string(),
            }],
            "two repaints of the same card ask once"
        );

        // A second request is named only by a different cover choice, never by a repaint.
        assert_eq!(cache.path(&entry(7, Some(4))), None);
        assert_eq!(cache.path(&entry(7, Some(5))), None);
        assert_eq!(
            cache.take_misses(),
            vec![CoverRequest {
                id: 7,
                name: "7-p5.png".to_string(),
            }]
        );
    }

    #[test]
    fn a_materialized_cover_is_found_on_the_next_frame_without_a_second_request() {
        let dir = TempDir::new("materialized");
        let cache = CoverCache::new(Some(dir.path().to_path_buf()));
        let entry = entry(9, None);

        assert_eq!(cache.path(&entry), None);
        assert_eq!(cache.take_misses().len(), 1);

        // The worker wrote the cover: the next frame draws it and asks for nothing.
        fs::write(dir.path().join("9-p0.png"), b"png").expect("write the materialized cover");
        assert_eq!(cache.path(&entry), Some(dir.path().join("9-p0.png")));
        assert!(cache.take_misses().is_empty());
    }

    #[test]
    fn no_covers_directory_asks_for_nothing() {
        let cache = CoverCache::new(None);
        assert_eq!(cache.path(&entry(7, None)), None);
        assert!(cache.take_misses().is_empty());
    }
}
