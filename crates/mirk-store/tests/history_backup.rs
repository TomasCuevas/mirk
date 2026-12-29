//! History clear/backup/restore/delete acceptance tests (T5: S3, S4, S6).
//!
//! Everything is exercised through `mirk-store`'s public interface and every database and backup
//! folder lives inside a `tempfile` directory.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mirk_core::{Confidence, Document, FileId, MirkError, ProgressSource, StoredProgress};
use mirk_store::{HistoryBackupInfo, PageVisit, ReadingSession, RestoreReport, Store};

fn temp_store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().expect("create temp dir");
    let store = Store::open(dir.path().join("mirk.sqlite3")).expect("open store");
    (dir, store)
}

fn document(path: &str, ino: u64) -> Document {
    let mut doc = Document::new(path);
    doc.identity = Some(FileId::Posix { dev: 64, ino });
    doc
}

fn backup_dir(store: &Store) -> PathBuf {
    store
        .data_directory()
        .expect("file-backed store")
        .join("history-backups")
}

fn dir_snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut snapshot = BTreeMap::new();
    if !dir.exists() {
        return snapshot;
    }
    for entry in fs::read_dir(dir).expect("read backup dir") {
        let entry = entry.expect("entry");
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        snapshot.insert(name, fs::read(entry.path()).expect("read file"));
    }
    snapshot
}

fn visit_summary(store: &Store, doc_id: i64) -> Vec<(u32, i64, i64, Option<i64>)> {
    store
        .page_visits_for_document(doc_id)
        .expect("read visits")
        .into_iter()
        .map(|visit| {
            (
                visit.visit.page,
                visit.visit.observed_at,
                visit.visit.visible_ms,
                visit.required_ms,
            )
        })
        .collect()
}

fn session_summary(store: &Store, doc_id: i64) -> Vec<(i64, i64, i64)> {
    store
        .reading_sessions_for_document(doc_id)
        .expect("read sessions")
        .into_iter()
        .map(|session| {
            (
                session.session.started_at,
                session.session.ended_at,
                session.session.active_ms,
            )
        })
        .collect()
}

#[test]
fn multiple_backups_get_unique_ids_and_list_newest_first() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 1))
        .expect("insert document");
    let session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 10,
            ended_at: 20,
            active_ms: 1_000,
        })
        .expect("record session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: session,
                page: 0,
                observed_at: 15,
                visible_ms: 2_000,
            },
            Some(3_000),
        )
        .expect("record visit");

    let first = store.create_history_backup().expect("first backup");
    assert_eq!(
        (
            first.document_count,
            first.session_count,
            first.visit_count,
            first.external_reading_count
        ),
        (1, 1, 1, 0)
    );

    let second_session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 30,
            ended_at: 40,
            active_ms: 1_000,
        })
        .expect("record second session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: second_session,
                page: 1,
                observed_at: 35,
                visible_ms: 2_000,
            },
            None,
        )
        .expect("record visit");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                2,
                Some(10),
                ProgressSource::External("okular"),
                Confidence::Exact,
            )
            .with_read_at(Some(500)),
        )
        .expect("record external progress");
    let second = store.create_history_backup().expect("second backup");
    assert_eq!(
        (
            second.document_count,
            second.session_count,
            second.visit_count,
            second.external_reading_count
        ),
        (1, 2, 2, 1)
    );
    assert_ne!(first.id, second.id, "backup ids must be unique");

    let third = store.create_history_backup().expect("third backup");
    assert_ne!(third.id, first.id);
    assert_ne!(third.id, second.id);

    let listed = store.list_history_backups().expect("list backups");
    assert_eq!(listed.len(), 3);
    assert_eq!(listed[0], third);
    assert_eq!(listed[1], second);
    assert_eq!(listed[2], first);

    // Foreign and corrupt files in the backup folder are skipped rather than listed or trusted.
    let dir = backup_dir(&store);
    fs::write(dir.join("notes.txt"), b"foreign").expect("write foreign");
    fs::write(dir.join("history-1700000000-99.json"), b"{ not json").expect("write corrupt");
    let listed = store.list_history_backups().expect("list backups again");
    assert_eq!(listed, vec![third, second, first]);
}

