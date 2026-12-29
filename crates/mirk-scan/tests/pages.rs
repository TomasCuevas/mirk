//! T10A acceptance tests for the reader's page API, exercised only through the public interfaces of
//! `mirk-scan`.
//!
//! **These tests need the native pdfium library**, exactly like `scanner.rs` and `watch.rs`: run
//! `scripts/fetch-pdfium.sh` once per clone (or set `MIRK_PDFIUM_LIB`) before `cargo test`. Every
//! page here is rendered for real; a test that skipped the render would be checking nothing.
//!
//! Every test works inside a `tempfile` directory and writes nothing outside it.

use std::fs;
use std::path::{Path, PathBuf};

use mirk_core::MirkError;
use mirk_scan::{
    bind_pdfium_library, count_words, cover_for, document_geometry, page_reading_time_ms,
    render_page, required_reading_ms, CoverOutcome, GeometryOutcome, PageBitmap, PageTarget,
    RenderOutcome, MIN_PAGE_READING_MS, READING_WORDS_PER_MINUTE,
};
use pdfium_render::prelude::Pdfium;

/// The repository's own four-page fixture, with `Title: A Known Title` and a real page.
const INFO_FIXTURE: &[u8] = include_bytes!("fixtures/with-info-metadata.pdf");

fn fixture(directory: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = directory.join(name);
    fs::write(&path, bytes).expect("write the fixture");
    path
}

/// Renders `page` of `document` at `target` and returns the pixels, failing the test with the reason
/// when the render reports the document unavailable.
fn render(pdfium: &Pdfium, document: &Path, page: u32, target: PageTarget) -> PageBitmap {
    match render_page(pdfium, document, page, target).expect("a readable page is not an error") {
        RenderOutcome::Rendered(bitmap) => bitmap,
        RenderOutcome::Unavailable {
            reason,
            reason_code,
        } => panic!("a readable page must render, but got {reason_code}: {reason}"),
    }
}

/// The RGBA pixel at `x`, `y` counted from the top-left corner of `bitmap`.
fn pixel(bitmap: &PageBitmap, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * bitmap.width + x) * 4) as usize;
    bitmap.rgba[index..index + 4]
        .try_into()
        .expect("four bytes per pixel")
}

/// A two-page PDF whose pages have different sizes and different content, built here rather than
/// committed as a fixture.
///
/// Page one is 300x400 points, solid blue; page two is 500x200 points (landscape), a red 100x100
/// square at (50, 50) on white. Two different MediaBoxes make the per-page point size meaningful,
/// and the red square on one page only makes "the page you asked for is the page you got" provable
/// from the pixels themselves.
fn two_page_pdf() -> Vec<u8> {
    let content_one: &[u8] = b"0 0 1 rg 0 0 300 400 re f";
    let content_two: &[u8] = b"1 0 0 rg 50 50 100 100 re f";
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents 5 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 500 200] /Contents 6 0 R >>".to_vec(),
        [
            format!("<< /Length {} >>\nstream\n", content_one.len()).as_bytes(),
            content_one,
            b"\nendstream",
        ]
        .concat(),
        [
            format!("<< /Length {} >>\nstream\n", content_two.len()).as_bytes(),
            content_two,
            b"\nendstream",
        ]
        .concat(),
    ];

    let mut out: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_at = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// A one-page PDF whose page contains `text` as a single Helvetica text run.
