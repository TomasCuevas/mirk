//! Rendering any page of a PDF at the size the reader chooses, and reading the document's page
//! geometry (T10A, S7).
//!
//! The webview got three things from pdf.js that the cover path did not provide: the number of pages,
//! each page's size in points — needed to lay out the continuous stack before anything is drawn — and
//! the rasterisation of an arbitrary page at an arbitrary device-pixel size. Page counting already
//! existed ([`crate::Scanner`]); [`document_geometry`] adds the per-page point sizes in one document
//! load, and [`render_page`] adds the arbitrary-size render next to the cover renderer it shares
//! pdfium with.
//!
//! # RGBA, not PNG
//!
//! A cover is a PNG file on disk, because it is cached and served from disk. A page in the reader is a
//! GPUI texture: returning the pixels as an 8-bit RGBA buffer (`width * height * 4` bytes, row-major,
//! top-left origin, channels in R, G, B, A order, alpha opaque) skips the encode and the decode a PNG
//! in the middle would cost. It also needs nothing beyond the `pdfium-render` features already
//! enabled — the `image` stack stays off (see [`crate::cover`]'s module documentation).
//!
//! # This crate is the only place that touches pdfium
//!
//! The reader in `mirk-ui` never calls `pdfium-render` directly. It binds the library once with
//! [`crate::bind_pdfium_library`], reads [`document_geometry`] for the stack's layout, and calls
//! [`render_page`] once per page it wants to draw. Both functions take the library binding as a
//! parameter for the same reason [`crate::cover_for`] does: pdfium is single-threaded and this build
//! enables `pdfium-render`'s `thread_safe` feature, which holds one process-wide mutex for as long as
//! any `Pdfium` instance is alive. The caller therefore owns the binding's lifetime and can release
//! it between batches instead of pinning pdfium for the life of a reader.
//!
//! # One page at a time, never a whole document
//!
//! [`render_page`] takes the crate's process-wide render lock for the duration of **one** page —
//! loading the document, rendering that page, copying its pixels out — and releases it when the call
//! returns. It is never held between pages of a document and never across a queue, so a reader
//! rendering N pages acquires it N times and a cover request for a card in another screen can
//! interleave between any two of them. [`document_geometry`] renders nothing, so it does not take the
//! render lock at all.
//!
//! The lock order is fixed by these signatures: the caller binds pdfium first (taking pdfium's own
//! process-wide mutex), and only then does [`render_page`] take the render lock. Nothing here
//! acquires them the other way round, so a page render and a cover request cannot deadlock on each
//! other.
//!
//! # A document that cannot be read is not an application error
//!
//! Exactly as in [`crate::cover_for`], "this document has no such page", "this file is gone, damaged
//! or encrypted" and "this document has no pages at all" are facts about the document and travel as
//! the `Unavailable` outcome, carrying the log's reason and the catalogue code the interface
//! translates (S1, S2). A target size pdfium cannot be given is the **caller's** arithmetic and is
//! [`MirkError::InvalidInput`] naming the field, never a fabricated document failure and never a
//! panic.

use std::path::Path;

use mirk_core::MirkError;
use pdfium_render::prelude::{PdfRenderConfig, Pdfium};

use crate::Cause;

/// Reading speed used to turn a page's word count into its minimum visible time: 600 words per
/// minute (scanning speed), so one word costs 100 ms and the 2 s floor covers up to 20 words.
pub const READING_WORDS_PER_MINUTE: u32 = 600;

/// The floor every page's required visible time is held to: 2 seconds.
///
/// Empty text, an extraction failure or an unavailable pdfium library falls back to this value, so
/// a visit is never dropped or given less than the floor.
pub const MIN_PAGE_READING_MS: u32 = 2_000;