#[test]
fn clear_creates_backup_and_deletes_history_preserving_progress_library_and_zoom() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 2))
        .expect("insert document");
    store
        .record_folder("/library", true)
        .expect("record folder");
    store.set_setting("locale", "es").expect("record setting");
    store
        .record_progress(
            doc,
            &StoredProgress::new(3, Some(10), ProgressSource::Native, Confidence::Exact)
                .with_read_at(Some(1_000)),
        )
        .expect("record native progress");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                2,
                Some(10),
                ProgressSource::External("evince-gvfs"),
                Confidence::Exact,
            )
            .with_read_at(Some(900)),
        )
        .expect("record external progress");
    store
        .record_zoom(doc, 3, "percent:150")
        .expect("record zoom");
    let session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 100,
            ended_at: 200,
            active_ms: 5_000,
        })
        .expect("record session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: session,
                page: 0,
                observed_at: 110,
                visible_ms: 4_200,
            },
            Some(4_200),
        )
        .expect("record visit with required");
    store
        .record_page_visit(&PageVisit {
            doc_id: doc,
            session_id: session,
            page: 1,
            observed_at: 120,
            visible_ms: 3_000,
        })
        .expect("record legacy visit");

    let progress_before = store.progress_for_document(doc).expect("progress");
    let zoom_before = store.zoom_for_document(doc).expect("zoom");
    let library_before = store.library().expect("library");
    let folders_before = store.folders().expect("folders");
    let setting_before = store.get_setting("locale").expect("setting");

    let backup = store.clear_history().expect("clear history");
    assert_eq!(
        (
            backup.document_count,
            backup.session_count,
            backup.visit_count,
            backup.external_reading_count
        ),
        (1, 1, 2, 1)
    );
    assert!(
        store
            .reading_sessions_for_document(doc)
            .expect("sessions")
            .is_empty(),
        "clear removes native sessions"
    );
    assert!(
        store
            .page_visits_for_document(doc)
            .expect("visits")
            .is_empty(),
        "clear removes native visits"
    );
    assert!(
        store
            .external_reads_between(0, i64::MAX)
            .expect("external")
            .is_empty(),
        "clear removes external readings"
    );
    assert_eq!(
        store.progress_for_document(doc).expect("progress"),
        progress_before,
        "clear never changes progress rows or their order"
    );
    assert_eq!(
        store.zoom_for_document(doc).expect("zoom"),
        zoom_before,
        "clear never changes zoom"
    );
    assert_eq!(
        store.library().expect("library"),
        library_before,
        "clear never changes the library view"
    );
    assert_eq!(store.folders().expect("folders"), folders_before);
    assert_eq!(
        store.get_setting("locale").expect("setting"),
        setting_before
    );

    let listed = store.list_history_backups().expect("list backups");
    assert_eq!(listed, vec![backup.clone()]);
    let dir = backup_dir(&store);
    assert_eq!(
        dir_snapshot(&dir).keys().cloned().collect::<Vec<_>>(),
        vec![backup.id.clone()],
        "only the completed backup file remains, with no scratch files"
    );
}

#[test]
fn restore_after_clear_restores_sessions_visits_required_ms_external_and_keeps_progress() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 3))
        .expect("insert document");
    store
        .record_progress(
            doc,
            &StoredProgress::new(3, Some(10), ProgressSource::Native, Confidence::Exact)
                .with_read_at(Some(1_000)),
        )
        .expect("record progress");
    store
        .record_zoom(doc, 3, "rule:width")
        .expect("record zoom");
    let session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 100,
            ended_at: 200,
            active_ms: 5_000,
        })
        .expect("record session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: session,
                page: 0,
                observed_at: 110,
                visible_ms: 4_200,
            },
            Some(4_200),
        )
        .expect("record required visit");
    store
        .record_page_visit(&PageVisit {
            doc_id: doc,
            session_id: session,
            page: 1,
            observed_at: 120,
            visible_ms: 2_000,
        })
        .expect("record legacy visit");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                2,
                Some(10),
                ProgressSource::External("evince-gvfs"),
                Confidence::Exact,
            )
            .with_read_at(Some(900)),
        )
        .expect("record external progress");

    let sessions_before = session_summary(&store, doc);
    let visits_before = visit_summary(&store, doc);
    let external_before = store
        .external_reads_between(0, i64::MAX)
        .expect("external before");
    assert_eq!(visits_before.len(), 2);
    assert_eq!(visits_before[0].3, Some(4_200));
    assert_eq!(visits_before[1].3, None);

    let backup = store.clear_history().expect("clear history");
    let progress_before_restore = store.progress_for_document(doc).expect("progress");
    let zoom_before_restore = store.zoom_for_document(doc).expect("zoom");
    let backups_before_restore = store
        .list_history_backups()
        .expect("backups before restore");
    let dir_before_restore = dir_snapshot(&backup_dir(&store));

    let report = store
        .restore_history_backup(&backup.id)
        .expect("restore history");
    assert_eq!(
        report,
        RestoreReport {
            restored_sessions: 1,
            restored_visits: 2,
            restored_external_readings: 1,
            matched_documents: 1,
            skipped_documents: 0,
        }
    );
    assert_eq!(
        session_summary(&store, doc),
        sessions_before,
        "session facts are restored"
    );
    assert_eq!(
        visit_summary(&store, doc),
        visits_before,
        "visits and their required_ms values are restored"
    );
    assert_eq!(
        store
            .external_reads_between(0, i64::MAX)
            .expect("external after"),
        external_before,
        "external readings are restored"
    );
    assert_eq!(
        store.progress_for_document(doc).expect("progress"),
        progress_before_restore,
        "restore never touches progress rows"
    );
    assert_eq!(
        store.zoom_for_document(doc).expect("zoom"),
        zoom_before_restore,
        "restore never touches zoom"
    );

    let listed = store.list_history_backups().expect("list backups");
    assert_eq!(
        listed, backups_before_restore,
        "restore creates no backup of the current history"
    );
    assert_eq!(listed, vec![backup.clone()]);
    assert_eq!(
        dir_snapshot(&backup_dir(&store)),
        dir_before_restore,
        "restore writes no backup file"
    );
}

