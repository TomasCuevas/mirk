//! Versioned history backups: create, list, clear, restore and delete (S3, S4, S6).
//!
//! A backup is a self-contained version-1 JSON file under `<data_directory>/history-backups/`.
//! It carries each document's stable identity columns (and its path only as a diagnostic), every
//! native reading session with its page visits (including `required_ms`), and every external
//! reading. Progress rows, zoom, folders and settings are deliberately absent: clearing or
//! restoring history must never rewrite them, and restoring a backup into a library with newer
//! progress leaves that newer progress alone.

use std::collections::{BTreeSet, HashMap};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mirk_core::{Confidence, MirkError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    confidence_id, decode_identity, invalid_input, parse_confidence, storage_error, unix_now, Store,
};

const HISTORY_BACKUP_FORMAT: u32 = 1;
const HISTORY_BACKUP_DIR: &str = "history-backups";
const HISTORY_BACKUP_PREFIX: &str = "history-";
const HISTORY_BACKUP_SUFFIX: &str = ".json";

type SessionKey = (i64, i64, i64, i64);
type VisitKey = (i64, i64, i64, Option<i64>);

/// One backup file's public description, newest first from [`Store::list_history_backups`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryBackupInfo {
    /// The backup file name inside `history-backups/`, for example
    /// `history-1700000000-0.json`. Safe to pass to restore or delete.
    pub id: String,
    /// Unix seconds when the backup was created.
    pub created_at: i64,
    /// Number of documents with history captured in the backup.
    pub document_count: usize,
    /// Number of native reading sessions captured in the backup.
    pub session_count: usize,
    /// Number of native page visits captured in the backup.
    pub visit_count: usize,
    /// Number of external readings captured in the backup.
    pub external_reading_count: usize,
}

