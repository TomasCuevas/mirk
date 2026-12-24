//! Behavior tests for writing, restoring and re-importing PDF file metadata (S2–S5).

use std::fs;
use std::path::{Path, PathBuf};

use mirk_app::commands::{
    covers_directory, restore_file_metadata, set_cover_page, set_document_naming,
    write_file_metadata,
};
use mirk_core::{CoverSource, Document, FileId, FileIdentity, MirkError};
use mirk_scan::pdf_write::{
    read_file_metadata, sha256_file, write_file_metadata as write_pdf_metadata, FileMetadata,
    MirkCover,
};
use mirk_scan::Scanner;
use mirk_store::Store;

const INFO_FIXTURE: &[u8] = include_bytes!("../../mirk-scan/tests/fixtures/with-info-metadata.pdf");
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const PNG_SIGNATURE_DATA_URL: &str = "data:image/png;base64,iVBORw0KGgo=";

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("mirk-pdf-metadata-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create the temporary directory");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// A minimal one-page PDF. `fourth_object` adds a fourth object used by the signed and encrypted
/// fixtures; `trailer_extra` appends trailer entries such as `/Encrypt 4 0 R`.
fn minimal_pdf(fourth_object: Option<&str>, trailer_extra: &str) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>".to_string(),
    ];
    if let Some(body) = fourth_object {
        objects.push(body.to_string());
    }

    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }

    let xref_offset = bytes.len();
    bytes.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    bytes.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R {trailer_extra}>>\nstartxref\n{xref_offset}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    bytes
}

fn signed_pdf() -> Vec<u8> {
    minimal_pdf(Some("<< /Type /Sig /ByteRange [0 0 0 0] >>"), "")
}

fn encrypted_pdf() -> Vec<u8> {
    minimal_pdf(
        Some(
            "<< /Filter /Standard /V 1 /R 2 /O <00000000000000000000000000000000> \
             /U <00000000000000000000000000000000> /P -4 >>",
        ),
        "/Encrypt 4 0 R ",
    )
}

fn fixture_with_metadata(label: &str, metadata: &FileMetadata) -> (TempDir, Store, i64, PathBuf) {
    let dir = TempDir::new(label);
    let path = dir.path.join("work.pdf");
    fs::write(&path, minimal_pdf(None, "")).expect("write the PDF fixture");
    if *metadata
        != (FileMetadata {
            title: None,
            author: None,
            cover: None,
        })
    {
        write_pdf_metadata(&path, metadata).expect("write the fixture metadata");
    }
    let store = Store::open(dir.path.join("mirk.sqlite3")).expect("open the store");
    let id = store
        .upsert_document(&Document::new(path.clone()))
        .expect("insert the document");
    (dir, store, id, path)
}