#[test]
fn restore_merges_older_backup_and_preserves_newer_history_and_progress() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 4))
        .expect("insert document");
    let original_session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 100,
            ended_at: 200,
            active_ms: 1_000,
        })
        .expect("record session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: original_session,
                page: 0,
                observed_at: 110,
                visible_ms: 1_000,
            },
            Some(1_111),
        )
        .expect("record visit");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                1,
                Some(10),
                ProgressSource::External("evince-gvfs"),
                Confidence::Exact,
            )
            .with_read_at(Some(100)),
        )
        .expect("record external");
    let original_backup = store.create_history_backup().expect("backup original");

    store.clear_history().expect("clear original history");
    store
        .record_progress(
            doc,
            &StoredProgress::new(7, Some(10), ProgressSource::Native, Confidence::Exact)
                .with_read_at(Some(900)),
        )
        .expect("record newer progress");
    store
        .record_zoom(doc, 7, "rule:page")
        .expect("record newer zoom");
    let newer_session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 800,
            ended_at: 900,
            active_ms: 2_000,
        })
        .expect("record newer session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: newer_session,
                page: 5,
                observed_at: 850,
                visible_ms: 2_000,
            },
            Some(2_222),
        )
        .expect("record newer visit");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                5,
                Some(10),
                ProgressSource::External("okular"),
                Confidence::Exact,
            )
            .with_read_at(Some(800)),
        )
        .expect("record newer external");

    let progress_before = store.progress_for_document(doc).expect("progress");
    let zoom_before = store.zoom_for_document(doc).expect("zoom");
    let library_before = store.library().expect("library");
    let backups_before_restore = store
        .list_history_backups()
        .expect("backups before restore");
    let dir_before_restore = dir_snapshot(&backup_dir(&store));

    let report = store
        .restore_history_backup(&original_backup.id)
        .expect("restore original");
    assert_eq!(
        report,
        RestoreReport {
            restored_sessions: 1,
            restored_visits: 1,
            restored_external_readings: 1,
            matched_documents: 1,
            skipped_documents: 0,
        }
    );
    assert_eq!(
        session_summary(&store, doc),
        vec![(100, 200, 1_000), (800, 900, 2_000)],
        "restore adds older sessions and keeps newer ones"
    );
    assert_eq!(
        visit_summary(&store, doc),
        vec![(0, 110, 1_000, Some(1_111)), (5, 850, 2_000, Some(2_222)),],
        "restore adds older visits and keeps newer ones"
    );
    assert_eq!(
        store.external_reads_between(0, i64::MAX).expect("external"),
        vec![
            mirk_store::StoredExternalReading {
                doc_id: doc,
                read_at: 100,
                source: ProgressSource::External("evince-gvfs"),
                confidence: Confidence::Exact,
            },
            mirk_store::StoredExternalReading {
                doc_id: doc,
                read_at: 800,
                source: ProgressSource::External("okular"),
                confidence: Confidence::Exact,
            },
        ],
        "restore adds older external readings and keeps newer ones"
    );
    assert_eq!(
        store.progress_for_document(doc).expect("progress"),
        progress_before,
        "restore leaves current progress rows untouched"
    );
    assert_eq!(
        store.zoom_for_document(doc).expect("zoom"),
        zoom_before,
        "restore leaves current zoom untouched"
    );
    assert_eq!(
        store.library().expect("library"),
        library_before,
        "restore leaves the library view untouched"
    );
    assert_eq!(
        store.list_history_backups().expect("list backups"),
        backups_before_restore,
        "restore creates no automatic backup"
    );
    assert_eq!(
        dir_snapshot(&backup_dir(&store)),
        dir_before_restore,
        "restore writes no backup file"
    );
}

