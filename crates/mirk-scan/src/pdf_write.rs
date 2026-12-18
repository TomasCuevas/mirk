//! Reading and rewriting a PDF's `/Info` metadata and Mirk's cover keys.

use sha2::{Digest, Sha256};
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The cover stored in a PDF's Mirk-owned Info keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MirkCover {
    /// A zero-based page index rendered as the cover.
    Page(u32),
    /// An embedded cover image encoded as `data:<mime>;base64,<bytes>`.
    Image { data_url: String },
}

/// The file-level metadata this module reads and writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub cover: Option<MirkCover>,
}

/// Why reading, writing or hashing a PDF file metadata block failed.
#[derive(Debug)]
pub enum FileWriteError {
    Encrypted,
    Signed,
    NotPdf(String),
    Io(std::io::Error),
}

impl fmt::Display for FileWriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileWriteError::Encrypted => write!(formatter, "the PDF is encrypted"),
            FileWriteError::Signed => write!(formatter, "the PDF is digitally signed"),
            FileWriteError::NotPdf(reason) => write!(formatter, "the file is not a valid PDF: {reason}"),
            FileWriteError::Io(error) => write!(formatter, "PDF file I/O failed: {error}"),
        }
    }
}

impl std::error::Error for FileWriteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FileWriteError::Io(error) => Some(error),
            _ => None,
        }
    }
}

/// Reads `/Info` title, author and Mirk cover keys from `path`.
pub fn read_file_metadata(path: &Path) -> Result<FileMetadata, FileWriteError> {
    let document = lopdf::Document::load(path).map_err(map_parse_error)?;
    if document.is_encrypted() {
        return Err(FileWriteError::Encrypted);
    }
    Ok(metadata_from_document(&document))
}

/// Writes `/Info` title, author and Mirk cover keys atomically into `path`.
pub fn write_file_metadata(path: &Path, metadata: &FileMetadata) -> Result<(), FileWriteError> {
    let entry_sha256 = sha256_file(path)?;
    let permissions = std::fs::metadata(path).map_err(FileWriteError::Io)?.permissions();
    let mut document = lopdf::Document::load(path).map_err(map_parse_error)?;
    if document.is_encrypted() {
        return Err(FileWriteError::Encrypted);
    }
    if has_active_signature(&document) {
        return Err(FileWriteError::Signed);
    }
    apply_metadata(&mut document, metadata);

    let (temp_path, mut temp_file) = create_temp_file(path)?;
    let written = document.save_to(&mut temp_file).map_err(FileWriteError::Io)
        .and_then(|_| temp_file.sync_all().map_err(FileWriteError::Io));
    drop(temp_file);
    let committed = written
        .and_then(|_| verify_temp_file(&temp_path, metadata))
        .and_then(|_| std::fs::set_permissions(&temp_path, permissions).map_err(FileWriteError::Io))
        .and_then(|_| match sha256_file(path)? {
            current if current == entry_sha256 => Ok(()),
            _ => Err(FileWriteError::Io(io::Error::other("the PDF changed outside Mirk during the write"))),
        })
        .and_then(|_| std::fs::rename(&temp_path, path).map_err(FileWriteError::Io));
    if committed.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    committed?;
    sync_parent_directory(path);
    Ok(())
}

/// Returns the lowercase hex SHA-256 digest of the bytes in `path`, streamed in chunks.
pub fn sha256_file(path: &Path) -> Result<String, FileWriteError> {
    let mut file = File::open(path).map_err(FileWriteError::Io)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(FileWriteError::Io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    const LOWER_HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push(LOWER_HEX[(byte >> 4) as usize] as char);
        hex.push(LOWER_HEX[(byte & 0x0f) as usize] as char);
    }
    Ok(hex)
}