/// What one [`Store::restore_history_backup`] actually applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreReport {
    /// Native sessions inserted for documents that matched.
    pub restored_sessions: usize,
    /// Native page visits inserted for those sessions.
    pub restored_visits: usize,
    /// External readings inserted for matched documents.
    pub restored_external_readings: usize,
    /// Documents from the backup matched by stable identity.
    pub matched_documents: usize,
    /// Documents from the backup whose stable identity is not in the library now.
    pub skipped_documents: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryBackupFile {
    format: u32,
    created_at: i64,
    documents: Vec<BackupDocument>,
    sessions: Vec<BackupSession>,
    visits: Vec<BackupVisit>,
    external_readings: Vec<BackupExternalReading>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupDocument {
    file_id_kind: Option<String>,
    volume_id: Option<String>,
    file_index: Option<String>,
    content_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupSession {
    document: usize,
    started_at: i64,
    ended_at: i64,
    active_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupVisit {
    session: usize,
    page: u32,
    observed_at: i64,
    visible_ms: i64,
    #[serde(default)]
    required_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupExternalReading {
    document: usize,
    read_at: i64,
    source: String,
    confidence: String,
}

struct RawSession {
    id: i64,
    doc_id: i64,
    started_at: i64,
    ended_at: i64,
    active_ms: i64,
}

struct RawVisit {
    id: i64,
    session_id: i64,
    page: i64,
    observed_at: i64,
    visible_ms: i64,
    required_ms: Option<i64>,
}

struct RawExternalReading {
    doc_id: i64,
    read_at: i64,
    source: String,
    confidence: String,
}

struct ExistingSession {
    id: i64,
    used: bool,
    visits: HashMap<VisitKey, usize>,
}

fn visits_include(big: &HashMap<VisitKey, usize>, small: &HashMap<VisitKey, usize>) -> bool {
    small
        .iter()
        .all(|(key, count)| big.get(key).copied().unwrap_or(0) >= *count)
}

fn visit_overlap(left: &HashMap<VisitKey, usize>, right: &HashMap<VisitKey, usize>) -> usize {
    left.iter()
        .map(|(key, count)| (*count).min(right.get(key).copied().unwrap_or(0)))
        .sum()
}

impl Store {
    /// Writes a new version-1 backup of the current history and returns its description.
    ///
    /// The snapshot contains the documents referenced by current history, their stable identity
    /// columns, all native sessions and visits (with `required_ms`) and all external readings.
    /// Progress rows are not read or written. The file is written to a temporary file in the same
    /// directory and atomically renamed, with a unique timestamped id.
    pub fn create_history_backup(&self) -> Result<HistoryBackupInfo, MirkError> {
        let (info, _path) = self.write_history_backup()?;
        Ok(info)
    }

    /// Lists every valid history backup, newest first.
    ///
    /// A missing backup directory is an empty list. Files in the directory that are not this
    /// build's backup names, and files whose contents are corrupt or use an unsupported format,
    /// are skipped rather than listed.
    pub fn list_history_backups(&self) -> Result<Vec<HistoryBackupInfo>, MirkError> {
        let directory = self.history_backup_directory()?;
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(MirkError::Storage(format!(
                    "failed to read history backup directory `{}`: {error}",
                    directory.display()
                )))
            }
        };

        let mut entries_with_order: Vec<(i64, u64, HistoryBackupInfo)> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                MirkError::Storage(format!(
                    "failed to read a history backup directory entry: {error}"
                ))
            })?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Ok((_seconds, sequence)) = parse_backup_id(&name) else {
                continue;
            };
            let Ok(backup) = read_and_validate_backup(&path, &name) else {
                continue;
            };
            let info = info_from_backup(name, &backup);
            entries_with_order.push((info.created_at, sequence, info));
        }

        entries_with_order.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| right.1.cmp(&left.1))
                .then_with(|| right.2.id.cmp(&left.2.id))
        });
        Ok(entries_with_order
            .into_iter()
            .map(|(_, _, info)| info)
            .collect())
    }

    /// Creates a backup first, then clears all native reading history and external readings.
    ///
    /// If the backup cannot be written, nothing is cleared. The clear itself is one transaction:
    /// page visits, native sessions and external readings are removed; progress rows (including
    /// their order and zoom), folders, settings and documents are untouched.
    pub fn clear_history(&self) -> Result<HistoryBackupInfo, MirkError> {
        let (info, _path) = self.write_history_backup()?;
        let transaction = self
            .connection
            .unchecked_transaction()
            .map_err(storage_error)?;
        transaction
            .execute("DELETE FROM page_visits", [])
            .map_err(storage_error)?;
        transaction
            .execute("DELETE FROM reading_sessions", [])
            .map_err(storage_error)?;
        transaction
            .execute("DELETE FROM external_readings", [])
            .map_err(storage_error)?;
        transaction.commit().map_err(storage_error)?;
        Ok(info)
    }

    /// Restores one backup by merging it into current reading history after validating it fully.
    ///
    /// The backup is parsed and validated before any mutation. Existing documents are matched by
    /// stable identity (file id or content hash); documents absent now are skipped and counted in
    /// [`RestoreReport`]. One transaction inserts only the backup sessions, visits and external
    /// readings missing from current history: existing history is never deleted or updated, and a
    /// repeated restore of the same backup is idempotent. A corrupt, unsupported or invalid backup,
    /// or a failed transaction, leaves current history, positions and backups as they were.
    /// Restoring never writes an automatic backup; only clearing does. Progress rows and zoom are
    /// never touched.
    pub fn restore_history_backup(&self, id: &str) -> Result<RestoreReport, MirkError> {
        let _ = parse_backup_id(id)?;
        let directory = self.history_backup_directory()?;
        let path = directory.join(id);
        if !path.is_file() {
            return Err(invalid_input(
                "backup_id",
                id,
                "an existing history backup id",
            ));
        }
        let backup = read_and_validate_backup(&path, id)?;

        let mut document_map = Vec::with_capacity(backup.documents.len());
        let mut matched_documents = 0usize;
        let mut skipped_documents = 0usize;
        for document in &backup.documents {
            let matched = self.match_backup_document(document)?;
            if matched.is_some() {
                matched_documents += 1;
            } else {
                skipped_documents += 1;
            }
            document_map.push(matched);
        }

        let (restored_sessions, restored_visits, restored_external_readings) =
            self.apply_restore(&backup, &document_map)?;
        Ok(RestoreReport {
            restored_sessions,
            restored_visits,
            restored_external_readings,
            matched_documents,
            skipped_documents,
        })
    }

    /// Deletes exactly one backup file after validating its id.
    ///
    /// Unsafe ids (anything but a single generated backup file name), missing backups and
    /// non-file entries are refused; no other file in the backup directory is removed.
    pub fn delete_history_backup(&self, id: &str) -> Result<(), MirkError> {
        let _ = parse_backup_id(id)?;
        let directory = self.history_backup_directory()?;
        let path = directory.join(id);
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) => {
                if metadata.is_dir() {
                    return Err(invalid_input(
                        "backup_id",
                        id,
                        "an existing history backup file",
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(invalid_input(
                    "backup_id",
                    id,
                    "an existing history backup id",
                ))
            }
            Err(error) => {
                return Err(MirkError::Storage(format!(
                    "failed to inspect history backup `{id}`: {error}"
                )))
            }
        }
        std::fs::remove_file(&path).map_err(|error| {
            MirkError::Storage(format!("failed to delete history backup `{id}`: {error}"))
        })
    }

    fn history_backup_directory(&self) -> Result<PathBuf, MirkError> {
        let Some(directory) = self.data_directory() else {
            return Err(invalid_input(
                "data_directory",
                "none",
                "a store opened from a file",
            ));
        };
        Ok(directory.join(HISTORY_BACKUP_DIR))
    }

    fn write_history_backup(&self) -> Result<(HistoryBackupInfo, PathBuf), MirkError> {
        let directory = self.history_backup_directory()?;
        let created_at = unix_now();
        let backup = self.snapshot_history(created_at)?;
        let bytes = serde_json::to_vec_pretty(&backup).map_err(|error| {
            MirkError::Storage(format!("failed to serialize history backup: {error}"))
        })?;
        std::fs::create_dir_all(&directory).map_err(|error| {
            MirkError::Storage(format!(
                "failed to create history backup directory `{}`: {error}",
                directory.display()
            ))
        })?;

        let mut sequence: u64 = 0;
        let id = loop {
            let candidate =
                format!("{HISTORY_BACKUP_PREFIX}{created_at}-{sequence}{HISTORY_BACKUP_SUFFIX}");
            if !directory.join(&candidate).exists() {
                break candidate;
            }
            sequence = sequence.checked_add(1).ok_or_else(|| {
                MirkError::Storage("history backup sequence overflow".to_string())
            })?;
        };
        let path = directory.join(&id);
        write_atomic(&directory, &path, &bytes)?;
        let info = info_from_backup(id, &backup);
        Ok((info, path))
    }

    fn snapshot_history(&self, created_at: i64) -> Result<HistoryBackupFile, MirkError> {
        let raw_sessions = {
            let mut statement = self
                .connection
                .prepare(
                    "SELECT id, doc_id, started_at, ended_at, active_ms \
                     FROM reading_sessions ORDER BY id",
                )
                .map_err(storage_error)?;
            let rows = statement
                .query_map([], |row| {
                    Ok(RawSession {
                        id: row.get(0)?,
                        doc_id: row.get(1)?,
                        started_at: row.get(2)?,
                        ended_at: row.get(3)?,
                        active_ms: row.get(4)?,
                    })
                })
                .map_err(storage_error)?;
            let mut sessions = Vec::new();
            for row in rows {
                sessions.push(row.map_err(storage_error)?);
            }
            sessions
        };
        let raw_visits = {
            let mut statement = self
                .connection
                .prepare(
                    "SELECT id, session_id, page, observed_at, visible_ms, required_ms \
                     FROM page_visits ORDER BY id",
                )
                .map_err(storage_error)?;
            let rows = statement
                .query_map([], |row| {
                    Ok(RawVisit {
                        id: row.get(0)?,
                        session_id: row.get(1)?,
                        page: row.get(2)?,
                        observed_at: row.get(3)?,
                        visible_ms: row.get(4)?,
                        required_ms: row.get(5)?,
                    })
                })
                .map_err(storage_error)?;
            let mut visits = Vec::new();
            for row in rows {
                visits.push(row.map_err(storage_error)?);
            }
            visits
        };
        let raw_external = {
            let mut statement = self
                .connection
                .prepare(
                    "SELECT doc_id, read_at, source, confidence \
                     FROM external_readings ORDER BY id",
                )
                .map_err(storage_error)?;
            let rows = statement
                .query_map([], |row| {
                    Ok(RawExternalReading {
                        doc_id: row.get(0)?,
                        read_at: row.get(1)?,
                        source: row.get(2)?,
                        confidence: row.get(3)?,
                    })
                })
                .map_err(storage_error)?;
            let mut readings = Vec::new();
            for row in rows {
                readings.push(row.map_err(storage_error)?);
            }
            readings
        };

        let mut referenced_documents = BTreeSet::new();
        for session in &raw_sessions {
            referenced_documents.insert(session.doc_id);
        }
        for reading in &raw_external {
            referenced_documents.insert(reading.doc_id);
        }

        let mut documents = Vec::with_capacity(referenced_documents.len());
        let mut document_index: HashMap<i64, usize> = HashMap::new();
        {
            let mut statement = self
                .connection
                .prepare(
                    "SELECT file_id_kind, volume_id, file_index, content_hash, path \
                     FROM documents WHERE id = ?1",
                )
                .map_err(storage_error)?;
            for doc_id in referenced_documents {
                let row = statement
                    .query_row(params![doc_id], |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, Option<String>>(2)?,
                            row.get::<_, Option<String>>(3)?,
                            row.get::<_, String>(4)?,
                        ))
                    })
                    .optional()
                    .map_err(storage_error)?;
                let Some((file_id_kind, volume_id, file_index, content_hash, path)) = row else {
                    return Err(MirkError::Storage(format!(
                        "history snapshot references missing document {doc_id}"
                    )));
                };
                document_index.insert(doc_id, documents.len());
                documents.push(BackupDocument {
                    file_id_kind,
                    volume_id,
                    file_index,
                    content_hash,
                    path: Some(path),
                });
            }
        }

        let mut sessions = Vec::with_capacity(raw_sessions.len());
        let mut session_index: HashMap<i64, usize> = HashMap::new();
        for session in raw_sessions {
            let document = *document_index.get(&session.doc_id).ok_or_else(|| {
                MirkError::Storage(format!(
                    "history snapshot has session {} for missing document {}",
                    session.id, session.doc_id
                ))
            })?;
            session_index.insert(session.id, sessions.len());
            sessions.push(BackupSession {
                document,
                started_at: session.started_at,
                ended_at: session.ended_at,
                active_ms: session.active_ms,
            });
        }

        let mut visits = Vec::with_capacity(raw_visits.len());
        for visit in raw_visits {
            let session = *session_index.get(&visit.session_id).ok_or_else(|| {
                MirkError::Storage(format!(
                    "history snapshot has visit {} for missing session {}",
                    visit.id, visit.session_id
                ))
            })?;
            let page = u32::try_from(visit.page).map_err(|_| {
                MirkError::Storage(format!("stored page {} is not a page number", visit.page))
            })?;
            visits.push(BackupVisit {
                session,
                page,
                observed_at: visit.observed_at,
                visible_ms: visit.visible_ms,
                required_ms: visit.required_ms,
            });
        }

        let mut external_readings = Vec::with_capacity(raw_external.len());
        for reading in raw_external {
            let document = *document_index.get(&reading.doc_id).ok_or_else(|| {
                MirkError::Storage(format!(
                    "history snapshot has external reading for missing document {}",
                    reading.doc_id
                ))
            })?;
            external_readings.push(BackupExternalReading {
                document,
                read_at: reading.read_at,
                source: reading.source,
                confidence: reading.confidence,
            });
        }

        Ok(HistoryBackupFile {
            format: HISTORY_BACKUP_FORMAT,
            created_at,
            documents,
            sessions,
            visits,
            external_readings,
        })
    }

    fn match_backup_document(&self, document: &BackupDocument) -> Result<Option<i64>, MirkError> {
        let Some(kind) = document.file_id_kind.as_deref() else {
            // Without stable identity there is nothing to match a current document by; the path is
            // diagnostic only and is never used as identity.
            return Ok(None);
        };
        let identity = decode_identity(
            Some(kind),
            document.volume_id.as_deref(),
            document.file_index.as_deref(),
            document.content_hash.as_deref(),
        )?
        .ok_or_else(|| {
            MirkError::Storage("history backup document identity kind is missing".to_string())
        })?;
        self.find_id_by_identity(&identity)
    }

    fn apply_restore(
        &self,
        backup: &HistoryBackupFile,
        document_map: &[Option<i64>],
    ) -> Result<(usize, usize, usize), MirkError> {
        let transaction = self
            .connection
            .unchecked_transaction()
            .map_err(storage_error)?;

        let mut sessions: Vec<ExistingSession> = Vec::new();
        let mut sessions_by_meta: HashMap<SessionKey, Vec<usize>> = HashMap::new();
        let mut session_index: HashMap<i64, usize> = HashMap::new();
        {
            let mut statement = transaction
                .prepare(
                    "SELECT id, doc_id, started_at, ended_at, active_ms \
                     FROM reading_sessions ORDER BY id",
                )
                .map_err(storage_error)?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                })
                .map_err(storage_error)?;
            for row in rows {
                let (id, doc_id, started_at, ended_at, active_ms) = row.map_err(storage_error)?;
                let index = sessions.len();
                sessions.push(ExistingSession {
                    id,
                    used: false,
                    visits: HashMap::new(),
                });
                session_index.insert(id, index);
                sessions_by_meta
                    .entry((doc_id, started_at, ended_at, active_ms))
                    .or_default()
                    .push(index);
            }
        }
        {
            let mut statement = transaction
                .prepare(
                    "SELECT session_id, page, observed_at, visible_ms, required_ms \
                     FROM page_visits ORDER BY id",
                )
                .map_err(storage_error)?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                    ))
                })
                .map_err(storage_error)?;
            for row in rows {
                let (session_id, page, observed, visible, required) = row.map_err(storage_error)?;
                if let Some(index) = session_index.get(&session_id) {
                    *sessions[*index]
                        .visits
                        .entry((page, observed, visible, required))
                        .or_insert(0) += 1;
                }
            }
        }

        let mut existing_external: HashMap<(i64, i64, String, Confidence), usize> = HashMap::new();
        {
            let mut statement = transaction
                .prepare("SELECT doc_id, read_at, source, confidence FROM external_readings")
                .map_err(storage_error)?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(storage_error)?;
            for row in rows {
                let (doc_id, read_at, source, confidence) = row.map_err(storage_error)?;
                let confidence = parse_confidence(&confidence)?;
                *existing_external
                    .entry((doc_id, read_at, source, confidence))
                    .or_insert(0) += 1;
            }
        }

        let mut visits_by_session: Vec<Vec<&BackupVisit>> = vec![Vec::new(); backup.sessions.len()];
        for visit in &backup.visits {
            visits_by_session[visit.session].push(visit);
        }

        let mut restored_sessions = 0usize;
        let mut restored_visits = 0usize;
        for (session_index, session) in backup.sessions.iter().enumerate() {
            let Some(doc_id) = document_map[session.document] else {
                continue;
            };
            let session_key = (
                doc_id,
                session.started_at,
                session.ended_at,
                session.active_ms,
            );
            let mut required: HashMap<VisitKey, usize> = HashMap::new();
            for visit in &visits_by_session[session_index] {
                *required
                    .entry((
                        i64::from(visit.page),
                        visit.observed_at,
                        visit.visible_ms,
                        visit.required_ms,
                    ))
                    .or_insert(0) += 1;
            }
            let matched = sessions_by_meta.get(&session_key).and_then(|indexes| {
                indexes
                    .iter()
                    .copied()
                    .filter(|index| !sessions[*index].used)
                    .filter(|index| {
                        let visits = &sessions[*index].visits;
                        visits_include(visits, &required) || visits_include(&required, visits)
                    })
                    .max_by_key(|index| visit_overlap(&sessions[*index].visits, &required))
            });
            if let Some(index) = matched {
                sessions[index].used = true;
                let session_id = sessions[index].id;
                for (key, count) in required {
                    let existing = sessions[index].visits.get(&key).copied().unwrap_or(0);
                    for _ in existing..count {
                        transaction
                            .execute(
                                "INSERT INTO page_visits \
                                 (doc_id, session_id, page, observed_at, visible_ms, required_ms) \
                                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                                params![doc_id, session_id, key.0, key.1, key.2, key.3],
                            )
                            .map_err(storage_error)?;
                        restored_visits += 1;
                    }
                }
                continue;
            }
            transaction
                .execute(
                    "INSERT INTO reading_sessions (doc_id, started_at, ended_at, active_ms) \
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        doc_id,
                        session.started_at,
                        session.ended_at,
                        session.active_ms
                    ],
                )
                .map_err(storage_error)?;
            restored_sessions += 1;
            let session_id = transaction.last_insert_rowid();
            for (key, count) in required {
                for _ in 0..count {
                    transaction
                        .execute(
                            "INSERT INTO page_visits \
                             (doc_id, session_id, page, observed_at, visible_ms, required_ms) \
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                            params![doc_id, session_id, key.0, key.1, key.2, key.3],
                        )
                        .map_err(storage_error)?;
                    restored_visits += 1;
                }
            }
        }

        let mut restored_external_readings = 0usize;
        for reading in &backup.external_readings {
            let Some(doc_id) = document_map[reading.document] else {
                continue;
            };
            let confidence = parse_confidence(&reading.confidence)?;
            let reading_key = (doc_id, reading.read_at, reading.source.clone(), confidence);
            if let Some(available) = existing_external.get_mut(&reading_key) {
                if *available > 0 {
                    *available -= 1;
                    continue;
                }
            }
            transaction
                .execute(
                    "INSERT INTO external_readings (doc_id, read_at, source, confidence) \
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        doc_id,
                        reading.read_at,
                        reading.source.as_str(),
                        confidence_id(confidence)
                    ],
                )
                .map_err(storage_error)?;
            restored_external_readings += 1;
        }

        transaction.commit().map_err(storage_error)?;
        Ok((
            restored_sessions,
            restored_visits,
            restored_external_readings,
        ))
    }
}