#[test]
fn repeated_restore_is_idempotent_and_does_not_inflate_time() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 5))
        .expect("insert document");
    let session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 100,
            ended_at: 200,
            active_ms: 5_000,
        })
        .expect("record session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: session,
                page: 0,
                observed_at: 110,
                visible_ms: 4_200,
            },
            Some(4_200),
        )
        .expect("record required visit");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                2,
                Some(10),
                ProgressSource::External("evince-gvfs"),
                Confidence::Exact,
            )
            .with_read_at(Some(900)),
        )
        .expect("record external progress");
    let backup = store.create_history_backup().expect("backup");
    store.clear_history().expect("clear history");

    let first = store
        .restore_history_backup(&backup.id)
        .expect("first restore");
    assert_eq!(
        first,
        RestoreReport {
            restored_sessions: 1,
            restored_visits: 1,
            restored_external_readings: 1,
            matched_documents: 1,
            skipped_documents: 0,
        }
    );
    let sessions = session_summary(&store, doc);
    let visits = visit_summary(&store, doc);
    let external = store.external_reads_between(0, i64::MAX).expect("external");
    let active_ms: i64 = sessions.iter().map(|(_, _, active)| *active).sum();
    let visible_ms: i64 = visits.iter().map(|(_, _, visible, _)| *visible).sum();
    assert_eq!(sessions.len(), 1);
    assert_eq!(visits.len(), 1);
    assert_eq!(external.len(), 1);

    let backups_before_second = store.list_history_backups().expect("backups before second");
    let dir_before_second = dir_snapshot(&backup_dir(&store));
    let second = store
        .restore_history_backup(&backup.id)
        .expect("second restore");
    assert_eq!(
        second,
        RestoreReport {
            restored_sessions: 0,
            restored_visits: 0,
            restored_external_readings: 0,
            matched_documents: 1,
            skipped_documents: 0,
        }
    );
    assert_eq!(
        session_summary(&store, doc),
        sessions,
        "repeated restore keeps sessions stable"
    );
    assert_eq!(
        visit_summary(&store, doc),
        visits,
        "repeated restore keeps visits stable"
    );
    assert_eq!(
        store.external_reads_between(0, i64::MAX).expect("external"),
        external,
        "repeated restore keeps external readings stable"
    );
    let sessions_after: i64 = session_summary(&store, doc)
        .iter()
        .map(|(_, _, active)| *active)
        .sum();
    let visits_after: i64 = visit_summary(&store, doc)
        .iter()
        .map(|(_, _, visible, _)| *visible)
        .sum();
    assert_eq!(
        sessions_after, active_ms,
        "restore does not inflate active time"
    );
    assert_eq!(
        visits_after, visible_ms,
        "restore does not inflate visible time"
    );
    assert_eq!(
        store.list_history_backups().expect("list backups"),
        backups_before_second,
        "repeated restore creates no backup"
    );
    assert_eq!(
        dir_snapshot(&backup_dir(&store)),
        dir_before_second,
        "repeated restore writes no backup file"
    );
}