/// Decodes a `data:<mime>;base64,<bytes>` URL into its MIME type and bytes.
///
/// Returns `None` when the URL is malformed or its payload is not valid Base64. The writer's own
/// image cover uses exactly this shape, so an imported `MirkCoverImage` can be decoded without a
/// Base64 dependency.
pub fn decode_data_url(data_url: &str) -> Option<(String, Vec<u8>)> {
    let rest = data_url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    if mime.is_empty() {
        return None;
    }
    Some((mime.to_string(), base64_decode(payload)?))
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        if byte == b'=' {
            break;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        let value = match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'a'..=b'z' => u32::from(byte - b'a') + 26,
            b'0'..=b'9' => u32::from(byte - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
            buffer &= (1u32 << bits) - 1;
        }
    }
    if bits >= 6 {
        return None;
    }
    Some(out)
}

fn map_parse_error(error: lopdf::Error) -> FileWriteError {
    match error {
        lopdf::Error::IO(error) => FileWriteError::Io(error),
        other => FileWriteError::NotPdf(other.to_string()),
    }
}

fn metadata_from_document(document: &lopdf::Document) -> FileMetadata {
    let Some(info) = info_dictionary(document) else {
        return FileMetadata {
            title: None,
            author: None,
            cover: None,
        };
    };
    FileMetadata {
        title: read_text(document, info, b"Title"),
        author: read_text(document, info, b"Author"),
        cover: read_cover(document, info),
    }
}

fn info_dictionary(document: &lopdf::Document) -> Option<&lopdf::Dictionary> {
    let object = document.trailer.get(b"Info").ok()?;
    let (_, resolved) = document.dereference(object).ok()?;
    resolved.as_dict().ok()
}

fn read_text(document: &lopdf::Document, info: &lopdf::Dictionary, key: &[u8]) -> Option<String> {
    let (_, resolved) = document.dereference(info.get(key).ok()?).ok()?;
    lopdf::decode_text_string(resolved).ok()
}

fn read_cover(document: &lopdf::Document, info: &lopdf::Dictionary) -> Option<MirkCover> {
    let image = read_text(document, info, b"MirkCoverSource")
        .filter(|source| source == "image")
        .and_then(|_| read_text(document, info, b"MirkCoverImage"))
        .map(|data_url| MirkCover::Image { data_url });
    if image.is_some() {
        return image;
    }
    info.get(b"MirkCoverPage").ok().and_then(|object| {
        let (_, resolved) = document.dereference(object).ok()?;
        cover_page_from_object(resolved)
    }).map(MirkCover::Page)
}

fn cover_page_from_object(object: &lopdf::Object) -> Option<u32> {
    match object {
        lopdf::Object::Integer(page) => u32::try_from(*page).ok(),
        lopdf::Object::String(..) => lopdf::decode_text_string(object)
            .ok()
            .and_then(|page| page.trim().parse::<u32>().ok()),
        _ => None,
    }
}

/// Whether the parsed document holds an active signature dictionary (parsed objects, so compressed
/// object streams and hex-escaped names are covered and payload text is not mistaken for one).
fn has_active_signature(document: &lopdf::Document) -> bool {
    document.objects.values().any(|object| {
        let dictionary = match object {
            lopdf::Object::Dictionary(dictionary) => dictionary,
            lopdf::Object::Stream(stream) => &stream.dict,
            _ => return false,
        };
        dictionary.has(b"ByteRange")
            || [b"Type".as_slice(), b"FT".as_slice()].iter().any(|key| {
                matches!(dictionary.get(key), Ok(lopdf::Object::Name(name)) if name == b"Sig")
            })
    })
}