fn one_page_text_pdf(text: &str) -> Vec<u8> {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");
    let content = format!("BT /F1 12 Tf 20 100 Td ({escaped}) Tj ET");
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents 4 0 R \
          /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
        [
            format!("<< /Length {} >>\nstream\n", content.len()).as_bytes(),
            content.as_bytes(),
            b"\nendstream",
        ]
        .concat(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];

    let mut out: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_at = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// The smallest valid document with no pages: a catalog whose `/Pages` has no children, with a real
/// cross-reference table so the parser accepts it and only then finds nothing to render.
const EMPTY_PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
    2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n\
    xref\n0 3\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n\
    trailer\n<< /Size 3 /Root 1 0 R >>\nstartxref\n110\n%%EOF\n";

#[test]
fn the_reading_time_formula_floors_short_pages_at_two_seconds() {
    assert_eq!(READING_WORDS_PER_MINUTE, 600);
    assert_eq!(MIN_PAGE_READING_MS, 2_000);
    assert_eq!(required_reading_ms(0), 2_000, "no words is the floor");
    assert_eq!(required_reading_ms(1), 2_000);
    assert_eq!(
        required_reading_ms(20),
        2_000,
        "20 words is 2000 ms, held at the floor"
    );
    assert_eq!(
        required_reading_ms(21),
        2_100,
        "21 words crosses the floor at 2100 ms"
    );
    assert_eq!(
        required_reading_ms(600),
        60_000,
        "600 words is one minute at 600 words per minute"
    );
}

#[test]
fn word_counting_skips_punctuation_only_tokens_and_accepts_unicode_alphanumerics() {
    assert_eq!(count_words(""), 0);
    assert_eq!(count_words("   \n\t  "), 0);
    assert_eq!(
        count_words("— ... ¿? ¡!"),
        0,
        "tokens with no alphanumeric character are not words"
    );
    assert_eq!(count_words("hola, mundo!"), 2);
    assert_eq!(
        count_words("café niño 東京 12345"),
        4,
        "Unicode letters and digits count as alphanumeric"
    );
    assert_eq!(count_words("word — word"), 2);
}

#[test]
fn page_reading_time_extracts_real_page_text_and_applies_the_formula() {
    let directory = tempfile::tempdir().expect("temp dir");
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    let short = fixture(directory.path(), "short.pdf", INFO_FIXTURE);
    assert_eq!(
        page_reading_time_ms(&pdfium, &short, 0),
        MIN_PAGE_READING_MS,
        "the fixture's \"A page\" is two words, below the floor"
    );

    let twenty_one_words = fixture(
        directory.path(),
        "twenty-one-words.pdf",
        &one_page_text_pdf("a a a a a a a a a a a a a a a a a a a a a"),
    );
    assert_eq!(
        page_reading_time_ms(&pdfium, &twenty_one_words, 0),
        2_100,
        "real extracted text crosses the floor at twenty-one words"
    );

    let empty_page = fixture(directory.path(), "empty-page.pdf", &two_page_pdf());
    assert_eq!(
        page_reading_time_ms(&pdfium, &empty_page, 0),
        MIN_PAGE_READING_MS,
        "a page with no text falls back to the floor"
    );
}

#[test]
fn page_reading_time_falls_back_to_the_floor_when_the_page_cannot_be_read() {
    let directory = tempfile::tempdir().expect("temp dir");
    let missing = directory.path().join("gone.pdf");
    let corrupt = fixture(directory.path(), "corrupt.pdf", b"not a PDF at all");
    let document = fixture(directory.path(), "document.pdf", INFO_FIXTURE);
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    assert_eq!(
        page_reading_time_ms(&pdfium, &missing, 0),
        MIN_PAGE_READING_MS,
        "a missing document must not drop a visit"
    );
    assert_eq!(
        page_reading_time_ms(&pdfium, &corrupt, 0),
        MIN_PAGE_READING_MS,
        "a corrupt document must not drop a visit"
    );
    assert_eq!(
        page_reading_time_ms(&pdfium, &document, 99),
        MIN_PAGE_READING_MS,
        "a page beyond the document must not drop a visit"
    );
}

#[test]
fn document_geometry_reports_each_pages_size_in_points() {
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "two-pages.pdf", &two_page_pdf());
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    let geometry = match document_geometry(&pdfium, &document) {
        GeometryOutcome::Ready(geometry) => geometry,
        GeometryOutcome::Unavailable {
            reason,
            reason_code,
        } => panic!("a readable document has geometry, but got {reason_code}: {reason}"),
    };

    assert_eq!(geometry.pages.len(), 2, "the document has two pages");
    let expected = [(300.0_f32, 400.0_f32), (500.0, 200.0)];
    for (page, (width, height)) in geometry.pages.iter().zip(expected) {
        assert!(
            (page.width - width).abs() < 0.01,
            "page width is {width} points, got {}",
            page.width
        );
        assert!(
            (page.height - height).abs() < 0.01,
            "page height is {height} points, got {}",
            page.height
        );
    }
}

#[test]
fn a_width_target_renders_that_width_and_keeps_the_pages_aspect_ratio() {
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "two-pages.pdf", &two_page_pdf());
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    // Portrait 300x400 at 300 px wide is 400 px tall; landscape 500x200 at 250 px wide is 100 tall.
    for (page, width, height) in [(0u32, 300u32, 400u32), (1, 250, 100)] {
        let bitmap = render(&pdfium, &document, page, PageTarget::Width(width));
        assert_eq!(
            bitmap.width, width,
            "the width asked for is the width rendered"
        );
        assert_eq!(
            bitmap.height, height,
            "the height follows from the page's aspect"
        );
        assert_eq!(
            bitmap.rgba.len(),
            (width * height * 4) as usize,
            "one RGBA pixel per device pixel, no padding"
        );
    }
}