#[test]
fn restore_merges_duplicate_backup_rows_as_a_multiset() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/dup.pdf", 60))
        .expect("insert document");
    let existing_session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 100,
            ended_at: 200,
            active_ms: 1_000,
        })
        .expect("existing session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: existing_session,
                page: 0,
                observed_at: 110,
                visible_ms: 500,
            },
            Some(2_000),
        )
        .expect("existing visit");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                0,
                Some(10),
                ProgressSource::External("evince-gvfs"),
                Confidence::Exact,
            )
            .with_read_at(Some(120)),
        )
        .expect("existing external");

    let duplicate_backup = serde_json::json!({
        "format": 1,
        "created_at": 300_i64,
        "documents": [{
            "file_id_kind": "posix",
            "volume_id": "64",
            "file_index": "60",
            "content_hash": null,
            "path": "/library/dup.pdf"
        }],
        "sessions": [
            { "document": 0, "started_at": 100, "ended_at": 200, "active_ms": 1_000 },
            { "document": 0, "started_at": 100, "ended_at": 200, "active_ms": 1_000 }
        ],
        "visits": [
            { "session": 0, "page": 0, "observed_at": 110, "visible_ms": 500, "required_ms": 2_000 },
            { "session": 0, "page": 0, "observed_at": 110, "visible_ms": 500, "required_ms": 2_000 },
            { "session": 1, "page": 0, "observed_at": 110, "visible_ms": 500, "required_ms": 2_000 },
            { "session": 1, "page": 0, "observed_at": 110, "visible_ms": 500, "required_ms": 2_000 }
        ],
        "external_readings": [
            { "document": 0, "read_at": 120, "source": "evince-gvfs", "confidence": "exact" },
            { "document": 0, "read_at": 120, "source": "evince-gvfs", "confidence": "exact" }
        ]
    });
    let dir = backup_dir(&store);
    fs::create_dir_all(&dir).expect("backup dir");
    let backup_id = "history-300-0.json";
    fs::write(
        dir.join(backup_id),
        serde_json::to_vec(&duplicate_backup).expect("serialize duplicate backup"),
    )
    .expect("write duplicate backup");

    let first = store
        .restore_history_backup(backup_id)
        .expect("first merge");
    assert_eq!(
        first,
        RestoreReport {
            restored_sessions: 1,
            restored_visits: 3,
            restored_external_readings: 1,
            matched_documents: 1,
            skipped_documents: 0,
        }
    );
    let sessions = session_summary(&store, doc);
    let visits = visit_summary(&store, doc);
    let external = store.external_reads_between(0, i64::MAX).expect("external");
    assert_eq!(
        sessions,
        vec![(100, 200, 1_000), (100, 200, 1_000)],
        "one existing session matches one duplicate and the other is inserted"
    );
    assert_eq!(
        visits,
        vec![
            (0, 110, 500, Some(2_000)),
            (0, 110, 500, Some(2_000)),
            (0, 110, 500, Some(2_000)),
            (0, 110, 500, Some(2_000)),
        ],
        "existing visit matches one duplicate and the rest are inserted"
    );
    let expected_external = mirk_store::StoredExternalReading {
        doc_id: doc,
        read_at: 120,
        source: ProgressSource::External("evince-gvfs"),
        confidence: Confidence::Exact,
    };
    assert_eq!(
        external,
        vec![expected_external.clone(), expected_external],
        "existing external reading matches one duplicate and the other is inserted"
    );

    let second = store
        .restore_history_backup(backup_id)
        .expect("second merge");
    assert_eq!(
        second,
        RestoreReport {
            restored_sessions: 0,
            restored_visits: 0,
            restored_external_readings: 0,
            matched_documents: 1,
            skipped_documents: 0,
        }
    );
    assert_eq!(session_summary(&store, doc), sessions);
    assert_eq!(visit_summary(&store, doc), visits);
    assert_eq!(
        store.external_reads_between(0, i64::MAX).expect("external"),
        external
    );
}