fn apply_metadata(document: &mut lopdf::Document, metadata: &FileMetadata) {
    let existing_info = document.trailer.get(b"Info").ok().cloned();
    let (existing_id, mut info) = match existing_info {
        Some(object) => match document.dereference(&object) {
            Ok((id, lopdf::Object::Dictionary(dictionary))) => (id, dictionary.clone()),
            _ => (None, lopdf::Dictionary::new()),
        },
        None => (None, lopdf::Dictionary::new()),
    };

    set_or_remove_text(&mut info, b"Title", metadata.title.as_deref());
    set_or_remove_text(&mut info, b"Author", metadata.author.as_deref());

    match &metadata.cover {
        None => {
            info.remove(b"MirkCoverPage");
            info.remove(b"MirkCoverSource");
            info.remove(b"MirkCoverImage");
        }
        Some(MirkCover::Page(page)) => {
            info.set(b"MirkCoverPage", lopdf::Object::Integer(i64::from(*page)));
            info.remove(b"MirkCoverSource");
            info.remove(b"MirkCoverImage");
        }
        Some(MirkCover::Image { data_url }) => {
            info.remove(b"MirkCoverPage");
            info.set(b"MirkCoverSource", lopdf::text_string("image"));
            info.set(b"MirkCoverImage", lopdf::text_string(data_url));
        }
    }

    if let Some(id) = existing_id {
        document.objects.insert(id, lopdf::Object::Dictionary(info));
    } else {
        let info_id = document.add_object(lopdf::Object::Dictionary(info));
        document.trailer.set("Info", info_id);
    }
}