/// Counts words in `text`: whitespace-separated tokens containing at least one Unicode alphanumeric
/// character.
///
/// Punctuation-only tokens (`—`, `...`, `¿?`) are not words; tokens that mix letters or digits with
/// punctuation (`hola,`) are. `char::is_alphanumeric` covers non-ASCII scripts and digits, not only
/// ASCII.
pub fn count_words(text: &str) -> u32 {
    let count = text
        .split_whitespace()
        .filter(|token| token.chars().any(char::is_alphanumeric))
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// The minimum visible time for a page of `words` words:
/// `max(2000, ceil(words * 60_000 / 600))`.
///
/// 600 words per minute and a 2 second floor. Zero words is the floor, 20 words (2 000 ms) stays at
/// the floor, 21 words (2 100 ms) crosses it, and 600 words is 60 000 ms.
pub fn required_reading_ms(words: u32) -> u32 {
    let words = u64::from(words);
    let words_per_minute = u64::from(READING_WORDS_PER_MINUTE);
    let required = (words * 60_000).div_ceil(words_per_minute);
    let required = required.max(u64::from(MIN_PAGE_READING_MS));
    u32::try_from(required).unwrap_or(u32::MAX)
}

/// One page's size in PDF points (1/72 inch), before any zoom.
///
/// This is what the reader lays the continuous stack out with: the point size times the zoom is the
/// page's place in the scroll, and the device-pixel ratio turns that into the buffer it asks
/// [`render_page`] for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSize {
    /// Page width in points.
    pub width: f32,
    /// Page height in points.
    pub height: f32,
}

/// What the reader's layout needs from a document: how many pages it has and how big each one is.
///
/// Read in one document load by [`document_geometry`]. The page count is the length of
/// [`pages`](DocumentGeometry::pages) — page `n` is `pages[n]`, zero-based, in page order — so a
/// count can never disagree with the sizes beside it.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentGeometry {
    /// One size per page, in page order: index 0 is the first page.
    pub pages: Vec<PageSize>,
}

/// The device-pixel size a page should be rendered at.
///
/// The reader asks in device pixels rather than in a scale factor because that is what its canvas
/// budget is expressed in, and pdfium's own scaling is what decides the final bitmap size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageTarget {
    /// Render exactly this many device pixels wide; the height follows the page's aspect ratio.
    Width(u32),
    /// Render exactly this many device pixels tall; the width follows the page's aspect ratio.
    Height(u32),
    /// Render exactly this device-pixel box, whatever the page's aspect ratio is.
    ///
    /// A caller that sizes the box from [`DocumentGeometry`] keeps the page's aspect and gets a
    /// bitmap of exactly the buffer it sized; a box of some other shape stretches the page, which
    /// is why this is the variant for arithmetic already done rather than the usual request.
    Exact {
        /// Device-pixel width of the bitmap.
        width: u32,
        /// Device-pixel height of the bitmap.
        height: u32,
    },
}

/// One rendered page: its pixel size and its pixels.
///
/// [`rgba`](PageBitmap::rgba) is row-major from the top-left corner, four bytes per pixel in R, G,
/// B, A order, and exactly `width * height * 4` bytes long. The alpha channel is opaque everywhere,
/// because pdfium paints the page over white. The width and height are the bitmap's **real** pixel
/// size, which is what the caller builds its texture from — not the number it asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageBitmap {
    /// Device-pixel width of the bitmap.
    pub width: u32,
    /// Device-pixel height of the bitmap.
    pub height: u32,
    /// The pixels: `width * height * 4` bytes of 8-bit RGBA, row-major, top-left origin.
    pub rgba: Vec<u8>,
}

/// What asking for a page's geometry produced.
#[derive(Debug, Clone, PartialEq)]
pub enum GeometryOutcome {
    /// The document's page count and each page's size in points.
    Ready(DocumentGeometry),
    /// The document could not be read, so its pages cannot be laid out.
    ///
    /// A fact about the document — gone, damaged, encrypted, or with no page at all — and **not** an
    /// application error. [`reason`](GeometryOutcome::Unavailable::reason) is for the log and
    /// [`reason_code`](GeometryOutcome::Unavailable::reason_code) is the catalogue code from
    /// [`crate::reason`], which the interface translates (S2).
    Unavailable {
        /// Why the document could not be read, for the log (S1).
        reason: String,
        /// The catalogue code for the cause (S2).
        reason_code: &'static str,
    },
}