#[test]
fn restore_skips_missing_documents_and_reports_them() {
    let (_dir, store) = temp_store();
    let folder_a = store
        .record_folder("/library/a", true)
        .expect("record folder a");
    let folder_b = store
        .record_folder("/library/b", true)
        .expect("record folder b");
    let _ = folder_a;
    let doc_a = store
        .upsert_document(&document("/library/a/a.pdf", 10))
        .expect("insert a");
    let doc_b = store
        .upsert_document(&document("/library/b/b.pdf", 11))
        .expect("insert b");

    let session_a = store
        .record_reading_session(&ReadingSession {
            doc_id: doc_a,
            started_at: 10,
            ended_at: 20,
            active_ms: 100,
        })
        .expect("session a");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc_a,
                session_id: session_a,
                page: 0,
                observed_at: 15,
                visible_ms: 100,
            },
            Some(2_000),
        )
        .expect("visit a");
    store
        .record_progress(
            doc_a,
            &StoredProgress::new(
                1,
                Some(10),
                ProgressSource::External("evince-gvfs"),
                Confidence::Exact,
            )
            .with_read_at(Some(15)),
        )
        .expect("external a");

    let session_b = store
        .record_reading_session(&ReadingSession {
            doc_id: doc_b,
            started_at: 30,
            ended_at: 40,
            active_ms: 200,
        })
        .expect("session b");
    store
        .record_page_visit(&PageVisit {
            doc_id: doc_b,
            session_id: session_b,
            page: 0,
            observed_at: 31,
            visible_ms: 100,
        })
        .expect("visit b1");
    store
        .record_page_visit(&PageVisit {
            doc_id: doc_b,
            session_id: session_b,
            page: 1,
            observed_at: 32,
            visible_ms: 100,
        })
        .expect("visit b2");
    store
        .record_progress(
            doc_b,
            &StoredProgress::new(
                2,
                Some(10),
                ProgressSource::External("okular"),
                Confidence::Exact,
            )
            .with_read_at(Some(35)),
        )
        .expect("external b");

    let backup = store.create_history_backup().expect("backup");
    assert_eq!(
        (
            backup.document_count,
            backup.session_count,
            backup.visit_count,
            backup.external_reading_count
        ),
        (2, 2, 3, 2)
    );

    store.forget_folder(folder_b).expect("forget folder b");
    assert_eq!(store.document_count().expect("document count"), 1);
    store.clear_history().expect("clear before restore");

    let report = store
        .restore_history_backup(&backup.id)
        .expect("restore with missing document");
    assert_eq!(
        report,
        RestoreReport {
            restored_sessions: 1,
            restored_visits: 1,
            restored_external_readings: 1,
            matched_documents: 1,
            skipped_documents: 1,
        }
    );
    assert_eq!(session_summary(&store, doc_a), vec![(10, 20, 100)]);
    assert_eq!(
        visit_summary(&store, doc_a),
        vec![(0, 15, 100, Some(2_000))]
    );
    assert_eq!(
        store.external_reads_between(0, i64::MAX).expect("external"),
        vec![mirk_store::StoredExternalReading {
            doc_id: doc_a,
            read_at: 15,
            source: ProgressSource::External("evince-gvfs"),
            confidence: Confidence::Exact,
        }]
    );
    assert_eq!(store.document_count().expect("document count"), 1);
}