fn set_or_remove_text(info: &mut lopdf::Dictionary, key: &[u8], value: Option<&str>) {
    match value {
        Some(value) => info.set(key, lopdf::text_string(value)),
        None => {
            info.remove(key);
        }
    }
}

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// Creates a fresh, exclusive sibling temp file: unique name, `create_new` (no symlink following).
fn create_temp_file(path: &Path) -> Result<(PathBuf, File), FileWriteError> {
    let file_name = path.file_name().ok_or_else(|| {
        FileWriteError::Io(io::Error::new(io::ErrorKind::InvalidInput, "the PDF path has no file name"))
    })?;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    for _ in 0..32 {
        let mut temp_name = file_name.to_os_string();
        temp_name.push(format!(".mirk-tmp-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
        let candidate = parent_directory(path).join(temp_name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(FileWriteError::Io(error)),
        }
    }
    Err(FileWriteError::Io(io::Error::new(io::ErrorKind::AlreadyExists, "could not create a unique temporary file next to the PDF")))
}

/// Flushes the parent directory entry so the rename survives power loss (Unix, best effort).
#[cfg(unix)]
fn sync_parent_directory(path: &Path) {
    if let Ok(directory) = File::open(parent_directory(path)) {
        let _ = directory.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent_directory(_path: &Path) {}

fn verify_temp_file(temp_path: &Path, metadata: &FileMetadata) -> Result<(), FileWriteError> {
    lopdf::Document::load(temp_path).map_err(map_parse_error)?;
    let read_back = read_file_metadata(temp_path)?;
    if read_back != *metadata {
        return Err(FileWriteError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "the rewritten PDF did not read back as the requested metadata",
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, text_string, Document, Object};
    use std::path::{Path, PathBuf};

    fn minimal_document() -> Document {
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Integer(200),
                Object::Integer(200),
            ],
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        document
    }

    fn save_pdf(path: &Path) {
        minimal_document()
            .save(path)
            .expect("save the minimal PDF fixture");
    }

    fn save_pdf_with_info(path: &Path, info: lopdf::Dictionary) {
        let mut document = minimal_document();
        let info_id = document.add_object(Object::Dictionary(info));
        document.trailer.set("Info", info_id);
        document
            .save(path)
            .expect("save the PDF fixture with Info");
    }

    fn info_of(path: &Path) -> lopdf::Dictionary {
        let document = Document::load(path).expect("load the saved PDF");
        let info = document.trailer.get(b"Info").expect("the PDF has Info");
        let (_, object) = document.dereference(info).expect("Info dereferences");
        object.as_dict().expect("Info is a dictionary").clone()
    }

    fn sibling_temp(path: &Path) -> PathBuf {
        let mut name = path
            .file_name()
            .expect("the fixture path has a file name")
            .to_os_string();
        name.push(".mirk-tmp");
        path.with_file_name(name)
    }

    fn write_encrypted_fixture(source: &Path, destination: &Path) {
        let file_id = Object::Array(vec![
            Object::String(b"0123456789abcdef".to_vec(), lopdf::StringFormat::Literal),
            Object::String(b"0123456789abcdef".to_vec(), lopdf::StringFormat::Literal),
        ]);
        let mut borrowed = Document::load(source).expect("load fixture for encryption");
        borrowed.trailer.set(b"ID", file_id.clone());
        let version = lopdf::EncryptionVersion::V2 {
            document: &borrowed,
            owner_password: "owner",
            user_password: "user",
            key_length: 128,
            permissions: lopdf::Permissions::all(),
        };
        let state = lopdf::EncryptionState::try_from(version).expect("build encryption state");
        let mut document = Document::load(source).expect("load fixture again");
        document.trailer.set(b"ID", file_id);
        document.encrypt(&state).expect("encrypt the fixture");
        document.save(destination).expect("save encrypted fixture");
    }

    #[test]
    fn write_and_read_roundtrip_supports_image_and_page_covers() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("book.pdf");
        save_pdf(&path);

        let image_metadata = FileMetadata {
            title: Some("Café — 日本語".to_string()),
            author: Some("Ada Lovelace, Alan Turing".to_string()),
            cover: Some(MirkCover::Image {
                data_url: "data:image/png;base64,iVBORw0KGgo=".to_string(),
            }),
        };
        write_file_metadata(&path, &image_metadata).expect("write image cover metadata");
        assert!(
            !sibling_temp(&path).exists(),
            "a successful write removes the sibling temp file"
        );
        assert_eq!(
            read_file_metadata(&path).expect("read image cover metadata"),
            image_metadata
        );

        let page_metadata = FileMetadata {
            title: Some("Only title".to_string()),
            author: None,
            cover: Some(MirkCover::Page(7)),
        };
        write_file_metadata(&path, &page_metadata).expect("write page cover metadata");
        assert_eq!(
            read_file_metadata(&path).expect("read page cover metadata"),
            page_metadata
        );
        let info = info_of(&path);
        assert!(!info.has(b"MirkCoverSource"));
        assert!(!info.has(b"MirkCoverImage"));
    }

    #[test]
    fn clearing_values_removes_the_info_keys() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("book.pdf");
        save_pdf(&path);

        let populated = FileMetadata {
            title: Some("A Title".to_string()),
            author: Some("An Author".to_string()),
            cover: Some(MirkCover::Image {
                data_url: "data:image/jpeg;base64,AAAA".to_string(),
            }),
        };
        write_file_metadata(&path, &populated).expect("write populated metadata");

        let cleared = FileMetadata {
            title: None,
            author: None,
            cover: None,
        };
        write_file_metadata(&path, &cleared).expect("clear metadata");
        assert_eq!(
            read_file_metadata(&path).expect("read cleared metadata"),
            cleared
        );

        let info = info_of(&path);
        for key in [
            &b"Title"[..],
            &b"Author"[..],
            &b"MirkCoverPage"[..],
            &b"MirkCoverSource"[..],
            &b"MirkCoverImage"[..],
        ] {
            assert!(
                !info.has(key),
                "cleared key {} must be absent",
                String::from_utf8_lossy(key)
            );
        }
    }

    #[test]
    fn reading_pdf_without_mirk_keys_returns_none_cover() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("plain.pdf");
        save_pdf_with_info(
            &path,
            dictionary! {
                "Title" => text_string("Plain Title"),
                "Author" => text_string("Plain Author"),
                "Subject" => text_string("Not part of the Mirk metadata"),
            },
        );

        assert_eq!(
            read_file_metadata(&path).expect("read plain PDF metadata"),
            FileMetadata {
                title: Some("Plain Title".to_string()),
                author: Some("Plain Author".to_string()),
                cover: None,
            }
        );
    }

    #[test]
    fn reads_cover_page_from_integer_or_string_and_requires_image_source() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let integer_path = dir.path().join("integer.pdf");
        save_pdf_with_info(
            &integer_path,
            dictionary! { "MirkCoverPage" => Object::Integer(3) },
        );
        assert_eq!(
            read_file_metadata(&integer_path).expect("read integer cover page"),
            FileMetadata {
                title: None,
                author: None,
                cover: Some(MirkCover::Page(3)),
            }
        );

        let string_path = dir.path().join("string.pdf");
        save_pdf_with_info(
            &string_path,
            dictionary! { "MirkCoverPage" => text_string("5") },
        );
        assert_eq!(
            read_file_metadata(&string_path).expect("read string cover page"),
            FileMetadata {
                title: None,
                author: None,
                cover: Some(MirkCover::Page(5)),
            }
        );

        let wrong_source_path = dir.path().join("wrong-source.pdf");
        save_pdf_with_info(
            &wrong_source_path,
            dictionary! {
                "MirkCoverSource" => text_string("file"),
                "MirkCoverImage" => text_string("data:image/png;base64,AAAA"),
            },
        );
        assert_eq!(
            read_file_metadata(&wrong_source_path).expect("read wrong cover source"),
            FileMetadata {
                title: None,
                author: None,
                cover: None,
            }
        );
    }

    #[test]
    fn signed_pdf_is_refused_and_left_untouched() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("signed.pdf");
        let mut document = minimal_document();
        document.add_object(dictionary! {
            "Type" => "Sig",
            "ByteRange" => vec![Object::Integer(0), Object::Integer(0), Object::Integer(0), Object::Integer(0)],
        });
        document.save(&path).expect("save signed fixture");

        let before = std::fs::read(&path).expect("read signed fixture");
        assert!(
            before
                .windows(b"/ByteRange".len())
                .any(|window| window == b"/ByteRange"),
            "the fixture carries the signature marker"
        );
        let metadata = FileMetadata {
            title: Some("Changed".to_string()),
            author: None,
            cover: None,
        };

        assert!(matches!(
            write_file_metadata(&path, &metadata),
            Err(FileWriteError::Signed)
        ));
        assert_eq!(std::fs::read(&path).expect("read after refusal"), before);
        assert!(!sibling_temp(&path).exists());
    }

    #[test]
    fn encrypted_pdf_is_refused_on_read_and_write_and_left_untouched() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let plain = dir.path().join("plain.pdf");
        let encrypted = dir.path().join("encrypted.pdf");
        save_pdf(&plain);
        write_encrypted_fixture(&plain, &encrypted);

        let before = std::fs::read(&encrypted).expect("read encrypted fixture");
        assert!(matches!(
            read_file_metadata(&encrypted),
            Err(FileWriteError::Encrypted)
        ));
        let metadata = FileMetadata {
            title: Some("Changed".to_string()),
            author: None,
            cover: None,
        };
        assert!(matches!(
            write_file_metadata(&encrypted, &metadata),
            Err(FileWriteError::Encrypted)
        ));
        assert_eq!(
            std::fs::read(&encrypted).expect("read after refusal"),
            before
        );
        assert!(!sibling_temp(&encrypted).exists());
    }

    #[test]
    fn non_pdf_returns_not_pdf_and_is_left_untouched() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("notes.pdf");
        let original = b"this is plain text, not a PDF\n";
        std::fs::write(&path, original).expect("write the non-PDF fixture");

        assert!(matches!(
            read_file_metadata(&path),
            Err(FileWriteError::NotPdf(_))
        ));
        let metadata = FileMetadata {
            title: Some("Changed".to_string()),
            author: None,
            cover: None,
        };
        assert!(matches!(
            write_file_metadata(&path, &metadata),
            Err(FileWriteError::NotPdf(_))
        ));
        assert_eq!(std::fs::read(&path).expect("read after refusal"), original);
        assert!(!sibling_temp(&path).exists());
    }

    #[test]
    fn sha256_file_matches_a_known_digest() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("digest.bin");
        std::fs::write(&path, b"abc").expect("write digest fixture");

        assert_eq!(
            sha256_file(&path).expect("hash the fixture"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