fn parse_backup_id(id: &str) -> Result<(i64, u64), MirkError> {
    let invalid = || {
        invalid_input(
            "backup_id",
            id,
            "a history backup id such as history-1700000000-0.json",
        )
    };
    let stem = id
        .strip_prefix(HISTORY_BACKUP_PREFIX)
        .and_then(|rest| rest.strip_suffix(HISTORY_BACKUP_SUFFIX))
        .ok_or_else(invalid)?;
    let (seconds, sequence) = stem.split_once('-').ok_or_else(invalid)?;
    if seconds.is_empty()
        || sequence.is_empty()
        || !seconds.bytes().all(|byte| byte.is_ascii_digit())
        || !sequence.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(invalid());
    }
    let seconds = seconds.parse::<i64>().map_err(|_| invalid())?;
    let sequence = sequence.parse::<u64>().map_err(|_| invalid())?;
    Ok((seconds, sequence))
}

fn read_and_validate_backup(path: &Path, id: &str) -> Result<HistoryBackupFile, MirkError> {
    let bytes = std::fs::read(path).map_err(|error| {
        MirkError::Storage(format!("failed to read history backup `{id}`: {error}"))
    })?;
    let backup: HistoryBackupFile = serde_json::from_slice(&bytes).map_err(|error| {
        MirkError::Storage(format!("history backup `{id}` is not valid JSON: {error}"))
    })?;
    validate_backup(&backup)?;
    Ok(backup)
}