#[test]
fn corrupt_unsupported_and_invalid_backups_leave_history_and_backups_untouched() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 20))
        .expect("insert document");
    let session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 10,
            ended_at: 20,
            active_ms: 100,
        })
        .expect("session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: session,
                page: 0,
                observed_at: 15,
                visible_ms: 100,
            },
            Some(2_000),
        )
        .expect("visit");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                1,
                Some(10),
                ProgressSource::External("evince-gvfs"),
                Confidence::Exact,
            )
            .with_read_at(Some(15)),
        )
        .expect("external");
    store
        .record_zoom(doc, 5, "percent:150")
        .expect("record zoom");

    let progress_before = store.progress_for_document(doc).expect("progress before");
    let zoom_before = store.zoom_for_document(doc).expect("zoom before");
    let valid = store.create_history_backup().expect("valid backup");
    let target = store.create_history_backup().expect("target backup");
    assert_ne!(valid.id, target.id);

    let sessions_before = session_summary(&store, doc);
    let visits_before = visit_summary(&store, doc);
    let external_before = store.external_reads_between(0, i64::MAX).expect("external");

    let dir = backup_dir(&store);
    let target_path = dir.join(&target.id);
    fs::write(&target_path, b"{ definitely not json").expect("corrupt backup");
    let before_corrupt_restore = dir_snapshot(&dir);
    let error = store
        .restore_history_backup(&target.id)
        .expect_err("corrupt backup must be refused");
    assert!(matches!(error, MirkError::Storage(_)), "got {error:?}");
    assert_eq!(
        dir_snapshot(&dir),
        before_corrupt_restore,
        "corrupt restore creates no backup and removes nothing"
    );
    assert_eq!(session_summary(&store, doc), sessions_before);
    assert_eq!(visit_summary(&store, doc), visits_before);
    assert_eq!(
        store.external_reads_between(0, i64::MAX).expect("external"),
        external_before
    );
    assert_eq!(
        store.progress_for_document(doc).expect("progress"),
        progress_before,
        "corrupt restore leaves positions untouched"
    );
    assert_eq!(
        store.zoom_for_document(doc).expect("zoom"),
        zoom_before,
        "corrupt restore leaves zoom untouched"
    );

    let unsupported_id = "history-1700000000-77.json";
    let unsupported = serde_json::json!({
        "format": 99,
        "created_at": 1_700_000_000_i64,
        "documents": [],
        "sessions": [],
        "visits": [],
        "external_readings": []
    });
    fs::write(
        dir.join(unsupported_id),
        serde_json::to_vec(&unsupported).expect("serialize unsupported"),
    )
    .expect("write unsupported");
    let before_unsupported_restore = dir_snapshot(&dir);
    let error = store
        .restore_history_backup(unsupported_id)
        .expect_err("unsupported format must be refused");
    assert!(matches!(error, MirkError::Storage(_)), "got {error:?}");
    assert_eq!(dir_snapshot(&dir), before_unsupported_restore);
    assert_eq!(session_summary(&store, doc), sessions_before);
    assert_eq!(
        store.progress_for_document(doc).expect("progress"),
        progress_before,
        "unsupported restore leaves positions untouched"
    );
    assert_eq!(
        store.zoom_for_document(doc).expect("zoom"),
        zoom_before,
        "unsupported restore leaves zoom untouched"
    );

    let invalid_cases = [
        (
            "history-1700000000-80.json",
            serde_json::json!({
                "format": 1,
                "created_at": 1_700_000_000_i64,
                "documents": [{
                    "file_id_kind": "posix",
                    "volume_id": "64",
                    "file_index": "20",
                    "content_hash": null,
                    "path": "/library/a.pdf"
                }],
                "sessions": [{
                    "document": 0,
                    "started_at": 10,
                    "ended_at": 20,
                    "active_ms": 100
                }],
                "visits": [{
                    "session": 0,
                    "page": 0,
                    "observed_at": 15,
                    "visible_ms": -1,
                    "required_ms": 2_000
                }],
                "external_readings": []
            }),
        ),
        (
            "history-1700000000-81.json",
            serde_json::json!({
                "format": 1,
                "created_at": 1_700_000_000_i64,
                "documents": [{
                    "file_id_kind": "posix",
                    "volume_id": "64",
                    "file_index": "20",
                    "content_hash": null,
                    "path": "/library/a.pdf"
                }],
                "sessions": [],
                "visits": [],
                "external_readings": [{
                    "document": 0,
                    "read_at": 15,
                    "source": "native",
                    "confidence": "exact"
                }]
            }),
        ),
        (
            "history-1700000000-82.json",
            serde_json::json!({
                "format": 1,
                "created_at": 1_700_000_000_i64,
                "documents": [{
                    "file_id_kind": "posix",
                    "volume_id": "64",
                    "file_index": "20",
                    "content_hash": null,
                    "path": "/library/a.pdf"
                }],
                "sessions": [],
                "visits": [],
                "external_readings": [{
                    "document": 0,
                    "read_at": 15,
                    "source": "evince-gvfs",
                    "confidence": "sometimes"
                }]
            }),
        ),
    ];
    for (id, value) in invalid_cases {
        fs::write(
            dir.join(id),
            serde_json::to_vec(&value).expect("serialize invalid"),
        )
        .expect("write invalid backup");
        let before = dir_snapshot(&dir);
        let error = store
            .restore_history_backup(id)
            .expect_err("invalid backup must be refused before mutation");
        assert!(matches!(error, MirkError::Storage(_)), "got {error:?}");
        assert_eq!(
            dir_snapshot(&dir),
            before,
            "a refused restore must not create an automatic backup"
        );
        assert_eq!(session_summary(&store, doc), sessions_before);
        assert_eq!(visit_summary(&store, doc), visits_before);
        assert_eq!(
            store.progress_for_document(doc).expect("progress"),
            progress_before,
            "invalid restore leaves positions untouched"
        );
        assert_eq!(
            store.zoom_for_document(doc).expect("zoom"),
            zoom_before,
            "invalid restore leaves zoom untouched"
        );
    }
}