#[test]
fn writing_updates_pdf_and_document_facts_and_keeps_first_originals() {
    let original = FileMetadata {
        title: Some("File Title".to_string()),
        author: Some("File Author".to_string()),
        cover: Some(MirkCover::Page(2)),
    };
    let (dir, store, id, path) = fixture_with_metadata("write-updates", &original);
    let hash_before = sha256_file(&path).expect("hash the fixture");

    set_document_naming(
        &store,
        id,
        Some("App Title"),
        Some(vec!["Ada".to_string(), "Alan".to_string()]),
    )
    .expect("save the app title and authors");
    let covers = covers_directory(&dir.path);
    fs::create_dir_all(&covers).expect("create the covers directory");
    let cover_name = format!("{id}-cover.png");
    fs::write(covers.join(&cover_name), PNG_SIGNATURE).expect("write the cover image");
    store
        .set_cover_image(id, Some(&cover_name))
        .expect("set the image cover");

    write_file_metadata(&store, id, &dir.path).expect("write the file metadata");

    let written = read_file_metadata(&path).expect("read the written metadata");
    assert_eq!(
        written,
        FileMetadata {
            title: Some("App Title".to_string()),
            author: Some("Ada, Alan".to_string()),
            cover: Some(MirkCover::Image {
                data_url: PNG_SIGNATURE_DATA_URL.to_string(),
            }),
        }
    );
    let record = store
        .document_by_id(id)
        .expect("read")
        .expect("the document");
    assert_eq!(record.document.title.as_deref(), Some("App Title"));
    assert_eq!(record.document.author.as_deref(), Some("Ada, Alan"));

    let first_written_hash = sha256_file(&path).expect("hash the written file");
    let stored = store
        .file_original(id)
        .expect("read originals")
        .expect("originals recorded");
    assert_eq!(stored.title, original.title);
    assert_eq!(stored.author, original.author);
    assert_eq!(stored.cover_page, Some(2));
    assert_eq!(stored.cover_source, Some(CoverSource::Page));
    assert_eq!(stored.cover_image, None);
    assert_eq!(stored.original_sha256, hash_before);
    assert_eq!(stored.written_sha256, first_written_hash);
    assert!(stored.edited_at > 0);

    // A second edit keeps the first originals and advances only the written hash and timestamp.
    set_document_naming(
        &store,
        id,
        Some("Second Title"),
        Some(vec!["Ada".to_string()]),
    )
    .expect("save the second naming");
    set_cover_page(&store, id, Some(3)).expect("choose a page cover");
    write_file_metadata(&store, id, &dir.path).expect("write the second edit");

    let second_hash = sha256_file(&path).expect("hash the second write");
    assert_ne!(second_hash, first_written_hash);
    let after_second = store
        .file_original(id)
        .expect("read originals")
        .expect("originals still recorded");
    assert_eq!(after_second.title, original.title);
    assert_eq!(after_second.author, original.author);
    assert_eq!(after_second.cover_page, Some(2));
    assert_eq!(after_second.cover_source, Some(CoverSource::Page));
    assert_eq!(after_second.original_sha256, hash_before);
    assert_eq!(after_second.written_sha256, second_hash);
    assert_eq!(
        read_file_metadata(&path).expect("read the second write"),
        FileMetadata {
            title: Some("Second Title".to_string()),
            author: Some("Ada".to_string()),
            cover: Some(MirkCover::Page(3)),
        }
    );
}

#[test]
fn restoring_rewrites_the_original_metadata_and_deletes_the_originals_row() {
    let original = FileMetadata {
        title: Some("Original Title".to_string()),
        author: Some("Original Author".to_string()),
        cover: Some(MirkCover::Page(1)),
    };
    let (dir, store, id, path) = fixture_with_metadata("restore-original", &original);
    set_document_naming(
        &store,
        id,
        Some("Changed Title"),
        Some(vec!["Changed Author".to_string()]),
    )
    .expect("save changed naming");
    set_cover_page(&store, id, Some(4)).expect("change the cover page");
    write_file_metadata(&store, id, &dir.path).expect("write the change");
    assert_ne!(read_file_metadata(&path).expect("read"), original);

    restore_file_metadata(&store, id, &dir.path).expect("restore the original metadata");

    assert_eq!(
        read_file_metadata(&path).expect("read restored metadata"),
        original
    );
    let record = store.document_by_id(id).expect("read").expect("document");
    assert_eq!(record.document.title.as_deref(), Some("Original Title"));
    assert_eq!(record.document.author.as_deref(), Some("Original Author"));
    assert_eq!(
        store.file_original(id).expect("read originals"),
        None,
        "a successful revert removes the originals row"
    );

    // With the originals gone, a second revert is refused as an invalid input.
    let failure =
        restore_file_metadata(&store, id, &dir.path).expect_err("nothing left to restore");
    assert!(
        matches!(&failure, MirkError::InvalidInput { expected, .. } if expected.contains("no original file metadata recorded")),
        "got {failure:?}"
    );
}