#[test]
fn a_height_target_renders_that_height_and_keeps_the_pages_aspect_ratio() {
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "two-pages.pdf", &two_page_pdf());
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    // Landscape 500x200 at 100 px tall is 250 px wide.
    let bitmap = render(&pdfium, &document, 1, PageTarget::Height(100));
    assert_eq!(bitmap.width, 250);
    assert_eq!(bitmap.height, 100);
    assert_eq!(bitmap.rgba.len(), (250 * 100 * 4) as usize);
}

#[test]
fn an_exact_target_renders_exactly_that_pixel_box() {
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "two-pages.pdf", &two_page_pdf());
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    let bitmap = render(
        &pdfium,
        &document,
        0,
        PageTarget::Exact {
            width: 120,
            height: 160,
        },
    );
    assert_eq!((bitmap.width, bitmap.height), (120, 160));
    assert_eq!(bitmap.rgba.len(), (120 * 160 * 4) as usize);
}

#[test]
fn a_pixels_are_rgba_from_the_top_left_and_opaque() {
    // 500x200 points rendered at 500x200 pixels is one pixel per point, so the red square the
    // fixture paints at (50, 50)..(150, 150) in PDF coordinates (origin bottom-left) lands at
    // x 50..150, y 50..150 **from the top**. The buffer's channel order, its row order and its
    // opaque alpha are all pinned by reading those two pixels.
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "two-pages.pdf", &two_page_pdf());
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    let bitmap = render(
        &pdfium,
        &document,
        1,
        PageTarget::Exact {
            width: 500,
            height: 200,
        },
    );

    let red = pixel(&bitmap, 100, 100);
    assert!(red[0] > 200, "red channel is first, got {red:?}");
    assert!(red[1] < 60, "green channel is second, got {red:?}");
    assert!(red[2] < 60, "blue channel is third, got {red:?}");
    assert_eq!(red[3], 255, "the page is painted opaque, got {red:?}");

    let white = pixel(&bitmap, 10, 10);
    assert!(
        white[0] > 230 && white[1] > 230 && white[2] > 230 && white[3] == 255,
        "a pixel outside the square is opaque white, got {white:?}"
    );
}

#[test]
fn the_page_asked_for_is_the_page_rendered() {
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "two-pages.pdf", &two_page_pdf());
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    // Both pages solid-coloured over the same box: page one is solid blue everywhere, page two is
    // white at its centre. Their buffers must differ, and the centre pixel says which is which.
    let target = PageTarget::Exact {
        width: 100,
        height: 100,
    };
    let first = render(&pdfium, &document, 0, target);
    let second = render(&pdfium, &document, 1, target);

    assert_ne!(first.rgba, second.rgba, "page two must not render page one");
    let blue = pixel(&first, 50, 50);
    assert!(
        blue[2] > 200 && blue[0] < 60,
        "page one is blue, got {blue:?}"
    );
    let white = pixel(&second, 50, 50);
    assert!(
        white[0] > 230 && white[1] > 230 && white[2] > 230,
        "page two's centre is white, got {white:?}"
    );
}

#[test]
fn a_page_the_pdf_does_not_have_is_unavailable_rather_than_an_error() {
    // A reader can ask for a page beyond the end from a count that went stale. The honest answer is
    // the same as any unreadable page: unavailable, with the reason written down — never a panic.
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "document.pdf", INFO_FIXTURE);
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    match render_page(&pdfium, &document, 99, PageTarget::Width(100)) {
        Ok(RenderOutcome::Unavailable {
            reason,
            reason_code,
        }) => {
            assert!(!reason.is_empty(), "the reason is what the log reports");
            assert_eq!(reason_code, mirk_scan::reason::UNKNOWN);
        }
        Ok(RenderOutcome::Rendered(_)) => panic!("a page the PDF does not have cannot render"),
        Err(error) => panic!("a missing page is unavailable, not an error: {error}"),
    }
}