/// What asking for a rendered page produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderOutcome {
    /// The page was rendered: the pixels and the pixel size to build a texture from.
    Rendered(PageBitmap),
    /// The document or the page could not be rendered.
    ///
    /// A fact about the document — a page it does not have, a file that is gone, damaged or
    /// encrypted, a document with no pages — and **not** an application error, exactly as
    /// [`crate::CoverOutcome::Unavailable`] is. The reader keeps its placeholder and reports the
    /// reason; it never sees [`reason`](RenderOutcome::Unavailable::reason).
    Unavailable {
        /// Why the page could not be rendered, for the log (S1).
        reason: String,
        /// The catalogue code for the cause (S2).
        reason_code: &'static str,
    },
}

/// Reads `document`'s page count and per-page size in points, in one document load.
///
/// The page sizes come from pdfium's own `FPDF_GetPageSizeByIndexF`, which does not load the page
/// into memory, so laying out a whole document costs one parse rather than one parse per page. The
/// sizes are in PDF points (1/72 inch) and in page order; the page count is
/// [`DocumentGeometry::pages`]'s length.
///
/// Takes no render lock: it renders nothing. A document that cannot be read — missing, damaged,
/// encrypted, or with no page at all — is [`GeometryOutcome::Unavailable`] with its catalogue code
/// rather than an error, and a page whose size pdfium cannot report makes the whole document
/// unavailable rather than leaving a hole with an invented size in the stack.
pub fn document_geometry(pdfium: &Pdfium, document: &Path) -> GeometryOutcome {
    match read_geometry(pdfium, document) {
        Ok(geometry) => GeometryOutcome::Ready(geometry),
        Err(cause) => GeometryOutcome::Unavailable {
            reason: cause.reason,
            reason_code: cause.reason_code,
        },
    }
}

/// Renders zero-based `page` of `document` at `target`, as 8-bit RGBA pixels.
///
/// One page at a time: the crate's render lock is held for this call only — its document load, its
/// render and its pixel copy — and released before it returns, so a queue of pages leaves room for a
/// cover request between any two of them (see the module documentation). The bitmap is rendered,
/// copied and dropped rather than kept, so a page's memory goes back as soon as the caller has its
/// pixels.
///
/// `Err` is reserved for a target pdfium cannot be given (a zero or oversized dimension), which is
/// the caller's arithmetic: [`MirkError::InvalidInput`] names the field. Everything a document can
/// fail at is [`RenderOutcome::Unavailable`] with its catalogue code.
pub fn render_page(
    pdfium: &Pdfium,
    document: &Path,
    page: u32,
    target: PageTarget,
) -> Result<RenderOutcome, MirkError> {
    // Validate before taking the lock: a refused target never holds anything.
    let config = render_config(target)?;
    let _render = crate::cover::render_lock();

    match render_one_page(pdfium, document, page, config) {
        Ok(bitmap) => Ok(RenderOutcome::Rendered(bitmap)),
        Err(cause) => Ok(RenderOutcome::Unavailable {
            reason: cause.reason,
            reason_code: cause.reason_code,
        }),
    }
}

/// Reads the minimum visible time for zero-based `page` of `document` from its extracted text.
///
/// The page's text is extracted with pdfium and counted by [`count_words`], then passed through
/// [`required_reading_ms`]. Only that one page is loaded and extracted. The crate's render lock is
/// held for this call only — one document load, one page lookup and its text extraction — matching
/// [`render_page`]'s one-page-at-a-time discipline and lock ordering (the caller binds pdfium first).
///
/// The fallback is always the 2 second floor: a page with no text, a document or page that cannot be
/// read (missing, damaged, encrypted or out of range) and an unavailable pdfium binding all yield
/// [`MIN_PAGE_READING_MS`], so an extraction failure never drops a visit. A caller that cannot bind
/// pdfium likewise uses [`MIN_PAGE_READING_MS`] directly.
pub fn page_reading_time_ms(pdfium: &Pdfium, document: &Path, page: u32) -> u32 {
    let _render = crate::cover::render_lock();

    match read_page_reading_time_ms(pdfium, document, page) {
        Ok(required_ms) => required_ms,
        Err(_cause) => MIN_PAGE_READING_MS,
    }
}