fn validate_backup(backup: &HistoryBackupFile) -> Result<(), MirkError> {
    if backup.format != HISTORY_BACKUP_FORMAT {
        return Err(MirkError::Storage(format!(
            "unsupported history backup format {}; expected {}",
            backup.format, HISTORY_BACKUP_FORMAT
        )));
    }
    if backup.created_at < 0 {
        return Err(MirkError::Storage(format!(
            "history backup created_at {} is negative",
            backup.created_at
        )));
    }
    for (index, document) in backup.documents.iter().enumerate() {
        validate_backup_document(index, document)?;
    }
    for (index, session) in backup.sessions.iter().enumerate() {
        if session.document >= backup.documents.len() {
            return Err(MirkError::Storage(format!(
                "history backup session {index} references missing document {}",
                session.document
            )));
        }
        if session.started_at < 0 || session.ended_at < 0 || session.active_ms < 0 {
            return Err(MirkError::Storage(format!(
                "history backup session {index} has a negative timestamp or duration"
            )));
        }
    }
    for (index, visit) in backup.visits.iter().enumerate() {
        if visit.session >= backup.sessions.len() {
            return Err(MirkError::Storage(format!(
                "history backup visit {index} references missing session {}",
                visit.session
            )));
        }
        if visit.observed_at < 0 || visit.visible_ms < 0 {
            return Err(MirkError::Storage(format!(
                "history backup visit {index} has a negative timestamp or duration"
            )));
        }
        if let Some(required_ms) = visit.required_ms {
            if required_ms < 0 {
                return Err(MirkError::Storage(format!(
                    "history backup visit {index} has a negative required_ms"
                )));
            }
        }
    }
    for (index, reading) in backup.external_readings.iter().enumerate() {
        if reading.document >= backup.documents.len() {
            return Err(MirkError::Storage(format!(
                "history backup external reading {index} references missing document {}",
                reading.document
            )));
        }
        if reading.read_at < 0 {
            return Err(MirkError::Storage(format!(
                "history backup external reading {index} has a negative read_at"
            )));
        }
        validate_external_source(&reading.source).map_err(|error| {
            MirkError::Storage(format!(
                "history backup external reading {index} has invalid source: {error}"
            ))
        })?;
        parse_confidence(&reading.confidence).map_err(|error| {
            MirkError::Storage(format!(
                "history backup external reading {index} has invalid confidence: {error}"
            ))
        })?;
    }
    Ok(())
}