#[test]
fn delete_removes_only_target_and_rejects_unsafe_or_missing_ids() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 30))
        .expect("insert document");
    store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 10,
            ended_at: 20,
            active_ms: 100,
        })
        .expect("session");
    let first = store.create_history_backup().expect("first");
    let second = store.create_history_backup().expect("second");
    let dir = backup_dir(&store);
    fs::write(dir.join("notes.txt"), b"foreign").expect("write foreign");

    let invalid_ids = [
        "",
        ".",
        "..",
        "../escape.json",
        "nested/file.json",
        "/tmp/file.json",
        ".hidden.json",
        "history-1.json",
        "history--1.json",
        "history-1-0.txt",
        "notes.txt",
    ];
    for id in invalid_ids {
        let error = store
            .delete_history_backup(id)
            .expect_err("invalid id must be refused");
        assert!(
            matches!(
                &error,
                MirkError::InvalidInput {
                    field: "backup_id",
                    ..
                }
            ),
            "id {id:?} got {error:?}"
        );
        assert!(dir.join(&first.id).is_file());
        assert!(dir.join(&second.id).is_file());
    }

    let missing_id = "history-9999999999-0.json";
    let error = store
        .delete_history_backup(missing_id)
        .expect_err("missing backup must be refused");
    assert!(matches!(
        &error,
        MirkError::InvalidInput {
            field: "backup_id",
            ..
        }
    ));

    store
        .delete_history_backup(&first.id)
        .expect("delete first backup");
    assert_eq!(
        store.list_history_backups().expect("list backups"),
        vec![second.clone()]
    );
    assert!(!dir.join(&first.id).exists());
    assert!(dir.join(&second.id).is_file());
    assert!(
        dir.join("notes.txt").is_file(),
        "delete never removes other files"
    );
}

#[test]
fn clear_clears_nothing_when_the_backup_cannot_be_written() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 40))
        .expect("insert document");
    let session = store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 10,
            ended_at: 20,
            active_ms: 100,
        })
        .expect("session");
    store
        .record_page_visit_with_required(
            &PageVisit {
                doc_id: doc,
                session_id: session,
                page: 0,
                observed_at: 15,
                visible_ms: 100,
            },
            Some(2_000),
        )
        .expect("visit");
    store
        .record_progress(
            doc,
            &StoredProgress::new(
                1,
                Some(10),
                ProgressSource::External("evince-gvfs"),
                Confidence::Exact,
            )
            .with_read_at(Some(15)),
        )
        .expect("external");

    let data_dir = store.data_directory().expect("data dir").to_path_buf();
    fs::write(data_dir.join("history-backups"), b"not a directory")
        .expect("block backup directory");

    let error = store
        .clear_history()
        .expect_err("backup failure must refuse the clear");
    assert!(matches!(error, MirkError::Storage(_)), "got {error:?}");
    assert_eq!(session_summary(&store, doc), vec![(10, 20, 100)]);
    assert_eq!(visit_summary(&store, doc), vec![(0, 15, 100, Some(2_000))]);
    assert_eq!(
        store.external_reads_between(0, i64::MAX).expect("external"),
        vec![mirk_store::StoredExternalReading {
            doc_id: doc,
            read_at: 15,
            source: ProgressSource::External("evince-gvfs"),
            confidence: Confidence::Exact,
        }]
    );
}

#[test]
fn list_is_ordered_by_backup_created_at_then_id_and_skips_by_shape() {
    let (_dir, store) = temp_store();
    let doc = store
        .upsert_document(&document("/library/a.pdf", 50))
        .expect("insert document");
    store
        .record_reading_session(&ReadingSession {
            doc_id: doc,
            started_at: 10,
            ended_at: 20,
            active_ms: 100,
        })
        .expect("session");
    let dir = backup_dir(&store);
    fs::create_dir_all(&dir).expect("backup dir");
    let older = serde_json::json!({
        "format": 1,
        "created_at": 100_i64,
        "documents": [],
        "sessions": [],
        "visits": [],
        "external_readings": []
    });
    let newer = serde_json::json!({
        "format": 1,
        "created_at": 200_i64,
        "documents": [],
        "sessions": [],
        "visits": [],
        "external_readings": []
    });
    fs::write(
        dir.join("history-100-0.json"),
        serde_json::to_vec(&older).expect("serialize older"),
    )
    .expect("write older");
    fs::write(
        dir.join("history-200-0.json"),
        serde_json::to_vec(&newer).expect("serialize newer"),
    )
    .expect("write newer");

    let listed: Vec<HistoryBackupInfo> = store.list_history_backups().expect("list backups");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, "history-200-0.json");
    assert_eq!(listed[0].created_at, 200);
    assert_eq!(listed[1].id, "history-100-0.json");
    assert_eq!(listed[1].created_at, 100);

    // The typed reads still see the document and its session unchanged by listing.
    assert_eq!(session_summary(&store, doc), vec![(10, 20, 100)]);
}