/// Extracts one page's text and applies the reading-time formula, with the render lock already held.
fn read_page_reading_time_ms(pdfium: &Pdfium, document: &Path, page: u32) -> Result<u32, Cause> {
    let pdf = crate::open_document(pdfium, document)?;
    let page_handle = crate::page_at(&pdf, page)?;

    let text_layer = page_handle.text().map_err(|error| {
        Cause::new(
            format!("cannot extract text from page {page}: {error}"),
            crate::pdfium_reason_code(&error),
        )
    })?;
    let text = text_layer.all();

    Ok(required_reading_ms(count_words(&text)))
}

/// The geometry loop behind [`document_geometry`].
fn read_geometry(pdfium: &Pdfium, document: &Path) -> Result<DocumentGeometry, Cause> {
    let pdf = crate::open_document(pdfium, document)?;
    let pages = pdf.pages();

    let count = pages.len();
    if count == 0 {
        // Nothing to lay out: the catalogue's own “no page to show” row, the same one a cover from a
        // document with no page reports.
        return Err(Cause::new(
            "the PDF contains no pages",
            crate::reason::DOCUMENT_NO_PREVIEW,
        ));
    }

    let mut sizes = Vec::with_capacity(count as usize);
    for index in 0..count {
        let rect = pages.page_size(index).map_err(|error| {
            Cause::new(
                format!("cannot read the size of page {index}: {error}"),
                crate::reason::DOCUMENT_CORRUPT,
            )
        })?;
        sizes.push(PageSize {
            width: rect.width().value,
            height: rect.height().value,
        });
    }

    Ok(DocumentGeometry { pages: sizes })
}

/// The render behind [`render_page`], with the lock already held.
fn render_one_page(
    pdfium: &Pdfium,
    document: &Path,
    page: u32,
    config: PdfRenderConfig,
) -> Result<PageBitmap, Cause> {
    let pdf = crate::open_document(pdfium, document)?;
    let page_handle = crate::page_at(&pdf, page)?;

    let bitmap = page_handle.render_with_config(&config).map_err(|error| {
        Cause::new(
            format!("cannot render page {page}: {error}"),
            crate::reason::DOCUMENT_CORRUPT,
        )
    })?;

    // RGBA whatever the bitmap's own format is, then released with the bitmap: the pixels are copied
    // into this crate's buffer and pdfium's bitmap is dropped here, not handed to the caller.
    let rgba = bitmap.as_rgba_bytes();
    Ok(PageBitmap {
        // pdfium's pixel dimensions are non-negative by construction; the target was validated
        // before the lock was taken.
        width: bitmap.width() as u32,
        height: bitmap.height() as u32,
        rgba,
    })
}

/// Turns a [`PageTarget`] into the pdfium render configuration, refusing a size it cannot render.
///
/// The config's setters consume it (R32), so it is built in one expression. `Width`/`Height` keep the
/// page's aspect ratio; `Exact` fixes both dimensions.
fn render_config(target: PageTarget) -> Result<PdfRenderConfig, MirkError> {
    Ok(match target {
        PageTarget::Width(width) => {
            PdfRenderConfig::new().set_target_width(dimension("page width", width)?)
        }
        PageTarget::Height(height) => {
            PdfRenderConfig::new().set_target_height(dimension("page height", height)?)
        }
        PageTarget::Exact { width, height } => PdfRenderConfig::new().set_fixed_size(
            dimension("page width", width)?,
            dimension("page height", height)?,
        ),
    })
}

/// A device-pixel dimension as the `i32` pdfium takes, or [`MirkError::InvalidInput`] naming it.
///
/// Zero pixels is nothing to build a texture from and a value past `i32::MAX` is not a size pdfium
/// can be given; both describe the caller's request rather than the document, so they are never an
/// `Unavailable` page and never a panic.
fn dimension(field: &'static str, value: u32) -> Result<i32, MirkError> {
    let expected = if value == 0 {
        "a device-pixel size of at least 1".to_string()
    } else {
        format!("a device-pixel size of at most {}", i32::MAX)
    };
    match i32::try_from(value) {
        Ok(size) if size > 0 => Ok(size),
        _ => Err(MirkError::InvalidInput {
            field,
            value: value.to_string(),
            expected,
        }),
    }
}