fn validate_backup_document(index: usize, document: &BackupDocument) -> Result<(), MirkError> {
    match document.file_id_kind.as_deref() {
        None => {
            if document.volume_id.is_some()
                || document.file_index.is_some()
                || document.content_hash.is_some()
            {
                return Err(MirkError::Storage(format!(
                    "history backup document {index} has identity fields without a kind"
                )));
            }
        }
        Some(kind @ ("posix" | "windows")) => {
            if document.content_hash.is_some() {
                return Err(MirkError::Storage(format!(
                    "history backup document {index} has content_hash for a {kind} identity"
                )));
            }
            let _ = decode_identity(
                Some(kind),
                document.volume_id.as_deref(),
                document.file_index.as_deref(),
                None,
            )?;
        }
        Some("content-hash") => {
            if document.volume_id.is_some() || document.file_index.is_some() {
                return Err(MirkError::Storage(format!(
                    "history backup document {index} has volume/index fields for a content-hash identity"
                )));
            }
            let _ = decode_identity(
                Some("content-hash"),
                None,
                None,
                document.content_hash.as_deref(),
            )?;
        }
        Some(other) => {
            return Err(MirkError::Storage(format!(
                "unknown file identity kind `{other}`"
            )))
        }
    }
    Ok(())
}

fn validate_external_source(source: &str) -> Result<(), MirkError> {
    if source == "native" {
        return Err(MirkError::Storage(
            "native is not an external reading source".to_string(),
        ));
    }
    if source.trim().is_empty() {
        return Err(MirkError::Storage(
            "source must be a non-empty provider id or manual".to_string(),
        ));
    }
    Ok(())
}

fn info_from_backup(id: String, backup: &HistoryBackupFile) -> HistoryBackupInfo {
    HistoryBackupInfo {
        id,
        created_at: backup.created_at,
        document_count: backup.documents.len(),
        session_count: backup.sessions.len(),
        visit_count: backup.visits.len(),
        external_reading_count: backup.external_readings.len(),
    }
}

fn write_atomic(directory: &Path, target: &Path, bytes: &[u8]) -> Result<(), MirkError> {
    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let (temporary, mut file) = loop {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = directory.join(format!(
            ".history-backup-{}-{sequence}.tmp",
            std::process::id()
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(MirkError::Storage(format!(
                    "failed to create temporary history backup: {error}"
                )))
            }
        }
    };
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(MirkError::Storage(format!(
            "failed to write history backup: {error}"
        )));
    }
    drop(file);
    if let Err(error) = std::fs::rename(&temporary, target) {
        let _ = std::fs::remove_file(&temporary);
        return Err(MirkError::Storage(format!(
            "failed to finalize history backup `{}`: {error}",
            target.display()
        )));
    }
    Ok(())
}