#[test]
fn restoring_a_file_that_had_no_metadata_clears_the_mirk_keys() {
    let (dir, store, id, path) = fixture_with_metadata(
        "restore-empty",
        &FileMetadata {
            title: None,
            author: None,
            cover: None,
        },
    );
    set_document_naming(
        &store,
        id,
        Some("Temporary Title"),
        Some(vec!["Temporary Author".to_string()]),
    )
    .expect("save naming");
    write_file_metadata(&store, id, &dir.path).expect("write metadata");

    restore_file_metadata(&store, id, &dir.path).expect("restore empty metadata");

    assert_eq!(
        read_file_metadata(&path).expect("read restored metadata"),
        FileMetadata {
            title: None,
            author: None,
            cover: None,
        }
    );
    let record = store.document_by_id(id).expect("read").expect("document");
    assert_eq!(record.document.title, None);
    assert_eq!(record.document.author, None);
    assert_eq!(store.file_original(id).expect("read originals"), None);
}

#[test]
fn a_file_changed_outside_mirk_refuses_both_write_and_restore_without_changes() {
    let original = FileMetadata {
        title: Some("Before".to_string()),
        author: None,
        cover: Some(MirkCover::Page(1)),
    };
    let (dir, store, id, path) = fixture_with_metadata("hash-mismatch", &original);
    write_file_metadata(&store, id, &dir.path).expect("first write");
    let record_before = store.document_by_id(id).expect("read").expect("document");
    let originals_before = store.file_original(id).expect("read originals");

    let external_bytes = b"%PDF-1.4\n% changed outside Mirk\n".to_vec();
    fs::write(&path, &external_bytes).expect("change the file externally");

    let write_failure =
        write_file_metadata(&store, id, &dir.path).expect_err("a changed file refuses a write");
    assert!(
        matches!(&write_failure, MirkError::InvalidInput { expected, .. } if expected.contains("changed outside Mirk") && expected.contains("nothing was modified")),
        "got {write_failure:?}"
    );
    assert_eq!(fs::read(&path).expect("read"), external_bytes);
    assert_eq!(
        store.document_by_id(id).expect("read"),
        Some(record_before.clone())
    );
    assert_eq!(store.file_original(id).expect("read"), originals_before);

    let restore_failure =
        restore_file_metadata(&store, id, &dir.path).expect_err("a changed file refuses a restore");
    assert!(
        matches!(&restore_failure, MirkError::InvalidInput { .. }),
        "got {restore_failure:?}"
    );
    assert_eq!(fs::read(&path).expect("read"), external_bytes);
    assert_eq!(store.document_by_id(id).expect("read"), Some(record_before));
    assert_eq!(store.file_original(id).expect("read"), originals_before);
}

#[test]
fn encrypted_and_signed_files_are_refused_leaving_file_and_database_unchanged() {
    for (label, bytes) in [("encrypted", encrypted_pdf()), ("signed", signed_pdf())] {
        let dir = TempDir::new(&format!("refuse-{label}"));
        let path = dir.path.join("work.pdf");
        fs::write(&path, &bytes).expect("write the refusal fixture");
        let store = Store::open(dir.path.join("mirk.sqlite3")).expect("open store");
        let mut document = Document::new(path.clone());
        document.title = Some("Stored Title".to_string());
        document.author = Some("Stored Author".to_string());
        let id = store.upsert_document(&document).expect("insert document");
        let record_before = store.document_by_id(id).expect("read").expect("document");

        let failure =
            write_file_metadata(&store, id, &dir.path).expect_err("the file must be refused");
        assert!(
            matches!(&failure, MirkError::InvalidInput { field, .. } if *field == "PDF file"),
            "{label}: got {failure:?}"
        );
        assert_eq!(
            fs::read(&path).expect("read"),
            bytes,
            "{label}: PDF unchanged"
        );
        assert_eq!(
            store.document_by_id(id).expect("read"),
            Some(record_before),
            "{label}: database unchanged"
        );
        assert_eq!(
            store.file_original(id).expect("read originals"),
            None,
            "{label}: no originals recorded"
        );
    }
}

struct PathIdentity;