#[test]
fn a_missing_document_is_unavailable_with_the_missing_reason_code() {
    let directory = tempfile::tempdir().expect("temp dir");
    let missing = directory.path().join("gone.pdf");
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    match render_page(&pdfium, &missing, 0, PageTarget::Width(100)) {
        Ok(RenderOutcome::Unavailable {
            reason,
            reason_code,
        }) => {
            assert!(!reason.is_empty());
            assert_eq!(reason_code, mirk_scan::reason::DOCUMENT_MISSING);
        }
        Ok(RenderOutcome::Rendered(_)) => panic!("a missing document cannot render a page"),
        Err(error) => panic!("a missing document is unavailable, not an error: {error}"),
    }

    match document_geometry(&pdfium, &missing) {
        GeometryOutcome::Unavailable { reason_code, .. } => {
            assert_eq!(reason_code, mirk_scan::reason::DOCUMENT_MISSING)
        }
        GeometryOutcome::Ready(_) => panic!("a missing document has no geometry"),
    }
}

#[test]
fn a_document_that_cannot_be_parsed_is_unavailable_with_the_corrupt_reason_code() {
    let directory = tempfile::tempdir().expect("temp dir");
    let corrupt = fixture(directory.path(), "corrupt.pdf", b"not a PDF at all");
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    match render_page(&pdfium, &corrupt, 0, PageTarget::Width(100)) {
        Ok(RenderOutcome::Unavailable { reason_code, .. }) => {
            assert_eq!(reason_code, mirk_scan::reason::DOCUMENT_CORRUPT)
        }
        Ok(RenderOutcome::Rendered(_)) => panic!("a corrupt document cannot render a page"),
        Err(error) => panic!("an unparseable document is unavailable, not an error: {error}"),
    }
}

#[test]
fn a_document_with_no_pages_has_no_geometry_and_no_page_to_render() {
    let directory = tempfile::tempdir().expect("temp dir");
    let empty = fixture(directory.path(), "empty.pdf", EMPTY_PDF);
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    match document_geometry(&pdfium, &empty) {
        GeometryOutcome::Unavailable { reason_code, .. } => {
            assert_eq!(reason_code, mirk_scan::reason::DOCUMENT_NO_PREVIEW)
        }
        GeometryOutcome::Ready(geometry) => {
            panic!("a document with no page has no geometry, got {geometry:?}")
        }
    }

    match render_page(&pdfium, &empty, 0, PageTarget::Width(100)) {
        Ok(RenderOutcome::Unavailable { reason_code, .. }) => {
            assert_eq!(reason_code, mirk_scan::reason::DOCUMENT_NO_PREVIEW)
        }
        Ok(RenderOutcome::Rendered(_)) => panic!("a document with no page cannot render one"),
        Err(error) => panic!("no page is unavailable, not an error: {error}"),
    }
}

#[test]
fn a_zero_pixel_target_is_refused_as_invalid_input() {
    // Nothing to render is the caller's arithmetic, not a fact about the document: it is a
    // `MirkError` naming the field, never an "unavailable" page and never a panic.
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "document.pdf", INFO_FIXTURE);
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    for (target, field) in [
        (PageTarget::Width(0), "page width"),
        (PageTarget::Height(0), "page height"),
        (
            PageTarget::Exact {
                width: 100,
                height: 0,
            },
            "page height",
        ),
    ] {
        match render_page(&pdfium, &document, 0, target) {
            Err(MirkError::InvalidInput {
                field: named,
                value,
                ..
            }) => {
                assert_eq!(named, field, "the refused dimension is named: {value}");
                assert_eq!(value, "0");
            }
            Ok(RenderOutcome::Rendered(_)) => panic!("a {target:?} page cannot be rendered"),
            Ok(RenderOutcome::Unavailable { reason, .. }) => {
                panic!("a {target:?} target is the caller's error, not the document's: {reason}")
            }
            Err(other) => panic!("expected InvalidInput for {target:?}, got {other}"),
        }
    }
}

#[test]
fn a_page_render_and_a_cover_do_not_hold_each_other_out() {
    // The render lock is taken per page and released when the call returns; it is never held across
    // a document or between pages. If it were, the cover request below would block forever instead
    // of returning.
    let directory = tempfile::tempdir().expect("temp dir");
    let document = fixture(directory.path(), "two-pages.pdf", &two_page_pdf());
    let cover_path = directory.path().join("covers").join("1.png");
    let pdfium = bind_pdfium_library().expect("bind the repository's pdfium");

    let first = render(&pdfium, &document, 0, PageTarget::Width(150));
    assert_eq!(first.width, 150);

    match cover_for(&pdfium, &cover_path, &document, 0).expect("obtain a cover") {
        CoverOutcome::Ready { .. } => {}
        CoverOutcome::Unavailable { reason, .. } => {
            panic!("the existing cover path must keep working: {reason}")
        }
    }

    let second = render(&pdfium, &document, 1, PageTarget::Width(150));
    assert_eq!(second.width, 150);
}