impl FileIdentity for PathIdentity {
    fn id(&self) -> &'static str {
        "test-path-identity"
    }

    fn identity(&self, path: &Path) -> Result<FileId, MirkError> {
        Ok(FileId::ContentHash(format!("test:{path:?}")))
    }
}

fn write_cover_pdf(path: &Path, cover: MirkCover) {
    fs::write(path, INFO_FIXTURE).expect("write the PDF fixture");
    write_pdf_metadata(
        path,
        &FileMetadata {
            title: Some("Imported Title".to_string()),
            author: Some("Imported Author".to_string()),
            cover: Some(cover),
        },
    )
    .expect("write the fixture cover metadata");
}

#[test]
fn importing_a_pdf_applies_its_mirk_cover_only_when_the_document_is_new() {
    let dir = TempDir::new("import-cover");
    let store = Store::open(dir.path.join("mirk.sqlite3")).expect("open store");
    let library = dir.path.join("library");
    fs::create_dir_all(&library).expect("create library");
    let pdf = library.join("with-cover.pdf");
    write_cover_pdf(
        &pdf,
        MirkCover::Image {
            data_url: PNG_SIGNATURE_DATA_URL.to_string(),
        },
    );

    let identity = PathIdentity;
    let scanner = Scanner::new(&store, &identity);
    let report = scanner.scan(&library).expect("scan the folder");
    assert_eq!(report.counted_count(), 1);

    let file_id = identity.identity(&pdf).expect("identity");
    let record = store
        .find_document_by_identity(&file_id)
        .expect("find")
        .expect("the imported document");
    let expected_name = format!("{}-cover.png", record.id);
    assert_eq!(
        record.document.cover_image.as_deref(),
        Some(expected_name.as_str())
    );
    assert_eq!(record.cover_source, Some(CoverSource::Image));
    assert_eq!(
        fs::read(covers_directory(&dir.path).join(&expected_name)).expect("read imported cover"),
        PNG_SIGNATURE
    );
    assert_eq!(record.document.title.as_deref(), Some("Imported Title"));
    assert_eq!(record.document.author.as_deref(), Some("Imported Author"));

    // On an update of the existing row the cover keys no longer overwrite the reader's choice.
    store
        .set_cover_image(record.id, None)
        .expect("clear the imported cover");
    let second = scanner.scan(&library).expect("scan again");
    assert_eq!(second.counted_count(), 1);
    let updated = store
        .document_by_id(record.id)
        .expect("read")
        .expect("the same document");
    assert_eq!(updated.document.cover_image, None);
    assert_eq!(updated.cover_source, Some(CoverSource::Page));
}

#[test]
fn importing_a_page_cover_works_without_a_data_directory_and_image_covers_are_skipped() {
    let dir = TempDir::new("import-no-data-dir");
    let page_pdf = dir.path.join("page-cover.pdf");
    let image_pdf = dir.path.join("image-cover.pdf");
    write_cover_pdf(&page_pdf, MirkCover::Page(2));
    write_cover_pdf(
        &image_pdf,
        MirkCover::Image {
            data_url: PNG_SIGNATURE_DATA_URL.to_string(),
        },
    );

    let store = Store::open_in_memory().expect("open an in-memory store");
    let identity = PathIdentity;
    let scanner = Scanner::new(&store, &identity);
    let outcome = scanner
        .count_and_persist(&[page_pdf.clone(), image_pdf.clone()])
        .expect("count and persist");
    assert!(
        outcome.failures.is_empty(),
        "no failures: {:?}",
        outcome.failures
    );

    let page_record = store
        .find_document_by_identity(&identity.identity(&page_pdf).expect("identity"))
        .expect("find")
        .expect("page document");
    assert_eq!(page_record.document.cover_page, Some(2));
    assert_eq!(page_record.cover_source, Some(CoverSource::Page));

    let image_record = store
        .find_document_by_identity(&identity.identity(&image_pdf).expect("identity"))
        .expect("find")
        .expect("image document");
    assert_eq!(image_record.document.cover_image, None);
    assert_eq!(image_record.cover_source, None);
}
