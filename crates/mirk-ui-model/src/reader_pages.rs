//! The continuous reader's decisions, with no window in them.
//!
//! This is a faithful port of `web/src/lib/reader-pages.ts` (T10B, S5, S6). A page-at-a-time viewer is
//! easy: acquire a page, draw it, forget it. A continuous one is a memory and ordering problem — the
//! document has more pages than may exist at once, the scroll position decides which ones are worth
//! drawing, a zoom invalidates everything already drawn, and a render that is no longer wanted must not
//! keep its canvas or its place in the queue. Those decisions live here as plain functions and explicit
//! state machines, so they are tested deterministically with no gpui, no pdfium and no DOM.
//!
//! What this module is not: it does not open a document, choose a file, talk to the desktop process or
//! know what a session is. It receives operations through the [`ReaderHost`] trait, which the GPUI shell
//! implements over `mirk_scan::{document_geometry, render_page}`. Where the TypeScript returns Promises,
//! the host starts work through a method and reports completion through an explicit method on the model
//! (`page_request_settled`, `render_settled`, `PageRenderSet::draw_settled`), exactly as
//! `reader_progress.rs` models its debounced timer with `timeout_elapsed`. There is no async runtime.
//!
//! # The bounds, and why they are here
//!
//! - **Visibility:** every page the viewport touches exists as a canvas, always. `maxWindowPages` is the
//!   budget for the pages that only the *overscan* band touches, so a viewport showing more pages than the
//!   budget keeps all of them rather than leaving a hole where a page should be. That is a deliberate
//!   tradeoff: the canvas count is bounded by what the reader can actually see, and the cost is paid by
//!   the render queue, which draws a couple at a time and queues the rest.
//! - **Jobs:** at most two renders run at once, and a cancelled render keeps its slot until its own
//!   promise settles, so a fast scroll or a zoom can never run two renders on one canvas.
//! - **Canvas:** one page's buffer is capped at [`MAX_CANVAS_PIXELS`] device pixels, and the device
//!   pixel ratio it asks for is capped at [`MAX_DEVICE_PIXEL_RATIO`]; a zoomed page on a 4x screen
//!   cannot quietly ask for sixteen times the memory it needs.
//! - **Measurement:** at most [`MAX_MEASURED_PAGES`] page sizes are read up front. A page beyond the
//!   bound is NOT given an invented size: it is `None`, its box is a marked `estimated` placeholder, and
//!   the layout is corrected when the page is acquired — because a differently shaped page stretched to
//!   an estimate is a distorted page, not an approximate scrollbar. The reader is told how many pages were
//!   measured, so the approximation is visible as an approximation.
//!
//! Releasing matters as much as bounding: an evicted page has its canvas buffer zeroed by the host and
//! its page resources cleaned up, so the memory goes back instead of being kept "in case". A cancelled or
//! failed render releases the same way, but only after its completion has actually arrived — never while
//! the render might still be using the canvas or the page.

use crate::window::FitRule;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::error::Error;
use std::fmt;
use std::rc::Rc;

/// A page's size in PDF points, before any zoom.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PageSize {
    pub width: f64,
    pub height: f64,
}

/// One page's place in the continuous stack, in CSS pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PageBox {
    /// The page number, counted from one like the document's pages.
    pub page: u32,
    /// The distance from the top of the stack to the page's top edge.
    pub top: f64,
    /// The page's left edge, inside the widest page's column.
    pub left: f64,
    pub width: f64,
    pub height: f64,
    /// Whether this box stands in for a page whose size has not been read yet.
    ///
    /// An estimated box is a placeholder for scrolling, never a shape to draw a real page into: the host
    /// corrects the layout as soon as it acquires the page, and it sizes the canvas from the page's own
    /// viewport, so a differently shaped page is never stretched to the estimate.
    pub estimated: bool,
}

/// The whole stack at one zoom.
#[derive(Clone, PartialEq, Debug)]
pub struct PageLayout {
    pub scale: f64,
    pub gap: f64,
    /// The gap the stack keeps above its first page and below its last, in its own coordinates.
    pub padding: f64,
    pub boxes: Vec<PageBox>,
    /// The scrollable height of the stack.
    pub height: f64,
    /// The widest page's width: the column every page is centred in.
    pub width: f64,
}

/// Which pages the current scroll position may keep drawn.
#[derive(Clone, PartialEq, Debug)]
pub struct PageWindow {
    /// Index of the first page in the stack, zero based.
    pub start: usize,
    /// One past the index of the last page: `boxes[start..end]` is the window.
    pub end: usize,
    /// The page numbers of the window, ascending.
    pub pages: Vec<u32>,
    /// The pages the viewport itself touches, ascending.
    ///
    /// This is the set the window may never drop: a page the reader is looking at has to exist, whatever a
    /// canvas budget would prefer. `pages` is this set plus the overscan pages the budget still allows, so
    /// the two differ exactly where the window has grown around what is visible.
    pub visible: Vec<u32>,
    /// The page the reader is on, counted from one, or `None` when the stack has no pages.
    ///
    /// It is normally the first page the viewport touches, so a scroll moves the current page when the
    /// next page enters view. At the stack's own bottom it is the document's last page instead: a reader
    /// who scrolled to the end has finished the work even when a sliver of the previous page still
    /// touches the viewport, and progress there must count the total rather than one page short. A work
    /// short enough to fit the viewport has no bottom to reach from the top, so page one stays current.
    pub current: Option<u32>,
}

/// What one page's canvas buffer may be, in device pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CanvasBuffer {
    pub width: u32,
    pub height: u32,
    /// The device pixels per CSS pixel the buffer was built for.
    ///
    /// It is the ratio the host should be asked to draw at: a smaller one than the screen's when the pixel
    /// budget forced it down, so the drawing and the buffer stay in step.
    pub ratio: f64,
}

/// Where the reader is standing: a page and how far down it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ScrollAnchor {
    pub page: u32,
    /// The fraction of the page above the scroll offset, from 0 (its top) to 1 (its bottom).
    pub ratio: f64,
}

/// The pages' sizes: a measured size, or `None` for a page nothing has acquired yet.
#[derive(Clone, PartialEq, Debug)]
pub struct PageSizes {
    pub sizes: Vec<Option<PageSize>>,
    /// How many leading pages were really measured. The rest are unknown, not estimated.
    pub measured: u32,
}

/// The smallest and largest zoom the reader offers.
pub const MIN_SCALE: f64 = 0.5;
/// The largest zoom the reader offers.
pub const MAX_SCALE: f64 = 4.0;

/// One press of a zoom control.
pub const ZOOM_STEP: f64 = 1.25;

/// The gap between pages in CSS pixels, at every zoom: it separates pages, it is not part of them.
pub const PAGE_GAP: f64 = 24.0;

/// The gap the stack keeps above its first page and below its last, in its own coordinates.
///
/// It is not the scroller's padding on purpose. If the scrolling element had vertical padding, `scrollTop`
/// would start above the stack while the layout started at the stack, and every window and anchor decision
/// would be off by that padding — enough to omit a page entering the last pixels of the viewport. The
/// padding belongs to the laid-out stack, so both share one origin.
///
/// It is 16 px — `--space-4` of `web/src/styles/tokens.css` — because that is the band every reader board
/// draws between the bar and the sheet (`design/pdf-reader-responsive/01..04`), and it is the ONLY one: the
/// screen's stage carries no vertical padding (`S14` of `odd/tasks/ui-0.3.0.md`). The two stacked bands put
/// the page 36 px below the bar, where the board draws 16.
pub const PAGE_STACK_PADDING: f64 = 16.0;

/// How many pages may exist as canvases at once.
pub const DEFAULT_WINDOW_PAGES: u32 = 4;

/// How far above and below the viewport a page is worth drawing, so a small scroll has something ready.
pub const DEFAULT_OVERSCAN: f64 = 600.0;

/// How many page sizes are read before the rest are estimated from the last one.
pub const MAX_MEASURED_PAGES: u32 = 512;

/// How many renders may run at once.
pub const MAX_CONCURRENT_RENDERS: u32 = 2;

/// The screen ratio a canvas may ask for. A 3x screen gets 2x, because the third is not visible.
pub const MAX_DEVICE_PIXEL_RATIO: f64 = 2.0;

/// The largest buffer one page may allocate: four million pixels, sixteen megabytes at four bytes each.
pub const MAX_CANVAS_PIXELS: f64 = 4_000_000.0;

/// The size a page is laid out at when nothing about the document has been measured yet (US Letter).
pub const DEFAULT_PAGE_SIZE: PageSize = PageSize {
    width: 612.0,
    height: 792.0,
};

/// A decision this module refuses to make, because making it would draw the wrong thing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReaderPagesError {
    message: String,
}

impl ReaderPagesError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ReaderPagesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for ReaderPagesError {}

/// Thrown when a measurement pass was stopped before it finished; the sizes it did read are not used.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MeasurementStopped {
    message: String,
}

impl MeasurementStopped {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl Default for MeasurementStopped {
    fn default() -> Self {
        Self::new("the page measurement was stopped")
    }
}

impl fmt::Display for MeasurementStopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for MeasurementStopped {}

/// Why reading the pages' sizes did not produce a layout.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ReadPageSizesError {
    Invalid(ReaderPagesError),
    Stopped(MeasurementStopped),
    Measure { page: u32, reason: String },
}

impl fmt::Display for ReadPageSizesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadPageSizesError::Invalid(error) => error.fmt(f),
            ReadPageSizesError::Stopped(stopped) => stopped.fmt(f),
            ReadPageSizesError::Measure { reason, .. } => f.write_str(reason),
        }
    }
}

impl Error for ReadPageSizesError {}

/// The options of [`page_layout`], with the defaults the TypeScript optional fields carry.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LayoutOptions {
    pub scale: f64,
    pub gap: f64,
    pub padding: f64,
}

impl LayoutOptions {
    pub fn new(scale: f64) -> Self {
        Self {
            scale,
            gap: PAGE_GAP,
            padding: 0.0,
        }
    }

    pub fn with_gap(mut self, gap: f64) -> Self {
        self.gap = gap;
        self
    }

    pub fn with_padding(mut self, padding: f64) -> Self {
        self.padding = padding;
        self
    }
}

/// The inputs of [`page_window`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PageWindowOptions {
    pub scroll_top: f64,
    pub viewport_height: f64,
    pub overscan: f64,
    pub max_pages: u32,
}

/// Whether one press of a zoom control zooms in or out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZoomDirection {
    In,
    Out,
}

fn assert_positive_finite(value: f64, what: &str) -> Result<(), ReaderPagesError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(ReaderPagesError::new(format!(
            "{what} must be a positive finite number, received {value}"
        )));
    }
    Ok(())
}

fn assert_whole_number_at_least(
    value: u32,
    minimum: u32,
    what: &str,
) -> Result<(), ReaderPagesError> {
    if value < minimum {
        return Err(ReaderPagesError::new(format!(
            "{what} must be a whole number of at least {minimum}, received {value}"
        )));
    }
    Ok(())
}

/// Lays the pages out top to bottom at one zoom.
///
/// Every page is scaled by the same factor and separated by the same gap, so the stack's geometry is a
/// function of the document and the zoom — not of the window. A narrower page is centred in the widest
/// page's column, which is what keeps a mixed-size document from looking ragged.
///
/// `padding` is part of the stack's own geometry rather than of the container's: the scroll offset and
/// these coordinates have to share one origin, or the page the reader sees in the last few pixels of the
/// viewport is not the page this layout thinks is there. The caller therefore gives the scrolling element
/// no vertical padding and lets the stack claim the breathing room itself.
pub fn page_layout(
    sizes: &[Option<PageSize>],
    options: LayoutOptions,
) -> Result<PageLayout, ReaderPagesError> {
    let scale = options.scale;
    let gap = options.gap;
    let padding = options.padding;
    assert_positive_finite(scale, "the layout scale")?;
    if !gap.is_finite() || gap < 0.0 {
        return Err(ReaderPagesError::new(format!(
            "the gap must be a finite, non-negative number, received {gap}"
        )));
    }
    if !padding.is_finite() || padding < 0.0 {
        return Err(ReaderPagesError::new(format!(
            "the padding must be a finite, non-negative number, received {padding}"
        )));
    }

    // A page with no measured size borrows the nearest measured one — the first known size for pages
    // before any measurement, the last known for pages after it. It is a placeholder for scrolling,
    // and `estimated` says so: nothing may draw a real page into it, and it is replaced the moment the
    // page is acquired.
    let first_known = sizes
        .iter()
        .find_map(|size| *size)
        .unwrap_or(DEFAULT_PAGE_SIZE);
    let mut previous_known = first_known;
    let mut resolved: Vec<(PageSize, bool)> = Vec::with_capacity(sizes.len());
    for entry in sizes {
        if let Some(size) = entry {
            previous_known = *size;
        }
        resolved.push((previous_known, entry.is_none()));
    }
    let width = resolved
        .iter()
        .fold(0.0_f64, |widest, (size, _)| widest.max(size.width * scale));

    let mut boxes = Vec::with_capacity(resolved.len());
    let mut top = padding;
    for (index, (size, estimated)) in resolved.iter().enumerate() {
        let page = index as u32 + 1;
        assert_positive_finite(size.width, &format!("page {page}'s width"))?;
        assert_positive_finite(size.height, &format!("page {page}'s height"))?;
        let box_width = size.width * scale;
        let box_height = size.height * scale;
        boxes.push(PageBox {
            page,
            top,
            left: (width - box_width) / 2.0,
            width: box_width,
            height: box_height,
            estimated: *estimated,
        });
        top += box_height + gap;
    }

    // The last page's trailing gap is not scrollable space, but the stack's bottom padding is.
    let height = if boxes.is_empty() {
        0.0
    } else {
        top - gap + padding
    };
    Ok(PageLayout {
        scale,
        gap,
        padding,
        boxes,
        height,
        width,
    })
}

/// Chooses the pages a scroll position may keep drawn.
///
/// Two bands decide it. The **viewport band** is what the reader can actually see; every page it touches
/// is in the window, always. The **overscan band** is the viewport plus the overscan on each side; pages
/// that only it touches are added while `maxPages` still has room, nearest the viewport's centre first,
/// and the earlier page wins a tie so the same offset always names the same window.
///
/// `maxPages` is therefore a budget for what lies *outside* the viewport, not a cap on visibility. If the
/// viewport touches more pages than the budget, they are all kept and the budget is exceeded: dropping one
/// would leave a hole where a page should be. The cost of that decision is paid by the render queue, which
/// starts at most a couple of draws at a time and queues the rest, not by hiding a page.
///
/// When nothing intersects the viewport at all — an offset in a gap, a zero-height viewport — the nearest
/// page by centre distance is named instead, so the reader always has something to show.
pub fn page_window(
    layout: &PageLayout,
    options: PageWindowOptions,
) -> Result<PageWindow, ReaderPagesError> {
    let PageWindowOptions {
        scroll_top,
        viewport_height,
        overscan,
        max_pages,
    } = options;
    if !scroll_top.is_finite() {
        return Err(ReaderPagesError::new(format!(
            "the scroll offset must be a finite number, received {scroll_top}"
        )));
    }
    if !viewport_height.is_finite() || viewport_height < 0.0 {
        return Err(ReaderPagesError::new(format!(
            "the viewport height must be a finite, non-negative number, received {viewport_height}"
        )));
    }
    if !overscan.is_finite() || overscan < 0.0 {
        return Err(ReaderPagesError::new(format!(
            "the overscan must be a finite, non-negative number, received {overscan}"
        )));
    }
    assert_whole_number_at_least(max_pages, 1, "the page budget")?;

    let boxes = &layout.boxes;
    if boxes.is_empty() {
        return Ok(PageWindow {
            start: 0,
            end: 0,
            pages: Vec::new(),
            visible: Vec::new(),
            current: None,
        });
    }

    // A viewport of zero height still has to name a page, so the viewport band is never empty.
    let viewport_start = scroll_top;
    let viewport_end = scroll_top + viewport_height.max(1.0);
    let overscan_start = viewport_start - overscan;
    let overscan_end = viewport_end + overscan;
    let centre = (viewport_start + viewport_end) / 2.0;

    let touches = |box_: &PageBox, from: f64, to: f64| -> bool {
        box_.top < to && box_.top + box_.height > from
    };

    let mut visible_first: Option<usize> = None;
    let mut visible_last: Option<usize> = None;
    for (index, box_) in boxes.iter().enumerate() {
        if !touches(box_, viewport_start, viewport_end) {
            continue;
        }
        if visible_first.is_none() {
            visible_first = Some(index);
        }
        visible_last = Some(index);
    }

    let (visible_first, visible_last) = match (visible_first, visible_last) {
        (Some(first), Some(last)) => (first, last),
        _ => {
            let mut nearest = 0usize;
            let mut nearest_distance = f64::INFINITY;
            for (index, box_) in boxes.iter().enumerate() {
                let distance = (box_.top + box_.height / 2.0 - centre).abs();
                // Strictly nearer: the earlier page wins a tie, so the same offset always names the
                // same page.
                if distance < nearest_distance {
                    nearest_distance = distance;
                    nearest = index;
                }
            }
            (nearest, nearest)
        }
    };

    let mut first = visible_first;
    let mut last = visible_last;

    // Spend what the budget has left on the nearest pages the overscan band can reach. The loop grows
    // the window by one page at a time, so the budget is respected exactly and visibility is never
    // trimmed.
    while (last - first + 1) < max_pages as usize {
        let before = first.checked_sub(1);
        let after = last + 1;
        let before_fits =
            before.is_some_and(|index| touches(&boxes[index], overscan_start, overscan_end));
        let after_fits =
            after < boxes.len() && touches(&boxes[after], overscan_start, overscan_end);
        if !before_fits && !after_fits {
            break;
        }

        let distance =
            |index: usize| -> f64 { (boxes[index].top + boxes[index].height / 2.0 - centre).abs() };
        if before_fits && (!after_fits || distance(before.unwrap_or(first)) <= distance(after)) {
            if let Some(index) = before {
                first = index;
            }
        } else {
            last = after;
        }
    }

    let pages = boxes[first..=last].iter().map(|box_| box_.page).collect();
    let visible = boxes[visible_first..=visible_last]
        .iter()
        .map(|box_| box_.page)
        .collect();
    // At the stack's bottom the last page is the one being read even if the viewport still catches the
    // previous page's last pixels. Half a pixel is the tolerance scroll offsets are compared with, so a
    // scroller that rounds the bottom offset is still at the end. A stack no taller than the viewport
    // has no bottom to reach from the top, and keeps the first page current there.
    let max_top = (layout.height - viewport_height).max(0.0);
    let current = if max_top > 0.0 && scroll_top >= max_top - 0.5 {
        boxes.last().map(|box_| box_.page)
    } else {
        boxes.get(visible_first).map(|box_| box_.page)
    };
    Ok(PageWindow {
        start: first,
        end: last + 1,
        pages,
        visible,
        current,
    })
}

/// Clamps a zoom inside the offered range.
///
/// A scale that is not a positive finite number is refused rather than clamped: `NaN` reaching the layout
/// would produce `NaN` offsets and a stack of zero height, which looks like an empty document rather than
/// like a bug.
pub fn clamp_scale(scale: f64) -> Result<f64, ReaderPagesError> {
    assert_positive_finite(scale, "the zoom")?;
    Ok(MAX_SCALE.min(MIN_SCALE.max(scale)))
}

/// One zoom press, clamped at the bounds.
///
/// The result is rounded to four decimals so stepping in and back out returns exactly to the scale it
/// started from: `1 / 1.25` is not `0.8` in binary floating point, and a reader at "80%" that steps out
/// and in again must not end at "100.00000000000001%".
pub fn zoom_scale(scale: f64, direction: ZoomDirection) -> Result<f64, ReaderPagesError> {
    let current = clamp_scale(scale)?;
    let next = match direction {
        ZoomDirection::In => current * ZOOM_STEP,
        ZoomDirection::Out => current / ZOOM_STEP,
    };
    clamp_scale((next * 10_000.0).round() / 10_000.0)
}

/// The zoom a fit rule asks for, or `None` when there is nothing to decide it from.
///
/// The two rules answer two different questions, and each one is computed from what it is actually about:
///
/// - **`page`** keeps the whole sheet visible. The width is the WIDEST page's and the height the TALLEST
///   page's, because a rule that let a differently shaped page be cropped would not be "the whole page";
///   and the stack's own vertical padding is subtracted from the area, because a page exactly as tall as
///   the viewport still scrolls by that padding — which is why the old fit, computed against the bare
///   viewport height, "did not fit" the page it named.
/// - **`width`** makes the sheet exactly as wide as the reading column, and says nothing about the height:
///   a page taller than the area is the vertical scroll the rule exists for.
///
/// `width` and `height` are the READING AREA's, not the paper's: the caller measures the column the pages
/// are drawn in, which is why this function cannot see a scale the fit itself would be driving.
///
/// `None` means "not yet": nothing has been measured, or the area has no size. Guessing a scale there
/// draws the document at the wrong size and then corrects it under the reader.
pub fn fit_scale(
    rule: FitRule,
    sizes: &[Option<PageSize>],
    width: f64,
    height: f64,
    padding: f64,
) -> Option<f64> {
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    if !height.is_finite() || height <= 0.0 {
        return None;
    }
    if !padding.is_finite() || padding < 0.0 {
        return None;
    }

    let mut widest = 0.0_f64;
    let mut tallest = 0.0_f64;
    for entry in sizes.iter().flatten() {
        widest = widest.max(entry.width);
        tallest = tallest.max(entry.height);
    }
    if widest <= 0.0 || tallest <= 0.0 {
        return None;
    }

    let by_width = width / widest;
    if rule == FitRule::Width {
        return clamp_scale(by_width).ok();
    }

    // The stack's padding is above the first page and below the last one, so a page that is fully
    // visible has the area minus both bands to live in. An area shorter than its own padding fits no
    // page at all.
    let usable = height - padding * 2.0;
    if usable <= 0.0 {
        return None;
    }
    clamp_scale(by_width.min(usable / tallest)).ok()
}

/// The buffer one page's canvas may have, in device pixels.
///
/// Three bounds meet here: the screen's ratio, [`MAX_DEVICE_PIXEL_RATIO`], and the page's pixel
/// budget. When the budget is what binds, the ratio is lowered — a page drawn at 1.4x is a page, a page
/// whose allocation failed is not — and the rounded-up dimensions may then be a pixel short of the ideal,
/// which is why the pixel bound is checked again before they are used.
pub fn canvas_buffer(
    css_width: f64,
    css_height: f64,
    ratio: f64,
) -> Result<CanvasBuffer, ReaderPagesError> {
    assert_positive_finite(css_width, "the page's CSS width")?;
    assert_positive_finite(css_height, "the page's CSS height")?;
    assert_positive_finite(ratio, "the device pixel ratio")?;

    let wanted = ratio.min(MAX_DEVICE_PIXEL_RATIO);
    let fitted = wanted.min((MAX_CANVAS_PIXELS / (css_width * css_height)).sqrt());

    let rounded_width = (css_width * fitted).ceil().max(1.0);
    let rounded_height = (css_height * fitted).ceil().max(1.0);
    if rounded_width * rounded_height <= MAX_CANVAS_PIXELS {
        return Ok(CanvasBuffer {
            width: rounded_width as u32,
            height: rounded_height as u32,
            ratio: fitted,
        });
    }

    // Rounding up pushed the buffer past the budget. Rounding down cannot: `fitted` is at most the ratio
    // whose exact area is the budget, and flooring both dimensions can only shrink it further.
    Ok(CanvasBuffer {
        width: (css_width * fitted).floor().max(1.0) as u32,
        height: (css_height * fitted).floor().max(1.0) as u32,
        ratio: fitted,
    })
}

/// Names the page under a scroll offset and how far down it that offset sits.
///
/// Used to keep the reading position across a zoom: the layout changes completely, but the page and the
/// fraction of it under the reader's eye are the position, not the pixel offset that used to mean it.
/// `None` when there is no page to anchor to.
pub fn anchor_at(
    layout: &PageLayout,
    scroll_top: f64,
) -> Result<Option<ScrollAnchor>, ReaderPagesError> {
    if !scroll_top.is_finite() {
        return Err(ReaderPagesError::new(format!(
            "the scroll offset must be a finite number, received {scroll_top}"
        )));
    }
    let boxes = &layout.boxes;
    let Some(first) = boxes.first() else {
        return Ok(None);
    };

    let mut chosen = *first;
    let mut nearest_distance = f64::INFINITY;
    for box_ in boxes {
        if box_.top <= scroll_top && scroll_top < box_.top + box_.height {
            chosen = *box_;
            break;
        }
        let distance = if scroll_top < box_.top {
            box_.top - scroll_top
        } else {
            scroll_top - (box_.top + box_.height)
        };
        if distance < nearest_distance {
            nearest_distance = distance;
            chosen = *box_;
        }
    }

    let ratio = ((scroll_top - chosen.top) / chosen.height).clamp(0.0, 1.0);
    Ok(Some(ScrollAnchor {
        page: chosen.page,
        ratio,
    }))
}

/// Where a page and a fraction of it sits in a layout, or `None` when that page is not in it.
pub fn offset_for_anchor(layout: &PageLayout, anchor: ScrollAnchor) -> Option<f64> {
    let box_ = layout
        .boxes
        .iter()
        .find(|candidate| candidate.page == anchor.page)?;
    let ratio = anchor.ratio.clamp(0.0, 1.0);
    Some(box_.top + ratio * box_.height)
}

/// Reads the leading pages' sizes, up to `maxPages`, and stops promptly when asked.
///
/// The pages beyond the bound are returned as `None`, never as a copy of the last measured size: a copy
/// would give a differently shaped page the wrong aspect ratio and stretch it. The layout treats `None`
/// as an explicit placeholder and replaces it as soon as the page is acquired.
///
/// `abort` is checked before every acquisition and again after each one, so an abort both stops asking
/// for the next page and discards a size that arrives late. Which pages were acquired is the caller's
/// business — it supplied the measure operation — so it can release exactly those.
pub struct PageSizeReader {
    page_count: u32,
    sizes: Vec<Option<PageSize>>,
    measured: u32,
    next_to_request: u32,
    limit: u32,
    in_flight: Option<u32>,
    aborted: bool,
}

impl PageSizeReader {
    /// Starts a pass over `page_count` pages, bounded by [`MAX_MEASURED_PAGES`].
    pub fn new(page_count: u32) -> Result<Self, ReaderPagesError> {
        Self::with_max_pages(page_count, MAX_MEASURED_PAGES)
    }

    /// Starts a pass over `page_count` pages, measuring at most `max_pages` of them.
    pub fn with_max_pages(page_count: u32, max_pages: u32) -> Result<Self, ReaderPagesError> {
        assert_whole_number_at_least(max_pages, 1, "the measurement bound")?;
        if page_count < 1 {
            return Err(ReaderPagesError::new(format!(
                "the document reports {page_count} pages, so it has none to lay out"
            )));
        }
        let limit = page_count.min(max_pages);
        Ok(Self {
            page_count,
            sizes: vec![None; page_count as usize],
            measured: 0,
            next_to_request: 1,
            limit,
            in_flight: None,
            aborted: false,
        })
    }

    /// Models `AbortSignal.abort()`: the pass stops asking and discards a late answer.
    pub fn abort(&mut self) {
        self.aborted = true;
    }

    /// Advances to the next page the host must measure, or `None` once every needed page is measured.
    pub fn next_page(&mut self) -> Result<Option<u32>, ReadPageSizesError> {
        if self.next_to_request > self.limit {
            return Ok(None);
        }
        if self.aborted {
            return Err(ReadPageSizesError::Stopped(MeasurementStopped::default()));
        }
        if let Some(page) = self.in_flight {
            return Ok(Some(page));
        }
        let page = self.next_to_request;
        self.in_flight = Some(page);
        Ok(Some(page))
    }

    /// Reports the answer for the page `next_page` asked for.
    pub fn page_measured(
        &mut self,
        page: u32,
        result: Result<PageSize, String>,
    ) -> Result<(), ReadPageSizesError> {
        if self.in_flight != Some(page) {
            return Err(ReadPageSizesError::Invalid(ReaderPagesError::new(format!(
                "page {page} was not the page being measured"
            ))));
        }
        self.in_flight = None;
        let size = match result {
            Ok(size) => size,
            Err(reason) => return Err(ReadPageSizesError::Measure { page, reason }),
        };
        if self.aborted {
            return Err(ReadPageSizesError::Stopped(MeasurementStopped::default()));
        }
        if !size.width.is_finite()
            || !size.height.is_finite()
            || size.width <= 0.0
            || size.height <= 0.0
        {
            return Err(ReadPageSizesError::Invalid(ReaderPagesError::new(format!(
                "page {page} reports a {}×{} size, so it cannot be laid out",
                size.width, size.height
            ))));
        }
        let index = page.saturating_sub(1) as usize;
        if index >= self.sizes.len() {
            return Err(ReadPageSizesError::Invalid(ReaderPagesError::new(format!(
                "page {page} is not one of the {} pages the document reports",
                self.page_count
            ))));
        }
        self.sizes[index] = Some(size);
        self.measured += 1;
        self.next_to_request = page + 1;
        Ok(())
    }

    /// The sizes once every needed page has been measured, with `None` beyond the bound.
    pub fn sizes(&self) -> PageSizes {
        PageSizes {
            sizes: self.sizes.clone(),
            measured: self.measured,
        }
    }
}

/// One page's measured size put into a sizes list, as a new list.
///
/// Used when a page is acquired for drawing: the layout's placeholder is replaced with the page's real
/// size, which is what keeps a differently shaped page from being drawn into the estimate. Refuses a page
/// that is not in the list instead of growing it silently.
pub fn with_page_size(
    sizes: &[Option<PageSize>],
    page: u32,
    size: PageSize,
) -> Result<Vec<Option<PageSize>>, ReaderPagesError> {
    assert_whole_number_at_least(page, 1, "a page number")?;
    if page as usize > sizes.len() {
        return Err(ReaderPagesError::new(format!(
            "page {page} is not one of the {} pages the layout knows",
            sizes.len()
        )));
    }
    assert_positive_finite(size.width, &format!("page {page}'s width"))?;
    assert_positive_finite(size.height, &format!("page {page}'s height"))?;
    let mut next = sizes.to_vec();
    if let Some(slot) = next.get_mut(page as usize - 1) {
        *slot = Some(size);
    }
    Ok(next)
}

/// A draw-start failure: a missing canvas is the one failure a later view retries by itself.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PageDrawError {
    pub reason: String,
    pub missing_canvas: bool,
}

impl PageDrawError {
    pub fn failed(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            missing_canvas: false,
        }
    }

    pub fn missing_canvas(page: u32) -> Self {
        Self {
            reason: format!("page {page} has no canvas to draw into"),
            missing_canvas: true,
        }
    }
}

/// Everything a render set needs from the interface, injected so its ordering can be tested without a
/// canvas.
///
/// `draw` starts one page at one scale into whatever canvas the interface has registered for that page
/// and stores the work under `draw_id`; the set later cancels or releases that same id. The host reports
/// completion with [`PageRenderSet::draw_settled`]. `changed` says the snapshot a component renders from
/// is stale.
pub trait PageRenderPorts {
    fn draw(&mut self, draw_id: u64, page: u32, scale: f64) -> Result<(), PageDrawError>;
    fn cancel_draw(&mut self, draw_id: u64);
    fn release_draw(&mut self, draw_id: u64);
    fn changed(&mut self);
}

/// The pages that could not be drawn, with the reason, so the interface can say so.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FailedPage {
    pub page: u32,
    pub reason: String,
}

/// What the component has to draw right now, as one immutable answer.
#[derive(Clone, PartialEq, Debug)]
pub struct PageRenderSnapshot {
    pub scale: f64,
    /// The pages the window asked for, in the order it asked.
    pub window: Vec<u32>,
    /// The pages whose canvas holds a drawing made at `scale`.
    pub drawn: Vec<u32>,
    /// The pages with a render running.
    pub drawing: Vec<u32>,
    /// The pages that could not be drawn, with the reason.
    pub failed: Vec<FailedPage>,
}

/// The render set: what to draw, what to stop drawing, and what to let go of.
///
/// `set_view` is the whole input. It is idempotent — the same window at the same scale draws nothing twice
/// — and it is where eviction happens: a page that left the window loses its canvas, and a page drawn at
/// the old scale loses it too (the new scale needs a new bitmap, and keeping the old one while the new one
/// is drawn is exactly the memory a continuous reader cannot spare).
///
/// # Cancellation is asynchronous, and so is the accounting
///
/// A render task's `cancel()` only asks a render to stop; its completion arrives later. A set that
/// treated "cancelled" as "finished" would reuse the concurrency slot too early, start a second render on
/// a canvas the first is still writing to, and release a page's resources while a live render still needs
/// them. So a cancelled job moves to *settling* and keeps BOTH its slot and its page until its completion
/// actually arrives; only then is the page released (its canvas buffer and page resources) and the queue
/// advanced. A page is never drawn twice at once for the same reason, whatever the window and zoom churn
/// does.
///
/// Cancellation is not failure: a cancelled job that fails is not recorded as a broken page. A real
/// failure is, and it is released too — a failed render leaves nothing worth keeping — and is retried only
/// when asked (`retry`) or when the scale changes, never on every scroll event.
///
/// # A page with no canvas is not a broken page
///
/// One failure is not about the page at all: the interface had no canvas for it yet. That is not a defect
/// in the drawing, it is the interface saying the slot does not exist — which is exactly what a resumed
/// document looks like for one flush, because the resume moves the scroll offset from inside an effect, so
/// the slots for the page it lands on are created AFTER the window that names them. It is reported like
/// any other failure (a page that cannot be drawn has to be visible as such, never as a blank page), but
/// it is remembered as what it was: the next view of that page — the interface saying the window's
/// canvases exist now — tries it again. A failure that came from the document is NOT retried that way, so
/// a broken page cannot be redrawn on every scroll event.
///
/// `dispose` stops all future work and releases every drawn canvas immediately, but the jobs it cancels
/// stay in *settling*: their canvases and page resources are released when they really stop, even though
/// the set reports no state and starts nothing after disposal. That is what keeps disposal from leaking
/// the renders that were in flight when the reader left.
pub struct PageRenderSet {
    max_concurrent: u32,
    scale: f64,
    window: Vec<u32>,
    drawn: BTreeMap<u32, DrawnEntry>,
    jobs: BTreeMap<u32, RenderJob>,
    settling: BTreeMap<u32, RenderJob>,
    failures: BTreeMap<u32, FailureEntry>,
    disposed: bool,
    next_draw_id: u64,
}

#[derive(Clone)]
struct RenderJob {
    id: u64,
    page: u32,
    scale: f64,
}

struct DrawnEntry {
    scale: f64,
    draw_id: u64,
}

struct FailureEntry {
    reason: String,
    scale: f64,
    needs_canvas: bool,
}

impl PageRenderSet {
    /// Builds a render set limited to `max_concurrent` renders at once
    /// ([`MAX_CONCURRENT_RENDERS`] when `None`).
    pub fn new(max_concurrent: Option<u32>) -> Result<Self, ReaderPagesError> {
        let max_concurrent = max_concurrent.unwrap_or(MAX_CONCURRENT_RENDERS);
        assert_whole_number_at_least(max_concurrent, 1, "the render bound")?;
        Ok(Self {
            max_concurrent,
            scale: 1.0,
            window: Vec::new(),
            drawn: BTreeMap::new(),
            jobs: BTreeMap::new(),
            settling: BTreeMap::new(),
            failures: BTreeMap::new(),
            disposed: false,
            next_draw_id: 0,
        })
    }

    /// Applies one window and one scale.
    ///
    /// The order matters: jobs are cancelled before canvases are released, so nothing is still drawing into
    /// a buffer that is about to be zeroed, and the window is stored before the queue is filled, so a
    /// cancelled job's late settlement cannot start work for a window that has already been replaced.
    pub fn set_view(
        &mut self,
        ports: &mut dyn PageRenderPorts,
        pages: &[u32],
        scale: f64,
    ) -> Result<(), ReaderPagesError> {
        assert_positive_finite(scale, "the render scale")?;
        if self.disposed {
            return Ok(());
        }

        let mut wanted: Vec<u32> = Vec::new();
        for &page in pages {
            assert_whole_number_at_least(page, 1, "a page number")?;
            if !wanted.contains(&page) {
                wanted.push(page);
            }
        }

        let jobs: Vec<RenderJob> = self.jobs.values().cloned().collect();
        for job in jobs {
            if job.scale != scale || !wanted.contains(&job.page) {
                self.cancel_job(ports, &job);
            }
        }

        let evicted: Vec<u32> = self
            .drawn
            .iter()
            .filter(|(page, drawn)| drawn.scale != scale || !wanted.contains(page))
            .map(|(page, _)| *page)
            .collect();
        for page in evicted {
            if let Some(drawn) = self.drawn.remove(&page) {
                ports.release_draw(drawn.draw_id);
            }
        }

        let failed: Vec<u32> = self
            .failures
            .iter()
            .filter(|(page, failure)| {
                failure.needs_canvas || failure.scale != scale || !wanted.contains(page)
            })
            .map(|(page, _)| *page)
            .collect();
        for page in failed {
            self.failures.remove(&page);
        }

        self.scale = scale;
        self.window = wanted;
        self.progress(ports);
        ports.changed();
        Ok(())
    }

    /// Tries one failed page again, if it is still in the window.
    pub fn retry(&mut self, ports: &mut dyn PageRenderPorts, page: u32) {
        if self.disposed {
            return;
        }
        if !self.window.contains(&page) {
            return;
        }
        if self.failures.remove(&page).is_none() {
            return;
        }
        self.progress(ports);
        ports.changed();
    }

    /// The route is leaving: cancel the work, release every drawn canvas, and stop accepting views.
    pub fn dispose(&mut self, ports: &mut dyn PageRenderPorts) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        let jobs: Vec<RenderJob> = self.jobs.values().cloned().collect();
        for job in jobs {
            self.cancel_job(ports, &job);
        }
        let drawn_pages: Vec<u32> = self.drawn.keys().copied().collect();
        for page in drawn_pages {
            if let Some(drawn) = self.drawn.remove(&page) {
                ports.release_draw(drawn.draw_id);
            }
        }
        self.window.clear();
        self.failures.clear();
        ports.changed();
    }

    /// Reports that the draw `draw_id` finished (`Ok(())`) or failed (`Err(reason)`).
    pub fn draw_settled(
        &mut self,
        ports: &mut dyn PageRenderPorts,
        draw_id: u64,
        outcome: Result<(), String>,
    ) {
        let active_page = self
            .jobs
            .iter()
            .find(|(_, job)| job.id == draw_id)
            .map(|(page, _)| *page);
        if let Some(page) = active_page {
            let Some(job) = self.jobs.remove(&page) else {
                return;
            };
            match outcome {
                Err(reason) => {
                    self.failures.insert(
                        page,
                        FailureEntry {
                            reason,
                            scale: job.scale,
                            needs_canvas: false,
                        },
                    );
                    ports.release_draw(job.id);
                }
                Ok(()) => {
                    self.drawn.insert(
                        page,
                        DrawnEntry {
                            scale: job.scale,
                            draw_id: job.id,
                        },
                    );
                }
            }
            if self.disposed {
                return;
            }
            self.progress(ports);
            ports.changed();
            return;
        }

        let settling_page = self
            .settling
            .iter()
            .find(|(_, job)| job.id == draw_id)
            .map(|(page, _)| *page);
        if let Some(page) = settling_page {
            let Some(job) = self.settling.remove(&page) else {
                return;
            };
            ports.release_draw(job.id);
            if self.disposed {
                return;
            }
            self.progress(ports);
            ports.changed();
        }
    }

    /// A fresh, sorted snapshot.
    ///
    /// `drawing` is the renders genuinely running: a page whose render was cancelled is not drawing any
    /// more, it is waiting, and the interface says so instead of showing a progress claim that is over.
    ///
    /// The arrays are copies: a component that sorts or slices what it was handed must not be able to
    /// change what the set believes about itself.
    pub fn snapshot(&self) -> PageRenderSnapshot {
        PageRenderSnapshot {
            scale: self.scale,
            window: self.window.clone(),
            drawn: self.drawn.keys().copied().collect(),
            drawing: self.jobs.keys().copied().collect(),
            failed: self
                .failures
                .iter()
                .map(|(page, failure)| FailedPage {
                    page: *page,
                    reason: failure.reason.clone(),
                })
                .collect(),
        }
    }

    /// Whether the set is holding anything for a page: a drawn canvas, a running render, or a cancelled one
    /// that has not stopped yet.
    ///
    /// The component asks this before cleaning up a page it only measured: a proxy a render is using must be
    /// released by that render's own handle, not under it.
    pub fn is_in_use(&self, page: u32) -> bool {
        self.drawn.contains_key(&page)
            || self.jobs.contains_key(&page)
            || self.settling.contains_key(&page)
    }

    fn cancel_job(&mut self, ports: &mut dyn PageRenderPorts, job: &RenderJob) {
        let current = self
            .jobs
            .get(&job.page)
            .is_some_and(|entry| entry.id == job.id);
        if !current {
            return;
        }
        self.jobs.remove(&job.page);
        // The slot and the page stay taken: the render may still be writing to its canvas and using its
        // page.
        self.settling.insert(job.page, job.clone());
        ports.cancel_draw(job.id);
    }

    fn in_flight(&self) -> usize {
        self.jobs.len() + self.settling.len()
    }

    fn busy(&self, page: u32) -> bool {
        self.jobs.contains_key(&page) || self.settling.contains_key(&page)
    }

    /// Starts what the window wants and the bounds allow, in window order.
    fn progress(&mut self, ports: &mut dyn PageRenderPorts) {
        if self.disposed {
            return;
        }
        let window = self.window.clone();
        for page in window {
            if self.in_flight() >= self.max_concurrent as usize {
                return;
            }
            if self
                .drawn
                .get(&page)
                .is_some_and(|drawn| drawn.scale == self.scale)
            {
                continue;
            }
            if self.busy(page) {
                continue;
            }
            if self.failures.contains_key(&page) {
                continue;
            }
            self.start(ports, page);
        }
    }

    fn start(&mut self, ports: &mut dyn PageRenderPorts, page: u32) {
        let scale = self.scale;
        self.next_draw_id += 1;
        let draw_id = self.next_draw_id;
        match ports.draw(draw_id, page, scale) {
            Ok(()) => {
                self.jobs.insert(
                    page,
                    RenderJob {
                        id: draw_id,
                        page,
                        scale,
                    },
                );
            }
            Err(error) => {
                self.failures.insert(
                    page,
                    FailureEntry {
                        reason: error.reason,
                        scale,
                        needs_canvas: error.missing_canvas,
                    },
                );
            }
        }
    }
}

/// Opaque canvas identity the host assigns to one page slot.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CanvasId(pub u64);

/// What releasing one page's resources did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CleanupOutcome {
    /// The resources were released; the page's ownership record may be dropped.
    Cleaned,
    /// The script refused (pdf.js `cleanup()` returned `false`); a later owner's release may retry.
    Refused,
    /// The cleanup call failed (threw); treated exactly as a refusal.
    Failed(String),
}

/// The document/page/canvas operations the GPUI shell provides to a [`PageSession`].
///
/// This is the Rust shape of the TypeScript `ReaderDocument` / `ReaderPage` / `ReaderRenderTask` /
/// `PageRenderPorts` bundle: a PDF document gives its page count, acquisition of a page (answered as its
/// native size at scale 1), cleanup of page resources, and the shell owns the canvases and the render
/// tasks. The shell implements this over `mirk_scan::{document_geometry, render_page}`; this crate never
/// depends on `mirk-scan` or gpui.
pub trait ReaderHost {
    /// The document's page count (`PDFDocumentProxy.numPages`).
    fn num_pages(&self) -> u32;

    /// Starts acquiring `page` (1-based) under `request_id`. The host reports the page's native size at
    /// scale 1, or a failure reason, through [`PageSession::page_request_settled`].
    fn acquire_page(&mut self, request_id: u64, page: u32);

    /// Releases the resources one page allocated (`ReaderPage.cleanup`).
    fn cleanup_page(&mut self, page: u32) -> CleanupOutcome;

    /// The canvas currently registered for `page`, or `None` when its slot does not exist yet.
    fn canvas(&mut self, page: u32) -> Option<CanvasId>;

    /// Sets the canvas' device-pixel buffer and its CSS dimensions.
    fn configure_canvas(
        &mut self,
        canvas: CanvasId,
        buffer: CanvasBuffer,
        css_width: f64,
        css_height: f64,
    );

    /// Zeroes/releases exactly the `canvas` the draw captured.
    fn clear_canvas(&mut self, canvas: CanvasId);

    /// Starts rendering `page` into `canvas` at `viewport` (the page's size at the render scale,
    /// `atScale * buffer.ratio`). The host reports completion through [`PageSession::render_settled`].
    /// `Err(reason)` is a synchronous start failure.
    fn start_render(
        &mut self,
        render_id: u64,
        page: u32,
        canvas: CanvasId,
        viewport: PageSize,
    ) -> Result<(), String>;

    /// Asks the host to cancel a running render; its completion still arrives through `render_settled`.
    fn cancel_render(&mut self, render_id: u64);

    /// The session's render state changed.
    fn changed(&mut self);

    /// The page's own native size was read the moment it was acquired, so an estimated layout can be
    /// corrected. Optional (the shell usually records it).
    fn page_measured(&mut self, _page: u32, _size: PageSize) {}
}

/// Per-document page ownership, shared by every session of the same document instance.
///
/// PDF loaders cache ONE page proxy per document and page. So two readers of the same document — or a
/// replacement A → B → A that hands A back — share those page objects, and cleanup cannot be a per-reader
/// decision. It may only run when no owner of that document and page is left; otherwise a reader could
/// release resources under another reader's live render. The registry lives with the document instance
/// (an `Rc` shared by its sessions), the way the TypeScript `WeakMap` is keyed by the document object.
///
/// Each page has ONE record, and each acquisition is one claim on it. The record remembers whether a
/// cleanup attempt is already waiting on the page's request, so several claims released before that
/// request settles produce one attempt rather than one cleanup each. A callback re-reads the record it
/// was created for: a newer owner's claim is never erased, and a page is never cleaned while an owner is
/// left.
pub struct PageOwnership {
    inner: RefCell<OwnershipInner>,
}

struct OwnershipInner {
    next_record_id: u64,
    records: HashMap<u32, PageRecord>,
}

struct PageRecord {
    id: u64,
    owners: u32,
    awaiting: bool,
}

impl Default for PageOwnership {
    fn default() -> Self {
        Self::new()
    }
}

impl PageOwnership {
    pub fn new() -> Self {
        Self {
            inner: RefCell::new(OwnershipInner {
                next_record_id: 0,
                records: HashMap::new(),
            }),
        }
    }

    /// Registers one acquisition's claim on a page of this document and answers the record's id.
    fn claim(&self, page: u32) -> u64 {
        let mut inner = self.inner.borrow_mut();
        if let Some(record) = inner.records.get_mut(&page) {
            record.owners += 1;
            return record.id;
        }
        inner.next_record_id += 1;
        let id = inner.next_record_id;
        inner.records.insert(
            page,
            PageRecord {
                id,
                owners: 1,
                awaiting: false,
            },
        );
        id
    }

    /// Releases a claim whose acquisition has not settled yet. Answers whether this release attached a
    /// cleanup attempt to that pending promise (owners reached zero and none was already waiting).
    fn release_pending(&self, page: u32, record_id: u64) -> bool {
        let mut inner = self.inner.borrow_mut();
        let Some(record) = inner.records.get_mut(&page) else {
            return false;
        };
        if record.id != record_id {
            return false;
        }
        record.owners = record.owners.saturating_sub(1);
        if record.owners > 0 || record.awaiting {
            return false;
        }
        record.awaiting = true;
        true
    }

    /// Releases a claim whose acquisition already resolved successfully; answers the record id when a
    /// cleanup attempt should run now.
    fn release_ready(&self, page: u32, record_id: u64) -> Option<u64> {
        let mut inner = self.inner.borrow_mut();
        let record = inner.records.get_mut(&page)?;
        if record.id != record_id {
            return None;
        }
        record.owners = record.owners.saturating_sub(1);
        if record.owners > 0 || record.awaiting {
            return None;
        }
        Some(record_id)
    }

    /// Releases a claim whose acquisition rejected: no page object exists, so nothing is cleaned and a
    /// record with no owners left is forgotten.
    fn release_failed(&self, page: u32, record_id: u64) {
        let mut inner = self.inner.borrow_mut();
        let matches_current = inner
            .records
            .get(&page)
            .is_some_and(|record| record.id == record_id);
        if !matches_current {
            return;
        }
        let mut remove = false;
        if let Some(record) = inner.records.get_mut(&page) {
            record.owners = record.owners.saturating_sub(1);
            if record.owners == 0 && !record.awaiting {
                remove = true;
            }
        }
        if remove {
            inner.records.remove(&page);
        }
    }

    /// The pending acquisition a released claim was waiting on has settled. Clears the waiting flag and,
    /// for a success with no owners left, answers the record id when cleanup should run.
    fn awaiting_settled(&self, page: u32, record_id: u64, succeeded: bool) -> Option<u64> {
        let mut inner = self.inner.borrow_mut();
        let current = inner
            .records
            .get(&page)
            .is_some_and(|record| record.id == record_id);
        if !current {
            return None;
        }
        let mut remove = false;
        if let Some(record) = inner.records.get_mut(&page) {
            record.awaiting = false;
            if record.owners > 0 {
                return None;
            }
            if !succeeded {
                remove = true;
            }
        }
        if remove {
            inner.records.remove(&page);
            return None;
        }
        Some(record_id)
    }

    /// Dropped the record when a cleanup succeeded and no newer owner claimed the page meanwhile.
    fn cleanup_succeeded(&self, page: u32, record_id: u64) {
        let mut inner = self.inner.borrow_mut();
        let remove = inner
            .records
            .get(&page)
            .is_some_and(|record| record.id == record_id && record.owners == 0);
        if remove {
            inner.records.remove(&page);
        }
    }
}

/// The options of one [`PageSession`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PageSessionOptions {
    /// The document's generation; the interface keys its canvases by it.
    pub generation: u32,
    /// The screen's device pixel ratio, capped per canvas by [`canvas_buffer`].
    pub pixel_ratio: f64,
    /// How many renders may run at once; `None` uses [`MAX_CONCURRENT_RENDERS`].
    pub max_concurrent: Option<u32>,
}

impl PageSessionOptions {
    pub fn new(generation: u32, pixel_ratio: f64) -> Self {
        Self {
            generation,
            pixel_ratio,
            max_concurrent: None,
        }
    }

    pub fn with_max_concurrent(mut self, max_concurrent: u32) -> Self {
        self.max_concurrent = Some(max_concurrent);
        self
    }
}

/// Everything that belongs to ONE document, so a replaced document cannot touch the next one.
///
/// A reader can be handed a different document while the previous one still has pages being acquired,
/// renders being cancelled and cleanups queued. Those completions arrive later, and the danger is that
/// they reach state that now belongs to somebody else: an old acquisition answering a new document's
/// render, an old cancellation zeroing a new document's canvas, an old measurement cleaning a new
/// document's page. The cache is therefore per session, not per page number:
///
/// - the proxy cache and the measured pages belong to this document alone. A late old acquisition can
///   only ever resolve, render and clean its own page objects; the new document has different ones for
///   the same numbers.
/// - the owned pages record what this document's draws have taken and not yet released, so measurement
///   cleanup never pulls a page out from under a live render.
/// - `retire` stops the session: it refuses new acquisitions and disposes its render set. A completion
///   that was already in flight still releases ITS canvas and ITS page, because the draw captured them,
///   and then touches nothing else.
///
/// Canvases are host-owned and keyed by the session's generation by the shell, so a page's canvas from one
/// document is a different element from the next document's.
pub struct PageSession {
    renders: PageRenderSet,
    core: SessionCore,
}

struct SessionCore {
    generation: u32,
    pixel_ratio: f64,
    host: Box<dyn ReaderHost>,
    ownership: Rc<PageOwnership>,
    proxies: HashMap<u32, u64>,
    acquisitions: HashMap<u64, Acquisition>,
    next_acquisition_id: u64,
    measured_pages: BTreeSet<u32>,
    owned_pages: BTreeSet<u32>,
    retired: bool,
    draws: HashMap<u64, SessionDraw>,
    next_measurement_id: u64,
    measurements: HashMap<u64, MeasurementState>,
    pending_ops: VecDeque<SessionOp>,
}

#[derive(Clone, PartialEq, Debug)]
enum AcquisitionStatus {
    Pending,
    Ready(PageSize),
    Failed(String),
}

struct Acquisition {
    page: u32,
    status: AcquisitionStatus,
    released: bool,
    record_id: u64,
    waiting_draws: Vec<u64>,
    waiting_measurements: Vec<u64>,
    pending_cleanup: Option<u64>,
}

struct SessionDraw {
    page: u32,
    scale: f64,
    canvas: CanvasId,
    acquisition_id: u64,
    cancelled: bool,
    released: bool,
    render_started: bool,
    composite_settled: bool,
}

struct MeasurementState {
    result: Option<Result<PageSize, ReaderPagesError>>,
}

enum SessionOp {
    ContinueDraw(u64),
    SettleDraw(u64, Result<(), String>),
}

struct SessionPorts<'a> {
    core: &'a mut SessionCore,
}

impl PageRenderPorts for SessionPorts<'_> {
    fn draw(&mut self, draw_id: u64, page: u32, scale: f64) -> Result<(), PageDrawError> {
        self.core.begin_draw(draw_id, page, scale)
    }

    fn cancel_draw(&mut self, draw_id: u64) {
        self.core.cancel_draw(draw_id);
    }

    fn release_draw(&mut self, draw_id: u64) {
        self.core.release_draw(draw_id);
    }

    fn changed(&mut self) {
        self.core.host.changed();
    }
}

impl SessionCore {
    fn acquire(&mut self, page: u32) -> Result<u64, ReaderPagesError> {
        // Every acquisition goes through here, so a retired session can never ask the document for a
        // page — which may already be destroyed — whether the request comes from a render, a
        // measurement or a draw.
        if self.retired {
            return Err(ReaderPagesError::new(format!(
                "page {page} belongs to a document that has been replaced and cannot be acquired"
            )));
        }
        if let Some(id) = self.proxies.get(&page).copied() {
            return Ok(id);
        }
        self.next_acquisition_id += 1;
        let id = self.next_acquisition_id;
        let record_id = self.ownership.claim(page);
        self.acquisitions.insert(
            id,
            Acquisition {
                page,
                status: AcquisitionStatus::Pending,
                released: false,
                record_id,
                waiting_draws: Vec::new(),
                waiting_measurements: Vec::new(),
                pending_cleanup: None,
            },
        );
        self.proxies.insert(page, id);
        self.host.acquire_page(id, page);
        Ok(id)
    }

    /// Gives up one acquisition's claim, exactly once.
    fn release_acquisition(&mut self, acquisition_id: u64) {
        let Some(acquisition) = self.acquisitions.get(&acquisition_id) else {
            return;
        };
        if acquisition.released {
            return;
        }
        let page = acquisition.page;
        let record_id = acquisition.record_id;
        let status = acquisition.status.clone();
        if let Some(entry) = self.acquisitions.get_mut(&acquisition_id) {
            entry.released = true;
        }
        if self.proxies.get(&page).copied() == Some(acquisition_id) {
            self.proxies.remove(&page);
        }
        match status {
            AcquisitionStatus::Pending => {
                if self.ownership.release_pending(page, record_id) {
                    if let Some(entry) = self.acquisitions.get_mut(&acquisition_id) {
                        entry.pending_cleanup = Some(record_id);
                    }
                }
            }
            AcquisitionStatus::Ready(_) => {
                if let Some(record_id) = self.ownership.release_ready(page, record_id) {
                    self.perform_cleanup(page, record_id);
                }
            }
            AcquisitionStatus::Failed(_) => {
                self.ownership.release_failed(page, record_id);
            }
        }
    }

    fn perform_cleanup(&mut self, page: u32, record_id: u64) {
        let outcome = self.host.cleanup_page(page);
        if matches!(outcome, CleanupOutcome::Cleaned) {
            self.ownership.cleanup_succeeded(page, record_id);
        }
    }

    fn release_measured_pages(&mut self) {
        let pages: Vec<u32> = self.measured_pages.iter().copied().collect();
        for page in pages {
            self.measured_pages.remove(&page);
            if self.owned_pages.contains(&page) {
                continue;
            }
            if let Some(acquisition_id) = self.proxies.get(&page).copied() {
                self.release_acquisition(acquisition_id);
            }
        }
    }

    fn measure_page_size(&mut self, page: u32) -> Result<u64, ReaderPagesError> {
        let acquisition_id = self.acquire(page)?;
        // Recorded BEFORE the acquisition settles: a claim still in flight when the pass stops is still
        // this session's to give up, instead of being held until the request happens to settle.
        self.measured_pages.insert(page);
        self.next_measurement_id += 1;
        let measurement_id = self.next_measurement_id;
        self.measurements
            .insert(measurement_id, MeasurementState { result: None });
        let status = self
            .acquisitions
            .get(&acquisition_id)
            .map(|acquisition| acquisition.status.clone())
            .unwrap_or(AcquisitionStatus::Pending);
        match status {
            AcquisitionStatus::Ready(size) => {
                if let Some(entry) = self.measurements.get_mut(&measurement_id) {
                    entry.result = Some(Ok(size));
                }
            }
            AcquisitionStatus::Failed(reason) => {
                if let Some(entry) = self.measurements.get_mut(&measurement_id) {
                    entry.result = Some(Err(ReaderPagesError::new(reason)));
                }
            }
            AcquisitionStatus::Pending => {
                if let Some(acquisition) = self.acquisitions.get_mut(&acquisition_id) {
                    acquisition.waiting_measurements.push(measurement_id);
                }
            }
        }
        Ok(measurement_id)
    }

    fn begin_draw(&mut self, draw_id: u64, page: u32, scale: f64) -> Result<(), PageDrawError> {
        if self.retired {
            return Err(PageDrawError::failed(format!(
                "page {page} belongs to a document that has been replaced"
            )));
        }
        let Some(canvas) = self.host.canvas(page) else {
            return Err(PageDrawError::missing_canvas(page));
        };
        let acquisition_id = match self.acquire(page) {
            Ok(id) => id,
            Err(error) => return Err(PageDrawError::failed(error.message().to_string())),
        };
        self.owned_pages.insert(page);
        self.draws.insert(
            draw_id,
            SessionDraw {
                page,
                scale,
                canvas,
                acquisition_id,
                cancelled: false,
                released: false,
                render_started: false,
                composite_settled: false,
            },
        );
        let status = self
            .acquisitions
            .get(&acquisition_id)
            .map(|acquisition| acquisition.status.clone())
            .unwrap_or(AcquisitionStatus::Pending);
        match status {
            AcquisitionStatus::Ready(_) => {
                self.pending_ops.push_back(SessionOp::ContinueDraw(draw_id));
            }
            AcquisitionStatus::Pending => {
                if let Some(acquisition) = self.acquisitions.get_mut(&acquisition_id) {
                    acquisition.waiting_draws.push(draw_id);
                }
            }
            AcquisitionStatus::Failed(reason) => {
                self.queue_settle_draw(draw_id, Err(reason));
            }
        }
        Ok(())
    }

    fn cancel_draw(&mut self, draw_id: u64) {
        let Some(draw) = self.draws.get(&draw_id) else {
            return;
        };
        if draw.cancelled {
            return;
        }
        let render_started = draw.render_started;
        if let Some(entry) = self.draws.get_mut(&draw_id) {
            entry.cancelled = true;
        }
        if render_started {
            self.host.cancel_render(draw_id);
        }
    }

    fn release_draw(&mut self, draw_id: u64) {
        let Some(draw) = self.draws.get(&draw_id) else {
            return;
        };
        if draw.released {
            return;
        }
        let page = draw.page;
        let canvas = draw.canvas;
        let acquisition_id = draw.acquisition_id;
        if let Some(entry) = self.draws.get_mut(&draw_id) {
            entry.released = true;
        }
        self.owned_pages.remove(&page);
        // This draw's own canvas element, captured when it started. Never "the page's canvas": a slot
        // can leave and come back, and another document may have a canvas for the same page number.
        self.host.clear_canvas(canvas);
        self.release_acquisition(acquisition_id);
    }

    fn continue_draw(&mut self, draw_id: u64) {
        let Some(draw) = self.draws.get(&draw_id) else {
            return;
        };
        if draw.composite_settled || draw.released {
            return;
        }
        let page = draw.page;
        let scale = draw.scale;
        let canvas = draw.canvas;
        let acquisition_id = draw.acquisition_id;
        let cancelled = draw.cancelled;
        if cancelled || self.retired {
            self.queue_settle_draw(draw_id, Err(format!("page {page} is no longer wanted")));
            return;
        }
        let status = self
            .acquisitions
            .get(&acquisition_id)
            .map(|acquisition| acquisition.status.clone())
            .unwrap_or(AcquisitionStatus::Pending);
        let size = match status {
            AcquisitionStatus::Ready(size) => size,
            AcquisitionStatus::Failed(reason) => {
                self.queue_settle_draw(draw_id, Err(reason));
                return;
            }
            AcquisitionStatus::Pending => {
                if let Some(acquisition) = self.acquisitions.get_mut(&acquisition_id) {
                    acquisition.waiting_draws.push(draw_id);
                }
                return;
            }
        };

        // The page's own size is read at 1:1 and the drawing size at the current zoom. They are
        // different facts: the correction must store the page's size, or the layout would scale an
        // already scaled one.
        let css_width = size.width * scale;
        let css_height = size.height * scale;
        let buffer = match canvas_buffer(css_width, css_height, self.pixel_ratio) {
            Ok(buffer) => buffer,
            Err(error) => {
                self.queue_settle_draw(draw_id, Err(error.message().to_string()));
                return;
            }
        };
        self.host
            .configure_canvas(canvas, buffer, css_width, css_height);
        self.host.page_measured(page, size);

        let viewport = PageSize {
            width: size.width * scale * buffer.ratio,
            height: size.height * scale * buffer.ratio,
        };
        match self.host.start_render(draw_id, page, canvas, viewport) {
            Ok(()) => {
                if let Some(entry) = self.draws.get_mut(&draw_id) {
                    entry.render_started = true;
                }
            }
            Err(reason) => {
                self.queue_settle_draw(draw_id, Err(reason));
            }
        }
    }

    fn queue_settle_draw(&mut self, draw_id: u64, outcome: Result<(), String>) {
        let Some(draw) = self.draws.get_mut(&draw_id) else {
            return;
        };
        if draw.composite_settled {
            return;
        }
        draw.composite_settled = true;
        self.pending_ops
            .push_back(SessionOp::SettleDraw(draw_id, outcome));
    }

    fn handle_page_request_settled(&mut self, request_id: u64, outcome: Result<PageSize, String>) {
        let Some(acquisition) = self.acquisitions.get(&request_id) else {
            return;
        };
        if !matches!(acquisition.status, AcquisitionStatus::Pending) {
            return;
        }
        let page = acquisition.page;
        let released = acquisition.released;
        let pending_cleanup = acquisition.pending_cleanup;
        let succeeded = outcome.is_ok();
        let status = match outcome {
            Ok(size) => AcquisitionStatus::Ready(size),
            Err(reason) => AcquisitionStatus::Failed(reason),
        };
        if let Some(entry) = self.acquisitions.get_mut(&request_id) {
            entry.status = status.clone();
            entry.pending_cleanup = None;
        }

        if let Some(record_id) = pending_cleanup {
            if let Some(record_id) = self.ownership.awaiting_settled(page, record_id, succeeded) {
                self.perform_cleanup(page, record_id);
            }
        }
        if matches!(status, AcquisitionStatus::Failed(_)) && !released {
            self.release_acquisition(request_id);
        }

        let (waiting_draws, waiting_measurements) = match self.acquisitions.get_mut(&request_id) {
            Some(entry) => (
                std::mem::take(&mut entry.waiting_draws),
                std::mem::take(&mut entry.waiting_measurements),
            ),
            None => (Vec::new(), Vec::new()),
        };

        for measurement_id in waiting_measurements {
            if let Some(entry) = self.measurements.get_mut(&measurement_id) {
                let result = if self.retired {
                    Err(ReaderPagesError::new(format!(
                        "page {page} was measured for a document that has been replaced"
                    )))
                } else {
                    match &status {
                        AcquisitionStatus::Ready(size) => Ok(*size),
                        AcquisitionStatus::Failed(reason) => {
                            Err(ReaderPagesError::new(reason.clone()))
                        }
                        AcquisitionStatus::Pending => {
                            Err(ReaderPagesError::new("the page request did not settle"))
                        }
                    }
                };
                entry.result = Some(result);
            }
        }

        for draw_id in waiting_draws {
            match &status {
                AcquisitionStatus::Ready(_) => {
                    self.pending_ops.push_back(SessionOp::ContinueDraw(draw_id));
                }
                AcquisitionStatus::Failed(reason) => {
                    self.queue_settle_draw(draw_id, Err(reason.clone()));
                }
                AcquisitionStatus::Pending => {}
            }
        }
    }

    fn handle_render_settled(&mut self, render_id: u64, outcome: Result<(), String>) {
        let Some(draw) = self.draws.get(&render_id) else {
            return;
        };
        if !draw.render_started || draw.composite_settled || draw.released {
            return;
        }
        self.queue_settle_draw(render_id, outcome);
    }
}

impl PageSession {
    /// Builds the session for one document instance and one [`PageOwnership`] shared by every session of
    /// that same document.
    pub fn new<H: ReaderHost + 'static>(
        host: H,
        ownership: Rc<PageOwnership>,
        options: PageSessionOptions,
    ) -> Result<Self, ReaderPagesError> {
        let renders = PageRenderSet::new(options.max_concurrent)?;
        Ok(Self {
            renders,
            core: SessionCore {
                generation: options.generation,
                pixel_ratio: options.pixel_ratio,
                host: Box::new(host),
                ownership,
                proxies: HashMap::new(),
                acquisitions: HashMap::new(),
                next_acquisition_id: 0,
                measured_pages: BTreeSet::new(),
                owned_pages: BTreeSet::new(),
                retired: false,
                draws: HashMap::new(),
                next_measurement_id: 0,
                measurements: HashMap::new(),
                pending_ops: VecDeque::new(),
            },
        })
    }

    /// The document's generation.
    pub fn generation(&self) -> u32 {
        self.core.generation
    }

    /// The document's page count.
    pub fn num_pages(&self) -> u32 {
        self.core.host.num_pages()
    }

    /// Whether this document has been replaced; a retired session starts no new work.
    pub fn retired(&self) -> bool {
        self.core.retired
    }

    /// The page proxy for this document, cached the way the document caches it. Repeated calls answer the
    /// same acquisition id, so a measurement and a render of the same page share one acquisition. A
    /// retired session refuses synchronously: a late pass must not ask the document — which may already be
    /// destroyed — for another page.
    pub fn page_proxy(&mut self, page: u32) -> Result<u64, ReaderPagesError> {
        self.core.acquire(page)
    }

    /// The settled answer of an acquisition id: its native size, or the failure reason.
    pub fn acquisition_result(&self, acquisition_id: u64) -> Option<Result<PageSize, String>> {
        let acquisition = self.core.acquisitions.get(&acquisition_id)?;
        match &acquisition.status {
            AcquisitionStatus::Pending => None,
            AcquisitionStatus::Ready(size) => Some(Ok(*size)),
            AcquisitionStatus::Failed(reason) => Some(Err(reason.clone())),
        }
    }

    /// One page's own size, for a layout that only had an estimate. The returned id answers through
    /// [`PageSession::measurement_result`].
    ///
    /// The page is recorded BEFORE its acquisition settles, so a size that arrives after the document was
    /// replaced is still something this session can clean up — its own page, never the new document's.
    pub fn measure_page_size(&mut self, page: u32) -> Result<u64, ReaderPagesError> {
        self.core.measure_page_size(page)
    }

    /// The settled answer of a measurement id, or `None` while it is pending.
    pub fn measurement_result(
        &self,
        measurement_id: u64,
    ) -> Option<Result<PageSize, ReaderPagesError>> {
        self.core
            .measurements
            .get(&measurement_id)
            .and_then(|entry| entry.result.clone())
    }

    /// Gives back the pages a stopped measurement pass acquired.
    ///
    /// A page a draw is holding is skipped: that draw's release owns it, and cleaning it here could pull
    /// the proxy out from under a live render. Only this document's proxies are ever touched.
    pub fn release_measured_pages(&mut self) {
        self.core.release_measured_pages();
    }

    /// Applies one window and one scale to this session's render set.
    pub fn set_view(&mut self, pages: &[u32], scale: f64) -> Result<(), ReaderPagesError> {
        {
            let mut ports = SessionPorts {
                core: &mut self.core,
            };
            self.renders.set_view(&mut ports, pages, scale)?;
        }
        self.pump();
        Ok(())
    }

    /// Tries a failed page in this document again, if it is still in its window.
    pub fn retry(&mut self, page: u32) {
        if self.core.retired {
            return;
        }
        {
            let mut ports = SessionPorts {
                core: &mut self.core,
            };
            self.renders.retry(&mut ports, page);
        }
        self.pump();
    }

    /// The render set's current snapshot.
    pub fn snapshot(&self) -> PageRenderSnapshot {
        self.renders.snapshot()
    }

    /// Whether the render set is holding anything for `page`.
    pub fn is_in_use(&self, page: u32) -> bool {
        self.renders.is_in_use(page)
    }

    /// Stops the session for good: no new acquisitions, its measured claims released, its renders
    /// disposed.
    ///
    /// Measurement claims are released here rather than left to the caller, so a session that is simply
    /// dropped cannot hold a shared page alive forever. Pages a draw still owns are skipped: their handles
    /// release them when they settle.
    pub fn retire(&mut self) {
        if self.core.retired {
            return;
        }
        self.core.retired = true;
        self.core.release_measured_pages();
        {
            let mut ports = SessionPorts {
                core: &mut self.core,
            };
            self.renders.dispose(&mut ports);
        }
        self.pump();
    }

    /// Reports that the host finished acquiring `request_id`: the page's native size or a failure reason.
    pub fn page_request_settled(&mut self, request_id: u64, outcome: Result<PageSize, String>) {
        self.core.handle_page_request_settled(request_id, outcome);
        self.pump();
    }

    /// Reports that the host finished (or failed, or stopped) render `render_id`.
    pub fn render_settled(&mut self, render_id: u64, outcome: Result<(), String>) {
        self.core.handle_render_settled(render_id, outcome);
        self.pump();
    }

    fn pump(&mut self) {
        while let Some(op) = self.core.pending_ops.pop_front() {
            match op {
                SessionOp::ContinueDraw(draw_id) => self.core.continue_draw(draw_id),
                SessionOp::SettleDraw(draw_id, outcome) => {
                    let mut ports = SessionPorts {
                        core: &mut self.core,
                    };
                    self.renders.draw_settled(&mut ports, draw_id, outcome);
                }
            }
        }
    }
}

/// Guards a scroll offset that has to be written after the interface has the stack's new height.
///
/// Three things can make such a restore wrong: a newer restore (a second zoom, a size correction), the
/// reader scrolling in the meantime, and a document that was replaced while the restore was queued. Each
/// bumps the token — `begin` for a new restore, `invalidate` for a scroll or a replacement — and the
/// deferred write only happens if its token is still the current one.
#[derive(Debug, Default)]
pub struct ScrollRestoreGuard {
    token: u64,
}

impl ScrollRestoreGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a pending restore and answers the token it must still hold to be applied.
    pub fn begin(&mut self) -> u64 {
        self.token += 1;
        self.token
    }

    /// Whether that restore may still run.
    pub fn is_current(&self, token: u64) -> bool {
        token == self.token
    }

    /// Drops every pending restore: the reader scrolled, or the reader/document went away.
    pub fn invalidate(&mut self) {
        self.token += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::FitRule;
    use std::cell::Cell;

    const SIZES: [Option<PageSize>; 4] = [
        Some(PageSize {
            width: 300.0,
            height: 400.0,
        }),
        Some(PageSize {
            width: 300.0,
            height: 400.0,
        }),
        Some(PageSize {
            width: 300.0,
            height: 400.0,
        }),
        Some(PageSize {
            width: 300.0,
            height: 400.0,
        }),
    ];

    const GAP: f64 = 24.0;

    fn size(width: f64, height: f64) -> PageSize {
        PageSize { width, height }
    }

    fn some(width: f64, height: f64) -> Option<PageSize> {
        Some(size(width, height))
    }

    fn layout_error(result: Result<PageLayout, ReaderPagesError>) -> ReaderPagesError {
        match result {
            Ok(_) => panic!("expected a layout error"),
            Err(error) => error,
        }
    }

    fn window_error(result: Result<PageWindow, ReaderPagesError>) -> ReaderPagesError {
        match result {
            Ok(_) => panic!("expected a window error"),
            Err(error) => error,
        }
    }

    fn layout(sizes: &[Option<PageSize>], scale: f64, gap: f64) -> PageLayout {
        match page_layout(sizes, LayoutOptions::new(scale).with_gap(gap)) {
            Ok(layout) => layout,
            Err(error) => panic!("layout failed: {error}"),
        }
    }

    #[test]
    fn places_every_page_below_the_previous_one_with_one_gap_between_them() {
        let result = layout(&SIZES, 1.0, GAP);
        let rows: Vec<(u32, f64, f64)> = result
            .boxes
            .iter()
            .map(|box_| (box_.page, box_.top, box_.height))
            .collect();
        assert_eq!(
            rows,
            vec![
                (1, 0.0, 400.0),
                (2, 424.0, 400.0),
                (3, 848.0, 400.0),
                (4, 1272.0, 400.0)
            ]
        );
        assert_eq!(result.height, 1672.0);
        assert_eq!(result.width, 300.0);
    }

    #[test]
    fn scales_both_dimensions_and_the_gaps_stay_between_pages_at_the_new_size() {
        let result = layout(&SIZES, 2.0, GAP);
        let rows: Vec<(f64, f64, f64)> = result
            .boxes
            .iter()
            .map(|box_| (box_.top, box_.height, box_.width))
            .collect();
        assert_eq!(
            rows,
            vec![
                (0.0, 800.0, 600.0),
                (824.0, 800.0, 600.0),
                (1648.0, 800.0, 600.0),
                (2472.0, 800.0, 600.0),
            ]
        );
        assert_eq!(result.height, 3272.0);
    }

    #[test]
    fn centres_a_narrower_page_in_the_widest_pages_column() {
        let result = layout(&[some(300.0, 400.0), some(200.0, 300.0)], 1.0, 10.0);
        assert_eq!(result.width, 300.0);
        let second = result.boxes[1];
        assert_eq!(second.top, 410.0);
        assert_eq!(second.left, 50.0);
        assert_eq!(second.width, 200.0);
        assert_eq!(second.height, 300.0);
        assert_eq!(result.height, 710.0);
    }

    #[test]
    fn draws_an_empty_document_as_an_empty_stack_instead_of_failing() {
        let result = layout(&[], 1.0, GAP);
        assert!(result.boxes.is_empty());
        assert_eq!(result.height, 0.0);
        assert_eq!(result.width, 0.0);
    }

    #[test]
    fn keeps_its_breathing_room_inside_the_stack_so_scroll_offsets_and_page_coordinates_share_one_origin(
    ) {
        let result = layout(&SIZES, 1.0, GAP)
            .boxes
            .iter()
            .map(|b| b.top)
            .collect::<Vec<_>>();
        assert_eq!(result, vec![0.0, 424.0, 848.0, 1272.0]);

        let padded = match page_layout(
            &SIZES,
            LayoutOptions::new(1.0).with_gap(GAP).with_padding(20.0),
        ) {
            Ok(layout) => layout,
            Err(error) => panic!("layout failed: {error}"),
        };
        assert_eq!(
            padded.boxes.iter().map(|b| b.top).collect::<Vec<_>>(),
            vec![20.0, 444.0, 868.0, 1292.0]
        );
        assert_eq!(padded.height, 1712.0);
        let window = match page_window(
            &padded,
            PageWindowOptions {
                scroll_top: 900.0,
                viewport_height: 400.0,
                overscan: 0.0,
                max_pages: 2,
            },
        ) {
            Ok(window) => window,
            Err(error) => panic!("window failed: {error}"),
        };
        assert_eq!(window.visible, vec![3, 4]);
    }

    #[test]
    fn refuses_a_bad_padding() {
        for padding in [-1.0, f64::NAN, f64::INFINITY] {
            let _ = layout_error(page_layout(
                &SIZES,
                LayoutOptions::new(1.0).with_gap(GAP).with_padding(padding),
            ));
        }
    }

    #[test]
    fn refuses_a_scale_it_cannot_lay_out() {
        for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let _ = layout_error(page_layout(&SIZES, LayoutOptions::new(scale).with_gap(GAP)));
        }
    }

    #[test]
    fn refuses_a_page_with_a_size_it_cannot_lay_out() {
        let bad = [
            size(0.0, 400.0),
            size(300.0, -1.0),
            size(f64::NAN, 400.0),
            size(300.0, f64::INFINITY),
        ];
        for entry in bad {
            let error = layout_error(page_layout(
                &[Some(entry)],
                LayoutOptions::new(1.0).with_gap(GAP),
            ));
            assert!(error.message().contains("page 1"));
        }
    }

    #[test]
    fn refuses_a_bad_gap() {
        for gap in [-1.0, f64::NAN, f64::INFINITY] {
            let _ = layout_error(page_layout(&SIZES, LayoutOptions::new(1.0).with_gap(gap)));
        }
    }

    fn window_of(layout: &PageLayout, options: PageWindowOptions) -> PageWindow {
        match page_window(layout, options) {
            Ok(window) => window,
            Err(error) => panic!("window failed: {error}"),
        }
    }

    /// The owner's 33-page A4 work at 85 % in the 634 x 844 window's 760 px reading body.
    fn a4_33_layout() -> PageLayout {
        let sizes: Vec<Option<PageSize>> = (0..33)
            .map(|_| {
                Some(PageSize {
                    width: 595.276,
                    height: 841.89,
                })
            })
            .collect();
        match page_layout(
            &sizes,
            LayoutOptions::new(0.85).with_padding(PAGE_STACK_PADDING),
        ) {
            Ok(layout) => layout,
            Err(error) => panic!("layout failed: {error}"),
        }
    }

    #[test]
    fn a_33_page_a4_document_reports_the_last_page_once_its_end_is_reached() {
        let document = a4_33_layout();
        let viewport_height = 760.0;
        let max_top = (document.height - viewport_height).max(0.0);
        let at_end = window_of(
            &document,
            PageWindowOptions {
                scroll_top: max_top,
                viewport_height,
                overscan: DEFAULT_OVERSCAN,
                max_pages: DEFAULT_WINDOW_PAGES,
            },
        );
        // The last few pixels of page 32 still touch the viewport at this zoom, but a reader who
        // scrolled to the end has finished the work: the current page is 33, not 32.
        assert_eq!(at_end.visible, vec![32, 33]);
        assert_eq!(at_end.current, Some(33));

        let at_top = window_of(
            &document,
            PageWindowOptions {
                scroll_top: 0.0,
                viewport_height,
                overscan: DEFAULT_OVERSCAN,
                max_pages: DEFAULT_WINDOW_PAGES,
            },
        );
        // The top shows page 1 and the start of page 2, and page 1 is still the page somebody read.
        assert_eq!(at_top.visible, vec![1, 2]);
        assert_eq!(at_top.current, Some(1));
    }

    #[test]
    fn a_middle_scroll_position_keeps_the_first_visible_page_current() {
        let document = a4_33_layout();
        let middle = window_of(
            &document,
            PageWindowOptions {
                scroll_top: document.boxes[15].top,
                viewport_height: 760.0,
                overscan: DEFAULT_OVERSCAN,
                max_pages: DEFAULT_WINDOW_PAGES,
            },
        );
        assert_eq!(middle.visible, vec![16, 17]);
        assert_eq!(middle.current, Some(16));
    }

    #[test]
    fn a_work_short_enough_to_fit_the_viewport_keeps_page_one_current_at_the_top() {
        let sizes: Vec<Option<PageSize>> = (0..2)
            .map(|_| {
                Some(PageSize {
                    width: 200.0,
                    height: 200.0,
                })
            })
            .collect();
        let document = match page_layout(
            &sizes,
            LayoutOptions::new(1.0).with_padding(PAGE_STACK_PADDING),
        ) {
            Ok(layout) => layout,
            Err(error) => panic!("layout failed: {error}"),
        };
        let window = window_of(
            &document,
            PageWindowOptions {
                scroll_top: 0.0,
                viewport_height: 760.0,
                overscan: DEFAULT_OVERSCAN,
                max_pages: DEFAULT_WINDOW_PAGES,
            },
        );
        assert_eq!(window.visible, vec![1, 2]);
        assert_eq!(window.current, Some(1));
    }

    #[test]
    fn names_every_page_the_viewport_touches_from_one_ascending() {
        let base = layout(&SIZES, 1.0, GAP);
        let window = window_of(
            &base,
            PageWindowOptions {
                scroll_top: 350.0,
                viewport_height: 200.0,
                overscan: 0.0,
                max_pages: 4,
            },
        );
        assert_eq!(window.visible, vec![1, 2]);
        assert_eq!(window.pages, vec![1, 2]);
        assert_eq!(window.start, 0);
        assert_eq!(window.end, 2);
    }

    #[test]
    fn never_drops_a_page_the_viewport_touches_whatever_the_page_budget_is() {
        let base = layout(&SIZES, 1.0, GAP);
        let window = window_of(
            &base,
            PageWindowOptions {
                scroll_top: 0.0,
                viewport_height: 1672.0,
                overscan: 0.0,
                max_pages: 2,
            },
        );
        assert_eq!(window.visible, vec![1, 2, 3, 4]);
        assert_eq!(window.pages, vec![1, 2, 3, 4]);
    }

    #[test]
    fn grows_the_window_with_the_overscan_up_to_the_page_budget() {
        let base = layout(&SIZES, 1.0, GAP);
        let without = window_of(
            &base,
            PageWindowOptions {
                scroll_top: 350.0,
                viewport_height: 50.0,
                overscan: 0.0,
                max_pages: 4,
            },
        );
        let with = window_of(
            &base,
            PageWindowOptions {
                scroll_top: 350.0,
                viewport_height: 50.0,
                overscan: 500.0,
                max_pages: 4,
            },
        );
        assert_eq!(without.pages, vec![1]);
        assert_eq!(without.visible, vec![1]);
        assert_eq!(with.pages, vec![1, 2, 3]);
        assert_eq!(with.visible, vec![1]);
    }

    #[test]
    fn spends_the_spare_budget_on_the_page_nearest_the_viewport_outside_it() {
        let base = layout(&SIZES, 1.0, GAP);
        let window = window_of(
            &base,
            PageWindowOptions {
                scroll_top: 400.0,
                viewport_height: 400.0,
                overscan: 500.0,
                max_pages: 2,
            },
        );
        assert_eq!(window.visible, vec![2]);
        assert_eq!(window.pages, vec![1, 2]);
    }

    #[test]
    fn takes_the_earlier_page_when_the_overscan_candidates_are_equally_near() {
        let base = layout(&SIZES, 1.0, GAP);
        let window = window_of(
            &base,
            PageWindowOptions {
                scroll_top: 424.0,
                viewport_height: 400.0,
                overscan: 500.0,
                max_pages: 2,
            },
        );
        assert_eq!(window.visible, vec![2]);
        assert_eq!(window.pages, vec![1, 2]);
    }

    #[test]
    fn adds_overscan_pages_on_both_sides_while_the_budget_allows() {
        let base = layout(&SIZES, 1.0, GAP);
        let window = window_of(
            &base,
            PageWindowOptions {
                scroll_top: 424.0,
                viewport_height: 400.0,
                overscan: 500.0,
                max_pages: 3,
            },
        );
        assert_eq!(window.visible, vec![2]);
        assert_eq!(window.pages, vec![1, 2, 3]);
    }

    #[test]
    fn always_names_one_page_even_when_the_viewport_sits_in_a_gap() {
        let gapped = layout(&[some(300.0, 100.0), some(300.0, 100.0)], 1.0, 100.0);
        let window = window_of(
            &gapped,
            PageWindowOptions {
                scroll_top: 150.0,
                viewport_height: 10.0,
                overscan: 0.0,
                max_pages: 2,
            },
        );
        assert_eq!(window.visible, vec![2]);
        assert_eq!(window.pages, vec![2]);
    }

    #[test]
    fn names_no_page_for_an_empty_stack() {
        let empty = layout(&[], 1.0, GAP);
        let window = window_of(
            &empty,
            PageWindowOptions {
                scroll_top: 0.0,
                viewport_height: 400.0,
                overscan: 0.0,
                max_pages: 4,
            },
        );
        assert_eq!(window.start, 0);
        assert_eq!(window.end, 0);
        assert!(window.pages.is_empty());
        assert!(window.visible.is_empty());
    }

    #[test]
    fn reads_a_negative_scroll_offset_as_the_top_of_the_document() {
        let base = layout(&SIZES, 1.0, GAP);
        let window = window_of(
            &base,
            PageWindowOptions {
                scroll_top: -50.0,
                viewport_height: 100.0,
                overscan: 0.0,
                max_pages: 4,
            },
        );
        assert_eq!(window.visible, vec![1]);
        assert_eq!(window.pages, vec![1]);
    }

    #[test]
    fn refuses_a_zero_page_bound() {
        let base = layout(&SIZES, 1.0, GAP);
        let _ = window_error(page_window(
            &base,
            PageWindowOptions {
                scroll_top: 0.0,
                viewport_height: 400.0,
                overscan: 0.0,
                max_pages: 0,
            },
        ));
    }

    #[test]
    fn refuses_a_non_finite_or_negative_window_input() {
        let base = layout(&SIZES, 1.0, GAP);
        let cases = [
            PageWindowOptions {
                scroll_top: f64::NAN,
                viewport_height: 400.0,
                overscan: 0.0,
                max_pages: 4,
            },
            PageWindowOptions {
                scroll_top: 0.0,
                viewport_height: -1.0,
                overscan: 0.0,
                max_pages: 4,
            },
            PageWindowOptions {
                scroll_top: 0.0,
                viewport_height: 400.0,
                overscan: f64::NAN,
                max_pages: 4,
            },
        ];
        for options in cases {
            let _ = window_error(page_window(&base, options));
        }
    }

    #[test]
    fn lays_an_unmeasured_page_out_at_the_last_measured_size_and_marks_the_box_as_estimated() {
        let result = layout(
            &[some(300.0, 400.0), some(300.0, 400.0), None, None],
            1.0,
            GAP,
        );
        let rows: Vec<(u32, f64, f64, bool)> = result
            .boxes
            .iter()
            .map(|b| (b.page, b.width, b.height, b.estimated))
            .collect();
        assert_eq!(
            rows,
            vec![
                (1, 300.0, 400.0, false),
                (2, 300.0, 400.0, false),
                (3, 300.0, 400.0, true),
                (4, 300.0, 400.0, true),
            ]
        );
    }

    #[test]
    fn uses_a_measured_size_wherever_one_exists_however_different_it_is() {
        let result = layout(&[some(300.0, 400.0), some(600.0, 200.0), None], 1.0, GAP);
        let rows: Vec<(f64, f64, bool)> = result
            .boxes
            .iter()
            .map(|b| (b.width, b.height, b.estimated))
            .collect();
        assert_eq!(
            rows,
            vec![
                (300.0, 400.0, false),
                (600.0, 200.0, false),
                (600.0, 200.0, true)
            ]
        );
        assert_eq!(result.boxes[1].width / result.boxes[1].height, 3.0);
    }

    #[test]
    fn falls_back_to_the_default_page_size_when_nothing_at_all_has_been_measured() {
        let result = layout(&[None, None], 1.0, GAP);
        let first = result.boxes[0];
        assert_eq!(first.top, 0.0);
        assert_eq!(first.width, DEFAULT_PAGE_SIZE.width);
        assert_eq!(first.height, DEFAULT_PAGE_SIZE.height);
        assert!(first.estimated);
    }

    #[test]
    fn replaces_one_pages_size_without_touching_the_pages_around_it() {
        let sizes = vec![some(300.0, 400.0), None, None];
        let next = match with_page_size(&sizes, 2, size(600.0, 200.0)) {
            Ok(next) => next,
            Err(error) => panic!("with_page_size failed: {error}"),
        };
        assert_eq!(next, vec![some(300.0, 400.0), some(600.0, 200.0), None]);
        assert!(with_page_size(&sizes, 0, size(300.0, 400.0)).is_err());
        assert!(with_page_size(&sizes, 4, size(300.0, 400.0)).is_err());
    }

    #[test]
    fn corrects_a_mixed_aspect_page_past_the_measurement_cap_and_keeps_the_reader_where_they_were()
    {
        let sizes = vec![
            some(300.0, 400.0),
            some(300.0, 400.0),
            None,
            some(300.0, 400.0),
        ];
        let before = layout(&sizes, 1.0, GAP);
        assert_eq!(before.boxes[2].width, 300.0);
        assert_eq!(before.boxes[2].height, 400.0);
        assert!(before.boxes[2].estimated);
        let page4_mid = before.boxes[3].top + before.boxes[3].height / 2.0;
        let anchor = match anchor_at(&before, page4_mid) {
            Ok(Some(anchor)) => anchor,
            _ => panic!("page 4 has no anchor"),
        };
        assert_eq!(
            anchor,
            ScrollAnchor {
                page: 4,
                ratio: 0.5
            }
        );
        let corrected_sizes = match with_page_size(&sizes, 3, size(600.0, 200.0)) {
            Ok(next) => next,
            Err(error) => panic!("with_page_size failed: {error}"),
        };
        let corrected = layout(&corrected_sizes, 1.0, GAP);
        assert_eq!(corrected.boxes[2].width, 600.0);
        assert_eq!(corrected.boxes[2].height, 200.0);
        assert!(!corrected.boxes[2].estimated);
        assert_eq!(corrected.boxes[2].width / corrected.boxes[2].height, 3.0);
        let restored = match offset_for_anchor(&corrected, anchor) {
            Some(offset) => offset,
            None => panic!("page 4 has no offset"),
        };
        assert_eq!(
            restored,
            corrected.boxes[3].top + corrected.boxes[3].height / 2.0
        );
        assert_ne!(restored, page4_mid);
    }

    #[test]
    fn steps_in_and_out_by_one_factor_without_floating_point_dust() {
        assert_eq!(
            match zoom_scale(1.0, ZoomDirection::In) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            1.25
        );
        assert_eq!(
            match zoom_scale(1.25, ZoomDirection::Out) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            1.0
        );
        assert_eq!(
            match zoom_scale(2.0, ZoomDirection::In) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            2.5
        );
    }

    #[test]
    fn stops_at_the_zoom_bounds_instead_of_running_past_them() {
        assert_eq!(
            match zoom_scale(MAX_SCALE, ZoomDirection::In) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            MAX_SCALE
        );
        assert_eq!(
            match zoom_scale(MIN_SCALE, ZoomDirection::Out) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            MIN_SCALE
        );
        assert_eq!(
            match zoom_scale(3.9, ZoomDirection::In) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            MAX_SCALE
        );
    }

    #[test]
    fn clamps_a_scale_inside_the_range_and_refuses_one_that_is_not_a_scale() {
        assert_eq!(
            match clamp_scale(0.1) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            MIN_SCALE
        );
        assert_eq!(
            match clamp_scale(10.0) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            MAX_SCALE
        );
        assert_eq!(
            match clamp_scale(1.5) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            1.5
        );
        assert!(clamp_scale(0.0).is_err());
        assert!(clamp_scale(f64::NAN).is_err());
    }

    fn fit(
        rule: FitRule,
        sizes: &[Option<PageSize>],
        width: f64,
        height: f64,
        padding: f64,
    ) -> Option<f64> {
        fit_scale(rule, sizes, width, height, padding)
    }

    #[test]
    fn shows_the_whole_page_under_page_both_dimensions_with_nothing_to_scroll() {
        let column_width = 240.0;
        let column_height = 300.0;
        let padding = 20.0;
        let scale = match fit(FitRule::Page, &SIZES, column_width, column_height, padding) {
            Some(scale) => scale,
            None => panic!("the whole page fits a 240x300 column"),
        };
        assert!((scale - (column_height - 2.0 * padding) / 400.0).abs() < 1e-10);
        let result = match page_layout(
            &SIZES,
            LayoutOptions::new(scale)
                .with_gap(GAP)
                .with_padding(padding),
        ) {
            Ok(layout) => layout,
            Err(error) => panic!("layout failed: {error}"),
        };
        let first = result.boxes[0];
        assert!(first.width <= column_width);
        assert!((first.height + 2.0 * padding - column_height).abs() < 1e-10);
    }

    #[test]
    fn lets_the_width_bind_under_page_when_the_column_is_the_narrower_side() {
        let scale = match fit(FitRule::Page, &SIZES, 200.0, 400.0, 20.0) {
            Some(scale) => scale,
            None => panic!("a page fits"),
        };
        assert!((scale - 200.0 / 300.0).abs() < 1e-10);
    }

    #[test]
    fn makes_the_page_exactly_as_wide_as_the_column_under_width_and_lets_it_scroll() {
        let column_width = 240.0;
        let column_height = 300.0;
        let padding = 20.0;
        let scale = match fit(FitRule::Width, &SIZES, column_width, column_height, padding) {
            Some(scale) => scale,
            None => panic!("a 300-point page fills a 240 px column"),
        };
        assert!((scale - column_width / 300.0).abs() < 1e-10);
        let result = match page_layout(
            &SIZES,
            LayoutOptions::new(scale)
                .with_gap(GAP)
                .with_padding(padding),
        ) {
            Ok(layout) => layout,
            Err(error) => panic!("layout failed: {error}"),
        };
        assert!((result.width - column_width).abs() < 1e-10);
        assert!(result.boxes[0].height > column_height);
    }

    #[test]
    fn measures_the_widest_page_for_the_width_and_the_tallest_for_the_whole_page() {
        let mixed = [some(300.0, 400.0), some(600.0, 200.0)];
        let width = match fit(FitRule::Width, &mixed, 600.0, 300.0, 20.0) {
            Some(scale) => scale,
            None => panic!(),
        };
        assert!((width - 1.0).abs() < 1e-10);
        let page = match fit(FitRule::Page, &mixed, 600.0, 300.0, 20.0) {
            Some(scale) => scale,
            None => panic!(),
        };
        assert!((page - (300.0 - 40.0) / 400.0).abs() < 1e-10);
    }

    #[test]
    fn stays_inside_the_zoom_bounds() {
        assert_eq!(
            fit(FitRule::Width, &SIZES, 100.0, 300.0, 0.0),
            Some(MIN_SCALE)
        );
        let tiny = [some(10.0, 10.0)];
        assert_eq!(
            fit(FitRule::Width, &tiny, 400.0, 400.0, 0.0),
            Some(MAX_SCALE)
        );
    }

    #[test]
    fn fit_decides_nothing_it_cannot_know() {
        assert_eq!(fit(FitRule::Page, &[], 240.0, 300.0, 0.0), None);
        assert_eq!(fit(FitRule::Width, &[None, None], 240.0, 300.0, 0.0), None);
        assert_eq!(fit(FitRule::Page, &SIZES, 0.0, 300.0, 0.0), None);
        assert_eq!(fit(FitRule::Page, &SIZES, 240.0, 0.0, 0.0), None);
        assert_eq!(fit(FitRule::Page, &SIZES, 240.0, 30.0, 20.0), None);
    }

    #[test]
    fn draws_at_the_screens_device_pixel_ratio_bounded_by_the_maximum() {
        assert_eq!(
            canvas_buffer(300.0, 400.0, 1.0),
            Ok(CanvasBuffer {
                width: 300,
                height: 400,
                ratio: 1.0
            })
        );
        assert_eq!(
            canvas_buffer(300.0, 400.0, 1.5),
            Ok(CanvasBuffer {
                width: 450,
                height: 600,
                ratio: 1.5
            })
        );
        assert_eq!(
            canvas_buffer(300.0, 400.0, 3.0),
            Ok(CanvasBuffer {
                width: 600,
                height: 800,
                ratio: MAX_DEVICE_PIXEL_RATIO
            })
        );
    }

    #[test]
    fn lowers_the_ratio_rather_than_exceed_the_pixel_budget() {
        let buffer = match canvas_buffer(1600.0, 1200.0, 2.0) {
            Ok(buffer) => buffer,
            Err(error) => panic!("buffer failed: {error}"),
        };
        assert!(buffer.ratio < 2.0);
        assert!(f64::from(buffer.width) * f64::from(buffer.height) <= MAX_CANVAS_PIXELS);
    }

    #[test]
    fn rounds_a_fractional_css_pixel_up_so_the_last_column_is_not_clipped() {
        assert_eq!(
            canvas_buffer(100.2, 50.4, 1.0),
            Ok(CanvasBuffer {
                width: 101,
                height: 51,
                ratio: 1.0
            })
        );
    }

    #[test]
    fn refuses_a_page_or_a_ratio_it_cannot_draw() {
        assert!(canvas_buffer(0.0, 400.0, 1.0).is_err());
        assert!(canvas_buffer(300.0, 400.0, 0.0).is_err());
        assert!(canvas_buffer(300.0, f64::NAN, 1.0).is_err());
    }

    fn base_layout() -> PageLayout {
        layout(&SIZES, 1.0, GAP)
    }

    fn anchor_or_fail(base: &PageLayout, offset: f64) -> ScrollAnchor {
        match anchor_at(base, offset) {
            Ok(Some(anchor)) => anchor,
            _ => panic!("no page to anchor to at {offset}"),
        }
    }

    #[test]
    fn names_the_page_and_the_fraction_of_it_under_the_scroll_offset() {
        let base = base_layout();
        assert_eq!(
            match anchor_at(&base, 624.0) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            Some(ScrollAnchor {
                page: 2,
                ratio: 0.5
            })
        );
        assert_eq!(
            match anchor_at(&base, 424.0) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            Some(ScrollAnchor {
                page: 2,
                ratio: 0.0
            })
        );
    }

    #[test]
    fn reads_an_offset_before_the_first_page_as_its_top() {
        let base = base_layout();
        assert_eq!(
            match anchor_at(&base, -20.0) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            Some(ScrollAnchor {
                page: 1,
                ratio: 0.0
            })
        );
    }

    #[test]
    fn returns_to_the_same_page_and_fraction_in_the_new_layout() {
        let base = base_layout();
        let anchor = anchor_or_fail(&base, 624.0);
        let zoomed = layout(&SIZES, 2.0, GAP);
        assert_eq!(offset_for_anchor(&zoomed, anchor), Some(1224.0));
    }

    #[test]
    fn round_trips_an_offset_that_is_already_in_the_layout() {
        let base = base_layout();
        for offset in [0.0, 100.0, 500.0, 1300.0, 1672.0] {
            let anchor = anchor_or_fail(&base, offset);
            let restored = match offset_for_anchor(&base, anchor) {
                Some(value) => value,
                None => panic!("no offset"),
            };
            assert!((restored - offset).abs() < 1e-6);
        }
    }

    #[test]
    fn answers_nothing_when_there_is_no_page_to_anchor_to() {
        let empty = layout(&[], 1.0, GAP);
        assert_eq!(
            match anchor_at(&empty, 0.0) {
                Ok(v) => v,
                Err(_) => panic!(),
            },
            None
        );
        assert_eq!(
            offset_for_anchor(
                &empty,
                ScrollAnchor {
                    page: 1,
                    ratio: 0.5
                }
            ),
            None
        );
        assert_eq!(
            offset_for_anchor(
                &base_layout(),
                ScrollAnchor {
                    page: 9,
                    ratio: 0.0
                }
            ),
            None
        );
    }

    const PAGES: [PageSize; 4] = [
        PageSize {
            width: 300.0,
            height: 400.0,
        },
        PageSize {
            width: 200.0,
            height: 500.0,
        },
        PageSize {
            width: 999.0,
            height: 999.0,
        },
        PageSize {
            width: 999.0,
            height: 999.0,
        },
    ];

    fn measure_all(
        reader: &mut PageSizeReader,
        sizes: &[PageSize],
        asked: &mut Vec<u32>,
    ) -> Result<PageSizes, ReadPageSizesError> {
        loop {
            match reader.next_page()? {
                Some(page) => {
                    asked.push(page);
                    let index = page.saturating_sub(1) as usize;
                    let answer = sizes.get(index).copied().unwrap_or(PAGES[0]);
                    reader.page_measured(page, Ok(answer))?;
                }
                None => return Ok(reader.sizes()),
            }
        }
    }

    #[test]
    fn measures_the_leading_pages_and_leaves_the_rest_unknown_instead_of_inventing_a_size() {
        let mut reader = match PageSizeReader::with_max_pages(4, 2) {
            Ok(reader) => reader,
            Err(error) => panic!("reader failed: {error}"),
        };
        let mut asked = Vec::new();
        let progress = match measure_all(&mut reader, &PAGES, &mut asked) {
            Ok(progress) => progress,
            Err(error) => panic!("measure failed: {error}"),
        };
        assert_eq!(asked, vec![1, 2]);
        assert_eq!(progress.measured, 2);
        assert_eq!(
            progress.sizes,
            vec![Some(PAGES[0]), Some(PAGES[1]), None, None]
        );
    }

    #[test]
    fn measures_every_page_when_the_document_fits_the_bound() {
        let mut reader = match PageSizeReader::new(4) {
            Ok(reader) => reader,
            Err(error) => panic!("reader failed: {error}"),
        };
        let mut asked = Vec::new();
        let progress = match measure_all(&mut reader, &PAGES, &mut asked) {
            Ok(progress) => progress,
            Err(error) => panic!("measure failed: {error}"),
        };
        assert_eq!(asked, vec![1, 2, 3, 4]);
        assert_eq!(progress.measured, 4);
        assert_eq!(progress.sizes, PAGES.map(Some).to_vec());
    }

    #[test]
    fn stops_asking_for_pages_as_soon_as_it_is_aborted() {
        let mut reader = match PageSizeReader::new(5) {
            Ok(reader) => reader,
            Err(error) => panic!("reader failed: {error}"),
        };
        let mut asked = Vec::new();
        let mut aborted = false;
        let outcome = loop {
            let page = match reader.next_page() {
                Ok(Some(page)) => page,
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            };
            asked.push(page);
            if page == 2 {
                reader.abort();
                aborted = true;
            }
            if let Err(error) = reader.page_measured(page, Ok(PAGES[0])) {
                break Err(error);
            }
        };
        assert!(aborted);
        assert!(matches!(outcome, Err(ReadPageSizesError::Stopped(_))));
        assert_eq!(asked, vec![1, 2]);
    }

    #[test]
    fn discards_a_page_that_arrives_after_the_abort_instead_of_asking_for_the_next_one() {
        let mut reader = match PageSizeReader::new(5) {
            Ok(reader) => reader,
            Err(error) => panic!("reader failed: {error}"),
        };
        let mut asked = Vec::new();
        choose_page(&mut reader, &mut asked, 1);
        assert!(reader.page_measured(1, Ok(PAGES[0])).is_ok());
        choose_page(&mut reader, &mut asked, 2);
        reader.abort();
        let outcome = reader.page_measured(2, Ok(PAGES[1]));
        assert!(matches!(outcome, Err(ReadPageSizesError::Stopped(_))));
        assert_eq!(asked, vec![1, 2]);
    }

    fn choose_page(reader: &mut PageSizeReader, asked: &mut Vec<u32>, expected: u32) {
        match reader.next_page() {
            Ok(Some(page)) => {
                assert_eq!(page, expected);
                asked.push(page);
            }
            other => panic!("expected page {expected}, got {other:?}"),
        }
    }

    #[test]
    fn refuses_a_page_count_or_a_measurement_bound_that_cannot_be_used() {
        assert!(PageSizeReader::new(0).is_err());
        assert!(PageSizeReader::with_max_pages(4, 0).is_err());
    }

    #[test]
    fn reports_a_page_whose_reported_size_cannot_be_laid_out_naming_it() {
        let mut reader = match PageSizeReader::new(1) {
            Ok(reader) => reader,
            Err(error) => panic!("reader failed: {error}"),
        };
        let outcome = match reader.next_page() {
            Ok(Some(page)) => reader.page_measured(page, Ok(size(0.0, 400.0))),
            _ => panic!("expected page 1"),
        };
        match outcome {
            Err(ReadPageSizesError::Invalid(error)) => {
                assert!(error.message().contains("page 1"));
            }
            other => panic!("expected an invalid measurement, got {other:?}"),
        }
    }

    #[test]
    fn reports_a_page_that_could_not_be_measured_instead_of_inventing_a_size() {
        let mut reader = match PageSizeReader::new(1) {
            Ok(reader) => reader,
            Err(error) => panic!("reader failed: {error}"),
        };
        let outcome = match reader.next_page() {
            Ok(Some(page)) => {
                reader.page_measured(page, Err("the page dictionary is unreadable".to_string()))
            }
            _ => panic!("expected page 1"),
        };
        match outcome {
            Err(ReadPageSizesError::Measure { reason, .. }) => {
                assert!(reason.contains("unreadable"));
            }
            other => panic!("expected a measure failure, got {other:?}"),
        }
    }

    #[test]
    fn keeps_only_the_newest_scheduled_restore() {
        let mut guard = ScrollRestoreGuard::new();
        let first = guard.begin();
        let second = guard.begin();
        assert!(!guard.is_current(first));
        assert!(guard.is_current(second));
    }

    #[test]
    fn drops_a_pending_restore_once_the_reader_scrolls_or_the_reader_or_document_goes_away() {
        let mut guard = ScrollRestoreGuard::new();
        let token = guard.begin();
        guard.invalidate();
        assert!(!guard.is_current(token));
        let next = guard.begin();
        assert!(guard.is_current(next));
    }

    struct FakeDraw {
        id: u64,
        page: u32,
        scale: f64,
        canvas: u64,
        cancelled: bool,
        settled: bool,
        released: bool,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct FakeRelease {
        page: u32,
        canvas: u64,
        settled: bool,
        while_drawing: bool,
    }

    struct FakePorts {
        draws: Vec<FakeDraw>,
        releases: Vec<FakeRelease>,
        overlaps: Vec<u32>,
        active_pages: BTreeSet<u32>,
        canvases: HashMap<u32, u64>,
        next_canvas: u64,
        changed_count: u32,
        active: i32,
        most_active: i32,
        draw_error: Option<PageDrawError>,
        index_by_id: HashMap<u64, usize>,
    }

    impl FakePorts {
        fn new() -> Self {
            Self {
                draws: Vec::new(),
                releases: Vec::new(),
                overlaps: Vec::new(),
                active_pages: BTreeSet::new(),
                canvases: HashMap::new(),
                next_canvas: 0,
                changed_count: 0,
                active: 0,
                most_active: 0,
                draw_error: None,
                index_by_id: HashMap::new(),
            }
        }

        fn settle_draw(&mut self, index: usize) -> Option<u64> {
            let draw = self.draws.get_mut(index)?;
            if draw.settled {
                return None;
            }
            draw.settled = true;
            let page = draw.page;
            let id = draw.id;
            self.active -= 1;
            self.active_pages.remove(&page);
            Some(id)
        }

        fn detach(&mut self, page: u32) {
            self.canvases.remove(&page);
        }
    }

    impl PageRenderPorts for FakePorts {
        fn draw(&mut self, draw_id: u64, page: u32, scale: f64) -> Result<(), PageDrawError> {
            if let Some(error) = &self.draw_error {
                return Err(error.clone());
            }
            if self.active_pages.contains(&page) {
                self.overlaps.push(page);
            }
            self.active_pages.insert(page);
            self.active += 1;
            if self.active > self.most_active {
                self.most_active = self.active;
            }
            let canvas = match self.canvases.get(&page).copied() {
                Some(canvas) => canvas,
                None => {
                    self.next_canvas += 1;
                    let canvas = self.next_canvas;
                    self.canvases.insert(page, canvas);
                    canvas
                }
            };
            let index = self.draws.len();
            self.draws.push(FakeDraw {
                id: draw_id,
                page,
                scale,
                canvas,
                cancelled: false,
                settled: false,
                released: false,
            });
            self.index_by_id.insert(draw_id, index);
            Ok(())
        }

        fn cancel_draw(&mut self, draw_id: u64) {
            if let Some(index) = self.index_by_id.get(&draw_id).copied() {
                if let Some(draw) = self.draws.get_mut(index) {
                    draw.cancelled = true;
                }
            }
        }

        fn release_draw(&mut self, draw_id: u64) {
            let Some(index) = self.index_by_id.get(&draw_id).copied() else {
                return;
            };
            let Some(draw) = self.draws.get_mut(index) else {
                return;
            };
            if draw.released {
                return;
            }
            draw.released = true;
            let page = draw.page;
            let canvas = draw.canvas;
            let settled = draw.settled;
            let while_drawing = self.active_pages.contains(&page);
            self.releases.push(FakeRelease {
                page,
                canvas,
                settled,
                while_drawing,
            });
        }

        fn changed(&mut self) {
            self.changed_count += 1;
        }
    }

    struct RenderWorld {
        ports: FakePorts,
        set: PageRenderSet,
    }

    impl RenderWorld {
        fn new(max_concurrent: Option<u32>) -> Self {
            let set = match PageRenderSet::new(max_concurrent) {
                Ok(set) => set,
                Err(error) => panic!("set failed: {error}"),
            };
            Self {
                ports: FakePorts::new(),
                set,
            }
        }

        fn set_view(&mut self, pages: &[u32], scale: f64) {
            if let Err(error) = self.set.set_view(&mut self.ports, pages, scale) {
                panic!("set_view failed: {error}");
            }
        }

        fn retry(&mut self, page: u32) {
            self.set.retry(&mut self.ports, page);
        }

        fn dispose(&mut self) {
            self.set.dispose(&mut self.ports);
        }

        fn settle_index(&mut self, index: usize, outcome: Result<(), String>) {
            let id = match self.ports.settle_draw(index) {
                Some(id) => id,
                None => return,
            };
            self.set.draw_settled(&mut self.ports, id, outcome);
        }

        fn settle_ok(&mut self, index: usize) {
            self.settle_index(index, Ok(()));
        }

        fn settle_err(&mut self, index: usize, reason: &str) {
            self.settle_index(index, Err(reason.to_string()));
        }

        fn settle_all(&mut self) {
            for _round in 0..20 {
                let pending: Vec<usize> = self
                    .ports
                    .draws
                    .iter()
                    .enumerate()
                    .filter(|(_, draw)| !draw.settled)
                    .map(|(index, _)| index)
                    .collect();
                if pending.is_empty() {
                    return;
                }
                for index in pending {
                    self.settle_ok(index);
                }
            }
        }
    }

    #[test]
    fn draws_the_window_in_order_up_to_the_concurrency_bound() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1, 2, 3], 1.0);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(world.set.snapshot().drawing, vec![1, 2]);
        world.settle_ok(0);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(world.set.snapshot().drawn, vec![1]);
        assert_eq!(world.ports.most_active, 2);
    }

    #[test]
    fn never_runs_more_jobs_than_its_bound_and_keeps_the_pages_in_window_order() {
        let mut world = RenderWorld::new(Some(1));
        world.set_view(&[3, 4], 1.0);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![3]
        );
        world.settle_ok(0);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![3, 4]
        );
        assert_eq!(world.ports.most_active, 1);
    }

    #[test]
    fn keeps_a_cancelled_job_counted_until_its_own_completion_settles() {
        let mut world = RenderWorld::new(Some(1));
        world.set_view(&[1], 1.0);
        world.set_view(&[2], 1.0);
        assert!(world.ports.draws[0].cancelled);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![1]
        );
        assert!(world.set.snapshot().drawing.is_empty());
        assert!(world.set.snapshot().drawn.is_empty());
        world.settle_err(0, "cancelled");
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert!(world.set.snapshot().failed.is_empty());
    }

    #[test]
    fn never_reuses_a_pages_canvas_while_that_pages_previous_render_is_still_settling() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1], 1.0);
        world.set_view(&[1], 2.0);
        assert_eq!(world.ports.draws.len(), 1);
        assert!(world.ports.draws[0].cancelled);
        assert!(world.ports.releases.is_empty());
        world.settle_err(0, "cancelled");
        assert!(world.ports.overlaps.is_empty());
        assert_eq!(
            world
                .ports
                .draws
                .iter()
                .map(|d| (d.page, d.scale))
                .collect::<Vec<_>>(),
            vec![(1, 1.0), (1, 2.0)]
        );
        assert_eq!(
            world.ports.releases,
            vec![FakeRelease {
                page: 1,
                canvas: 1,
                settled: true,
                while_drawing: false
            }]
        );
        world.settle_ok(1);
        assert_eq!(world.set.snapshot().drawn, vec![1]);
        assert_eq!(world.set.snapshot().scale, 2.0);
    }

    #[test]
    fn waits_for_a_settling_render_before_drawing_that_page_again_even_with_a_free_slot() {
        let mut world = RenderWorld::new(Some(2));
        world.set_view(&[2], 1.0);
        world.set_view(&[1], 1.0);
        world.set_view(&[1, 2], 1.0);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![2, 1]
        );
        world.settle_err(0, "cancelled");
        assert_eq!(
            world
                .ports
                .draws
                .iter()
                .map(|d| (d.page, d.scale))
                .collect::<Vec<_>>(),
            vec![(2, 1.0), (1, 1.0), (2, 1.0)]
        );
        assert!(world.ports.overlaps.is_empty());
        assert_eq!(world.ports.most_active, 2);
    }

    #[test]
    fn survives_repeated_scroll_and_zoom_churn_without_overlapping_or_exceeding_its_bound() {
        let mut world = RenderWorld::new(Some(2));
        world.set_view(&[1, 2], 1.0);
        world.set_view(&[2, 3], 1.0);
        world.set_view(&[2, 3], 2.0);
        world.set_view(&[3, 4], 2.0);
        let pending: Vec<usize> = world
            .ports
            .draws
            .iter()
            .enumerate()
            .filter(|(_, draw)| draw.cancelled && !draw.settled)
            .map(|(index, _)| index)
            .collect();
        for index in pending {
            world.settle_err(index, "cancelled");
        }
        world.settle_all();
        assert!(world.ports.overlaps.is_empty());
        assert_eq!(world.ports.most_active, 2);
        assert_eq!(world.set.snapshot().window, vec![3, 4]);
        assert_eq!(world.set.snapshot().drawn, vec![3, 4]);
        assert_eq!(world.set.snapshot().scale, 2.0);
    }

    #[test]
    fn releases_a_cancelled_pages_resources_only_after_its_render_has_really_stopped() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1], 1.0);
        world.set_view(&[], 1.0);
        assert!(world.ports.releases.is_empty());
        world.settle_err(0, "cancelled");
        assert_eq!(
            world.ports.releases,
            vec![FakeRelease {
                page: 1,
                canvas: 1,
                settled: true,
                while_drawing: false
            }]
        );
        assert!(world.set.snapshot().failed.is_empty());
        assert!(world.set.snapshot().drawn.is_empty());
    }

    #[test]
    fn releases_a_drawn_canvas_once_when_its_page_leaves_the_window() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1, 2], 1.0);
        world.settle_ok(0);
        world.settle_ok(1);
        assert_eq!(world.set.snapshot().drawn, vec![1, 2]);
        world.set_view(&[2], 1.0);
        world.set_view(&[2], 1.0);
        assert_eq!(
            world.ports.releases,
            vec![FakeRelease {
                page: 1,
                canvas: 1,
                settled: true,
                while_drawing: false
            }]
        );
        assert_eq!(world.set.snapshot().drawn, vec![2]);
    }

    #[test]
    fn frees_the_old_canvas_and_draws_again_when_the_zoom_changes() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1], 1.0);
        world.settle_ok(0);
        assert_eq!(world.set.snapshot().drawn, vec![1]);
        world.set_view(&[1], 2.0);
        assert_eq!(
            world.ports.releases,
            vec![FakeRelease {
                page: 1,
                canvas: 1,
                settled: true,
                while_drawing: false
            }]
        );
        assert!(world.set.snapshot().drawn.is_empty());
        assert_eq!(
            world
                .ports
                .draws
                .iter()
                .map(|d| (d.page, d.scale))
                .collect::<Vec<_>>(),
            vec![(1, 1.0), (1, 2.0)]
        );
        world.settle_ok(1);
        assert_eq!(world.set.snapshot().drawn, vec![1]);
    }

    #[test]
    fn reports_a_failed_page_honestly_releases_it_and_retries_only_when_asked() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1], 1.0);
        world.settle_err(0, "the page stream is broken");
        assert_eq!(
            world.set.snapshot().failed,
            vec![FailedPage {
                page: 1,
                reason: "the page stream is broken".to_string()
            }]
        );
        assert!(world.set.snapshot().drawn.is_empty());
        assert_eq!(world.ports.releases.len(), 1);
        world.set_view(&[1], 1.0);
        assert_eq!(world.ports.draws.len(), 1);
        world.retry(1);
        assert_eq!(world.ports.draws.len(), 2);
        world.settle_ok(1);
        assert!(world.set.snapshot().failed.is_empty());
        assert_eq!(world.set.snapshot().drawn, vec![1]);
    }

    #[test]
    fn forgets_a_failure_when_the_zoom_changes_so_the_page_is_tried_at_the_new_size() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1], 1.0);
        world.settle_err(0, "the page stream is broken");
        world.set_view(&[1], 1.25);
        assert!(world.set.snapshot().failed.is_empty());
        assert_eq!(
            world
                .ports
                .draws
                .iter()
                .map(|d| d.scale)
                .collect::<Vec<_>>(),
            vec![1.0, 1.25]
        );
    }

    #[test]
    fn reports_a_draw_that_throws_synchronously_as_a_failure_and_releases_what_it_may_have_taken() {
        let mut ports = FakePorts::new();
        ports.draw_error = Some(PageDrawError::failed("the canvas is gone"));
        let set = match PageRenderSet::new(None) {
            Ok(set) => set,
            Err(error) => panic!("set failed: {error}"),
        };
        let mut set = set;
        let _ = set.set_view(&mut ports, &[1], 1.0);
        assert_eq!(
            set.snapshot().failed,
            vec![FailedPage {
                page: 1,
                reason: "the canvas is gone".to_string()
            }]
        );
        assert!(ports.releases.is_empty());
    }

    #[test]
    fn does_not_draw_a_page_twice_for_the_same_window_and_scale() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1, 2], 1.0);
        world.settle_ok(0);
        world.set_view(&[1, 2], 1.0);
        world.set_view(&[1, 2], 1.0);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![1, 2]
        );
    }

    #[test]
    fn queues_every_page_of_a_tall_window_instead_of_dropping_the_ones_over_the_budget() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1, 2, 3, 4, 5, 6], 1.0);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![1, 2]
        );
        world.settle_all();
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5, 6]
        );
        assert_eq!(world.set.snapshot().drawn, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(world.ports.most_active, 2);
        assert!(world.ports.overlaps.is_empty());
    }

    #[test]
    fn stops_drawing_once_disposed_but_still_releases_what_cancellation_left_behind() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1, 2], 1.0);
        world.settle_ok(0);
        assert_eq!(world.set.snapshot().drawn, vec![1]);
        world.dispose();
        assert_eq!(world.ports.releases.len(), 1);
        assert_eq!(world.ports.releases[0].page, 1);
        assert!(world.ports.draws[1].cancelled);
        assert_eq!(
            world.set.snapshot(),
            PageRenderSnapshot {
                scale: 1.0,
                window: Vec::new(),
                drawn: Vec::new(),
                drawing: Vec::new(),
                failed: Vec::new()
            }
        );
        let changes_after_dispose = world.ports.changed_count;
        world.set_view(&[1], 1.0);
        world.retry(1);
        assert_eq!(world.ports.draws.len(), 2);
        assert_eq!(world.ports.changed_count, changes_after_dispose);
        world.settle_err(1, "cancelled");
        assert_eq!(
            world
                .ports
                .releases
                .iter()
                .map(|r| (r.page, r.canvas))
                .collect::<Vec<_>>(),
            vec![(1, 1), (2, 2)]
        );
        assert_eq!(world.ports.changed_count, changes_after_dispose);
        assert_eq!(world.ports.draws.len(), 2);
    }

    #[test]
    fn releases_the_canvas_its_own_render_used_not_the_pages_newer_canvas() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[1], 1.0);
        world.set_view(&[1], 2.0);
        assert!(world.ports.releases.is_empty());
        world.set_view(&[], 2.0);
        world.ports.detach(1);
        world.set_view(&[1], 2.0);
        assert_eq!(world.ports.draws.len(), 1);
        world.settle_err(0, "cancelled");
        assert_eq!(
            world.ports.releases,
            vec![FakeRelease {
                page: 1,
                canvas: 1,
                settled: true,
                while_drawing: false
            }]
        );
        assert_eq!(
            world
                .ports
                .draws
                .iter()
                .map(|d| (d.page, d.scale, d.canvas))
                .collect::<Vec<_>>(),
            vec![(1, 1.0, 1), (1, 2.0, 2)]
        );
        assert!(world.ports.overlaps.is_empty());
    }

    #[test]
    fn knows_which_pages_a_render_is_using_so_measurement_cannot_clean_a_proxy_under_it() {
        let mut world = RenderWorld::new(None);
        assert!(!world.set.is_in_use(1));
        world.set_view(&[1, 2], 1.0);
        assert!(world.set.is_in_use(1));
        world.settle_ok(0);
        assert!(world.set.is_in_use(1));
        world.set_view(&[2], 1.0);
        assert!(!world.set.is_in_use(1));
        world.set_view(&[2], 2.0);
        assert!(world.set.is_in_use(2));
        world.settle_err(1, "cancelled");
        world.settle_all();
        assert!(world.set.is_in_use(2));
        assert!(!world.set.is_in_use(3));
    }

    #[test]
    fn refuses_a_page_number_that_cannot_be_a_page() {
        let mut world = RenderWorld::new(None);
        let outcome = world.set.set_view(&mut world.ports, &[0], 1.0);
        assert!(outcome.is_err());
        assert!(world.ports.draws.is_empty());
    }

    #[test]
    fn draws_a_page_once_when_the_window_names_it_twice() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[2, 2], 1.0);
        assert_eq!(
            world.ports.draws.iter().map(|d| d.page).collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(world.set.snapshot().window, vec![2]);
    }

    #[test]
    fn refuses_a_scale_it_cannot_render_at() {
        let mut ports = FakePorts::new();
        let mut set = match PageRenderSet::new(None) {
            Ok(set) => set,
            Err(error) => panic!("set failed: {error}"),
        };
        assert!(set.set_view(&mut ports, &[1], 0.0).is_err());
        assert!(set.set_view(&mut ports, &[1], f64::NAN).is_err());
        assert!(ports.draws.is_empty());
    }

    #[test]
    fn refuses_a_zero_concurrency_bound() {
        assert!(PageRenderSet::new(Some(0)).is_err());
    }

    #[test]
    fn answers_each_snapshot_as_a_fresh_sorted_view_of_its_own_state() {
        let mut world = RenderWorld::new(None);
        world.set_view(&[3, 1], 1.0);
        world.settle_ok(0);
        world.settle_ok(1);
        let mut snapshot = world.set.snapshot();
        assert_eq!(snapshot.drawn, vec![1, 3]);
        snapshot.drawn.push(99);
        assert_eq!(world.set.snapshot().drawn, vec![1, 3]);
    }

    #[derive(Clone)]
    struct Gate {
        open: Rc<Cell<bool>>,
    }

    impl Gate {
        fn new() -> Self {
            Self {
                open: Rc::new(Cell::new(false)),
            }
        }

        fn open(&self) {
            self.open.set(true);
        }

        fn is_open(&self) -> bool {
            self.open.get()
        }
    }

    #[derive(Clone)]
    enum AcquirePlan {
        Immediate(Result<PageSize, String>),
        Gated(Gate, Result<PageSize, String>),
    }

    impl AcquirePlan {
        fn ready(&self) -> Option<Result<PageSize, String>> {
            match self {
                AcquirePlan::Immediate(result) => Some(result.clone()),
                AcquirePlan::Gated(gate, result) if gate.is_open() => Some(result.clone()),
                AcquirePlan::Gated(_, _) => None,
            }
        }
    }

    #[derive(Clone)]
    enum RenderPlan {
        Immediate(Result<(), String>),
        Gated(Gate, Result<(), String>),
    }

    impl RenderPlan {
        fn ready(&self) -> Option<Result<(), String>> {
            match self {
                RenderPlan::Immediate(result) => Some(result.clone()),
                RenderPlan::Gated(gate, result) if gate.is_open() => Some(result.clone()),
                RenderPlan::Gated(_, _) => None,
            }
        }
    }

    #[derive(Clone, Copy)]
    enum CleanupPlan {
        Clean,
        Refuse,
        Throw,
    }

    #[derive(Clone, PartialEq, Debug)]
    struct RenderCall {
        page: u32,
        width: f64,
        height: f64,
        canvas: CanvasId,
    }

    struct SharedDoc {
        num_pages: u32,
        sizes: HashMap<u32, PageSize>,
        acquire_gate: Option<Gate>,
        acquire_plans: VecDeque<AcquirePlan>,
        render_gate: Option<Gate>,
        render_plans: VecDeque<RenderPlan>,
        cleanup_plans: VecDeque<CleanupPlan>,
        asked: Vec<u32>,
        render_calls: Vec<RenderCall>,
        cleanups: Vec<u32>,
    }

    impl SharedDoc {
        fn new(num_pages: u32, sizes: &[(u32, PageSize)]) -> Rc<RefCell<Self>> {
            let mut map = HashMap::new();
            for (page, size) in sizes {
                map.insert(*page, *size);
            }
            Rc::new(RefCell::new(Self {
                num_pages,
                sizes: map,
                acquire_gate: None,
                acquire_plans: VecDeque::new(),
                render_gate: None,
                render_plans: VecDeque::new(),
                cleanup_plans: VecDeque::new(),
                asked: Vec::new(),
                render_calls: Vec::new(),
                cleanups: Vec::new(),
            }))
        }
    }

    struct PendingAcq {
        request_id: u64,
        plan: AcquirePlan,
    }

    struct PendingRender {
        render_id: u64,
        plan: RenderPlan,
    }

    struct FakeCanvas {
        width: u32,
        height: u32,
        css_width: f64,
        css_height: f64,
    }

    struct LocalHostState {
        pending_acq: VecDeque<PendingAcq>,
        pending_render: VecDeque<PendingRender>,
        auto_canvas: bool,
        canvases_by_page: HashMap<u32, CanvasId>,
        canvas_states: HashMap<CanvasId, FakeCanvas>,
        next_canvas: u64,
        changes: u32,
        measured: Vec<(u32, PageSize)>,
        cancelled_renders: Vec<u64>,
    }

    impl LocalHostState {
        fn new(auto_canvas: bool) -> Self {
            Self {
                pending_acq: VecDeque::new(),
                pending_render: VecDeque::new(),
                auto_canvas,
                canvases_by_page: HashMap::new(),
                canvas_states: HashMap::new(),
                next_canvas: 0,
                changes: 0,
                measured: Vec::new(),
                cancelled_renders: Vec::new(),
            }
        }

        fn create_canvas(&mut self, page: u32) -> CanvasId {
            self.next_canvas += 1;
            let id = CanvasId(self.next_canvas);
            self.canvases_by_page.insert(page, id);
            self.canvas_states.insert(
                id,
                FakeCanvas {
                    width: 0,
                    height: 0,
                    css_width: 0.0,
                    css_height: 0.0,
                },
            );
            id
        }
    }

    struct TestHost {
        shared: Rc<RefCell<SharedDoc>>,
        local: Rc<RefCell<LocalHostState>>,
    }

    impl ReaderHost for TestHost {
        fn num_pages(&self) -> u32 {
            self.shared.borrow().num_pages
        }

        fn acquire_page(&mut self, request_id: u64, page: u32) {
            let plan = {
                let mut shared = self.shared.borrow_mut();
                shared.asked.push(page);
                if let Some(plan) = shared.acquire_plans.pop_front() {
                    plan
                } else {
                    let result: Result<PageSize, String> = Ok(shared
                        .sizes
                        .get(&page)
                        .copied()
                        .unwrap_or(DEFAULT_PAGE_SIZE));
                    match shared.acquire_gate.clone() {
                        Some(gate) => AcquirePlan::Gated(gate, result),
                        None => AcquirePlan::Immediate(result),
                    }
                }
            };
            self.local
                .borrow_mut()
                .pending_acq
                .push_back(PendingAcq { request_id, plan });
        }

        fn cleanup_page(&mut self, page: u32) -> CleanupOutcome {
            let plan = {
                let mut shared = self.shared.borrow_mut();
                shared.cleanups.push(page);
                shared
                    .cleanup_plans
                    .pop_front()
                    .unwrap_or(CleanupPlan::Clean)
            };
            match plan {
                CleanupPlan::Clean => CleanupOutcome::Cleaned,
                CleanupPlan::Refuse => CleanupOutcome::Refused,
                CleanupPlan::Throw => CleanupOutcome::Failed("the cleanup exploded".to_string()),
            }
        }

        fn canvas(&mut self, page: u32) -> Option<CanvasId> {
            let mut local = self.local.borrow_mut();
            if local.auto_canvas && !local.canvases_by_page.contains_key(&page) {
                let _ = local.create_canvas(page);
            }
            local.canvases_by_page.get(&page).copied()
        }

        fn configure_canvas(
            &mut self,
            canvas: CanvasId,
            buffer: CanvasBuffer,
            css_width: f64,
            css_height: f64,
        ) {
            let mut local = self.local.borrow_mut();
            if let Some(state) = local.canvas_states.get_mut(&canvas) {
                state.width = buffer.width;
                state.height = buffer.height;
                state.css_width = css_width;
                state.css_height = css_height;
            }
        }

        fn clear_canvas(&mut self, canvas: CanvasId) {
            let mut local = self.local.borrow_mut();
            if let Some(state) = local.canvas_states.get_mut(&canvas) {
                state.width = 0;
                state.height = 0;
            }
        }

        fn start_render(
            &mut self,
            render_id: u64,
            page: u32,
            canvas: CanvasId,
            viewport: PageSize,
        ) -> Result<(), String> {
            let plan = {
                let mut shared = self.shared.borrow_mut();
                shared.render_calls.push(RenderCall {
                    page,
                    width: viewport.width,
                    height: viewport.height,
                    canvas,
                });
                if let Some(plan) = shared.render_plans.pop_front() {
                    plan
                } else {
                    match shared.render_gate.clone() {
                        Some(gate) => RenderPlan::Gated(gate, Ok(())),
                        None => RenderPlan::Immediate(Ok(())),
                    }
                }
            };
            self.local
                .borrow_mut()
                .pending_render
                .push_back(PendingRender { render_id, plan });
            Ok(())
        }

        fn cancel_render(&mut self, render_id: u64) {
            self.local.borrow_mut().cancelled_renders.push(render_id);
        }

        fn changed(&mut self) {
            self.local.borrow_mut().changes += 1;
        }

        fn page_measured(&mut self, page: u32, size: PageSize) {
            self.local.borrow_mut().measured.push((page, size));
        }
    }

    fn settle_into(local: &Rc<RefCell<LocalHostState>>, session: &mut PageSession) {
        loop {
            let ready_acq = {
                let state = local.borrow();
                let mut found = None;
                for (index, pending) in state.pending_acq.iter().enumerate() {
                    if let Some(outcome) = pending.plan.ready() {
                        found = Some((index, pending.request_id, outcome));
                        break;
                    }
                }
                found
            };
            if let Some((index, request_id, outcome)) = ready_acq {
                let _ = local.borrow_mut().pending_acq.remove(index);
                session.page_request_settled(request_id, outcome);
                continue;
            }
            let ready_render = {
                let state = local.borrow();
                let mut found = None;
                for (index, pending) in state.pending_render.iter().enumerate() {
                    if let Some(outcome) = pending.plan.ready() {
                        found = Some((index, pending.render_id, outcome));
                        break;
                    }
                }
                found
            };
            if let Some((index, render_id, outcome)) = ready_render {
                let _ = local.borrow_mut().pending_render.remove(index);
                session.render_settled(render_id, outcome);
                continue;
            }
            break;
        }
    }

    struct SessionHarness {
        shared: Rc<RefCell<SharedDoc>>,
        local: Rc<RefCell<LocalHostState>>,
        session: PageSession,
    }

    fn session_harness(
        shared: Rc<RefCell<SharedDoc>>,
        ownership: Rc<PageOwnership>,
        generation: u32,
        pixel_ratio: f64,
        auto_canvas: bool,
    ) -> SessionHarness {
        let local = Rc::new(RefCell::new(LocalHostState::new(auto_canvas)));
        let host = TestHost {
            shared: Rc::clone(&shared),
            local: Rc::clone(&local),
        };
        let session = match PageSession::new(
            host,
            Rc::clone(&ownership),
            PageSessionOptions::new(generation, pixel_ratio),
        ) {
            Ok(session) => session,
            Err(error) => panic!("session failed: {error}"),
        };
        SessionHarness {
            shared,
            local,
            session,
        }
    }

    fn standalone_harness(
        num_pages: u32,
        sizes: &[(u32, PageSize)],
        generation: u32,
        pixel_ratio: f64,
        auto_canvas: bool,
    ) -> SessionHarness {
        session_harness(
            SharedDoc::new(num_pages, sizes),
            Rc::new(PageOwnership::new()),
            generation,
            pixel_ratio,
            auto_canvas,
        )
    }

    impl SessionHarness {
        fn settle(&mut self) {
            settle_into(&self.local, &mut self.session);
        }

        fn view(&mut self, pages: &[u32], scale: f64) {
            if let Err(error) = self.session.set_view(pages, scale) {
                panic!("view failed: {error}");
            }
        }

        fn measure(&mut self, page: u32) -> u64 {
            match self.session.measure_page_size(page) {
                Ok(id) => id,
                Err(error) => panic!("measure failed: {error}"),
            }
        }

        fn proxy(&mut self, page: u32) -> u64 {
            match self.session.page_proxy(page) {
                Ok(id) => id,
                Err(error) => panic!("proxy failed: {error}"),
            }
        }

        fn provide_canvas(&mut self, page: u32) -> CanvasId {
            self.local.borrow_mut().create_canvas(page)
        }

        fn canvas_width(&self, page: u32) -> Option<u32> {
            let local = self.local.borrow();
            let id = local.canvases_by_page.get(&page)?;
            let state = local.canvas_states.get(id)?;
            Some(state.width)
        }

        fn cleanups(&self) -> Vec<u32> {
            self.shared.borrow().cleanups.clone()
        }

        fn asked(&self) -> Vec<u32> {
            self.shared.borrow().asked.clone()
        }

        fn render_calls(&self) -> Vec<RenderCall> {
            self.shared.borrow().render_calls.clone()
        }
    }

    #[test]
    fn returns_one_proxy_for_repeated_acquisitions_the_way_the_document_caches_pages() {
        let mut h = standalone_harness(4, &[(2, size(300.0, 400.0))], 1, 1.0, false);
        let first = h.proxy(2);
        let second = h.proxy(2);
        assert_eq!(second, first);
        assert_eq!(h.asked(), vec![2]);
        h.settle();
        assert_eq!(
            h.session.acquisition_result(first),
            Some(Ok(size(300.0, 400.0)))
        );
    }

    #[test]
    fn keeps_two_documents_same_numbered_pages_apart() {
        let mut old = standalone_harness(4, &[(3, size(300.0, 400.0))], 1, 1.0, false);
        let mut new = standalone_harness(4, &[(3, size(600.0, 200.0))], 2, 1.0, false);
        let old_proxy = old.proxy(3);
        let new_proxy = new.proxy(3);
        old.settle();
        new.settle();
        assert_eq!(
            old.session.acquisition_result(old_proxy),
            Some(Ok(size(300.0, 400.0)))
        );
        assert_eq!(
            new.session.acquisition_result(new_proxy),
            Some(Ok(size(600.0, 200.0)))
        );
        assert_eq!(old.asked(), vec![3]);
        assert_eq!(new.asked(), vec![3]);
    }

    #[test]
    fn refuses_to_acquire_pages_once_retired_so_a_late_pass_cannot_start_new_work() {
        let mut h = standalone_harness(4, &[(1, size(300.0, 400.0))], 1, 1.0, false);
        h.session.retire();
        assert!(h.session.retired());
        assert!(h.session.page_proxy(1).is_err());
        assert!(h.asked().is_empty());
    }

    #[test]
    fn does_not_ask_the_document_for_a_page_once_the_session_is_retired() {
        let mut h = standalone_harness(4, &[(1, size(300.0, 400.0))], 1, 1.0, false);
        h.session.retire();
        assert!(h.session.measure_page_size(1).is_err());
        assert!(h.asked().is_empty());
    }

    #[test]
    fn cannot_let_a_late_old_measurement_clean_the_new_documents_proxy() {
        let gate = Gate::new();
        let old_shared = SharedDoc::new(4, &[(3, size(300.0, 400.0))]);
        old_shared.borrow_mut().acquire_gate = Some(gate.clone());
        let old_ownership = Rc::new(PageOwnership::new());
        let mut old = session_harness(
            Rc::clone(&old_shared),
            Rc::clone(&old_ownership),
            1,
            1.0,
            false,
        );
        let new_shared = SharedDoc::new(4, &[(3, size(600.0, 200.0))]);
        let new_ownership = Rc::new(PageOwnership::new());
        let mut new = session_harness(new_shared, new_ownership, 2, 1.0, false);

        let old_measurement = old.measure(3);
        assert_eq!(old.asked(), vec![3]);
        old.session.retire();
        old.session.release_measured_pages();
        let new_proxy = new.proxy(3);
        new.settle();
        assert_eq!(
            new.session.acquisition_result(new_proxy),
            Some(Ok(size(600.0, 200.0)))
        );

        gate.open();
        old.settle();
        match old.session.measurement_result(old_measurement) {
            Some(Err(error)) => assert!(error.message().contains("replaced")),
            other => panic!("expected a replaced-document error, got {other:?}"),
        }
        old.session.release_measured_pages();
        old.settle();

        assert_eq!(old.cleanups(), vec![3]);
        assert!(new.cleanups().is_empty());
        let again = new.proxy(3);
        assert_eq!(again, new_proxy);
        assert_eq!(new.asked(), vec![3]);
    }

    #[test]
    fn cannot_render_the_old_documents_page_after_the_document_was_replaced() {
        let gate = Gate::new();
        let old_shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        old_shared.borrow_mut().acquire_gate = Some(gate.clone());
        let old_ownership = Rc::new(PageOwnership::new());
        let mut old = session_harness(
            Rc::clone(&old_shared),
            Rc::clone(&old_ownership),
            1,
            1.0,
            true,
        );
        let new_shared = SharedDoc::new(4, &[(1, size(600.0, 200.0))]);
        let new_ownership = Rc::new(PageOwnership::new());
        let mut new = session_harness(new_shared, new_ownership, 2, 1.0, true);

        old.view(&[1], 1.0);
        assert_eq!(old.asked(), vec![1]);
        old.session.retire();
        new.view(&[1], 1.0);
        new.settle();
        assert_eq!(new.render_calls().len(), 1);

        gate.open();
        old.settle();

        assert!(old.render_calls().is_empty());
        assert_eq!(new.canvas_width(1), Some(600));
    }

    #[test]
    fn releases_the_old_documents_canvas_never_the_new_documents_canvas_for_the_same_page() {
        let gate = Gate::new();
        let old_shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        old_shared.borrow_mut().render_gate = Some(gate.clone());
        let old_ownership = Rc::new(PageOwnership::new());
        let mut old = session_harness(
            Rc::clone(&old_shared),
            Rc::clone(&old_ownership),
            1,
            1.0,
            true,
        );
        let new_shared = SharedDoc::new(4, &[(1, size(600.0, 200.0))]);
        let new_ownership = Rc::new(PageOwnership::new());
        let mut new = session_harness(new_shared, new_ownership, 2, 1.0, true);

        old.view(&[1], 1.0);
        old.settle();
        assert_eq!(old.canvas_width(1), Some(300));

        old.session.retire();
        new.view(&[1], 1.0);
        new.settle();
        assert_eq!(new.canvas_width(1), Some(600));

        gate.open();
        old.settle();

        assert_eq!(old.canvas_width(1), Some(0));
        assert_eq!(new.canvas_width(1), Some(600));
        assert_eq!(old.cleanups(), vec![1]);
        assert!(new.cleanups().is_empty());
    }

    #[test]
    fn releases_measured_pages_except_the_ones_a_live_draw_is_using() {
        let gate = Gate::new();
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        shared.borrow_mut().render_gate = Some(gate.clone());
        let mut h = session_harness(
            Rc::clone(&shared),
            Rc::new(PageOwnership::new()),
            1,
            1.0,
            true,
        );

        let measurement = h.measure(1);
        h.settle();
        assert_eq!(
            h.session.measurement_result(measurement),
            Some(Ok(size(300.0, 400.0)))
        );
        h.view(&[1], 1.0);
        h.settle();
        assert!(h.cleanups().is_empty());

        h.session.release_measured_pages();
        assert!(h.cleanups().is_empty());

        h.session.retire();
        gate.open();
        h.settle();

        assert_eq!(h.cleanups(), vec![1]);
    }

    #[test]
    fn records_a_page_with_no_canvas_as_a_failure_without_taking_the_page() {
        let mut h = standalone_harness(4, &[(1, size(300.0, 400.0))], 1, 1.0, false);
        h.view(&[1], 1.0);
        h.settle();
        assert_eq!(
            h.session.snapshot().failed,
            vec![FailedPage {
                page: 1,
                reason: "page 1 has no canvas to draw into".to_string()
            }]
        );
        assert!(h.asked().is_empty());
    }

    #[test]
    fn draws_the_page_a_document_is_opened_at_whose_canvas_the_interface_registers_one_flush_later()
    {
        let sizes: Vec<Option<PageSize>> = (0..5).map(|_| Some(size(300.0, 400.0))).collect();
        let layout = match page_layout(&sizes, LayoutOptions::new(1.0).with_gap(GAP)) {
            Ok(layout) => layout,
            Err(error) => panic!("layout failed: {error}"),
        };
        let stored = ScrollAnchor {
            page: 4,
            ratio: 0.0,
        };
        let offset = match offset_for_anchor(&layout, stored) {
            Some(offset) => offset,
            None => panic!("page 4 has no offset"),
        };
        let resumed = match page_window(
            &layout,
            PageWindowOptions {
                scroll_top: offset,
                viewport_height: 400.0,
                overscan: 0.0,
                max_pages: 2,
            },
        ) {
            Ok(window) => window,
            Err(error) => panic!("window failed: {error}"),
        };
        assert_eq!(resumed.pages, vec![4]);

        let mut h = standalone_harness(5, &[(4, size(300.0, 400.0))], 1, 1.0, false);
        h.view(&resumed.pages, 1.0);
        h.settle();
        assert_eq!(
            h.session.snapshot().failed,
            vec![FailedPage {
                page: 4,
                reason: "page 4 has no canvas to draw into".to_string()
            }]
        );

        let canvas = h.provide_canvas(4);
        h.view(&resumed.pages, 1.0);
        h.settle();

        assert!(h.session.snapshot().failed.is_empty());
        assert_eq!(h.session.snapshot().drawn, vec![4]);
        assert_eq!(h.render_calls().len(), 1);
        assert_eq!(h.render_calls()[0].canvas, canvas);
    }

    #[test]
    fn reports_the_pages_own_size_when_it_is_acquired_not_the_zoomed_one() {
        let mut h = standalone_harness(4, &[(1, size(300.0, 400.0))], 1, 1.0, true);
        h.view(&[1], 2.0);
        h.settle();
        assert_eq!(h.local.borrow().measured, vec![(1, size(300.0, 400.0))]);
        let calls = h.render_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].width, 600.0);
        assert_eq!(calls[0].height, 800.0);
    }

    #[test]
    fn does_not_clean_a_page_while_another_reader_of_the_same_document_holds_it() {
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        let ownership = Rc::new(PageOwnership::new());
        let mut first = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 1, 1.0, false);
        let mut second = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 2, 1.0, false);

        let first_measurement = first.measure(1);
        first.settle();
        let second_measurement = second.measure(1);
        second.settle();
        assert_eq!(
            first.session.measurement_result(first_measurement),
            Some(Ok(size(300.0, 400.0)))
        );
        assert_eq!(
            second.session.measurement_result(second_measurement),
            Some(Ok(size(300.0, 400.0)))
        );

        first.session.release_measured_pages();
        first.settle();
        assert!(first.cleanups().is_empty());

        second.session.release_measured_pages();
        second.settle();
        assert_eq!(second.cleanups(), vec![1]);
    }

    #[test]
    fn does_not_let_a_retired_readers_late_release_clean_the_page_a_new_reader_renders() {
        let gate = Gate::new();
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        shared.borrow_mut().render_gate = Some(gate.clone());
        let ownership = Rc::new(PageOwnership::new());
        let mut first = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 1, 1.0, true);
        let mut again = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 3, 1.0, true);

        first.view(&[1], 1.0);
        first.settle();
        let first_proxy = first.proxy(1);

        first.session.retire();
        again.view(&[1], 1.0);
        again.settle();
        assert_eq!(
            first.session.acquisition_result(first_proxy),
            Some(Ok(size(300.0, 400.0)))
        );
        assert!(shared.borrow().cleanups.is_empty());

        gate.open();
        first.settle();
        again.settle();
        assert!(shared.borrow().cleanups.is_empty());
        let pages: Vec<u32> = shared
            .borrow()
            .render_calls
            .iter()
            .map(|c| c.page)
            .collect();
        assert_eq!(pages, vec![1, 1]);

        again.session.retire();
        again.settle();
        assert_eq!(shared.borrow().cleanups, vec![1]);
    }

    #[test]
    fn does_not_clean_a_page_while_a_settling_render_of_the_same_document_still_owns_it() {
        let gate = Gate::new();
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        shared.borrow_mut().render_gate = Some(gate.clone());
        let ownership = Rc::new(PageOwnership::new());
        let mut drawing = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 1, 1.0, true);
        let mut measuring =
            session_harness(Rc::clone(&shared), Rc::clone(&ownership), 2, 1.0, false);

        drawing.view(&[1], 1.0);
        drawing.settle();
        let measurement = measuring.measure(1);
        measuring.settle();
        measuring.session.release_measured_pages();
        measuring.settle();
        assert!(shared.borrow().cleanups.is_empty());
        assert_eq!(
            measuring.session.measurement_result(measurement),
            Some(Ok(size(300.0, 400.0)))
        );

        drawing.session.retire();
        gate.open();
        drawing.settle();
        assert_eq!(shared.borrow().cleanups, vec![1]);
    }

    #[test]
    fn does_not_claim_a_cleanup_refused_and_tries_again_for_the_next_owner() {
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        shared
            .borrow_mut()
            .cleanup_plans
            .extend([CleanupPlan::Refuse, CleanupPlan::Clean]);
        let ownership = Rc::new(PageOwnership::new());
        let mut first = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 1, 1.0, false);
        first.measure(1);
        first.settle();
        first.session.release_measured_pages();
        first.settle();
        assert_eq!(shared.borrow().cleanups, vec![1]);
        first.settle();
        first.settle();
        assert_eq!(shared.borrow().cleanups, vec![1]);

        let mut second = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 2, 1.0, false);
        second.measure(1);
        second.settle();
        second.session.release_measured_pages();
        second.settle();
        assert_eq!(shared.borrow().cleanups, vec![1, 1]);
    }

    #[test]
    fn recovers_a_cleanup_that_throws_without_losing_the_claim() {
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        shared
            .borrow_mut()
            .cleanup_plans
            .extend([CleanupPlan::Throw, CleanupPlan::Clean]);
        let ownership = Rc::new(PageOwnership::new());
        let mut first = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 1, 1.0, false);
        first.measure(1);
        first.settle();
        first.session.release_measured_pages();
        first.settle();
        assert_eq!(shared.borrow().cleanups, vec![1]);

        let mut second = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 2, 1.0, false);
        second.measure(1);
        second.settle();
        second.session.release_measured_pages();
        second.settle();
        assert_eq!(shared.borrow().cleanups, vec![1, 1]);
    }

    #[test]
    fn keeps_two_documents_ownership_apart() {
        let shared_a = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        let shared_b = SharedDoc::new(4, &[(1, size(600.0, 200.0))]);
        let mut reader_a = session_harness(
            Rc::clone(&shared_a),
            Rc::new(PageOwnership::new()),
            1,
            1.0,
            false,
        );
        let mut reader_b = session_harness(
            Rc::clone(&shared_b),
            Rc::new(PageOwnership::new()),
            2,
            1.0,
            false,
        );
        reader_a.measure(1);
        reader_a.settle();
        reader_b.measure(1);
        reader_b.settle();

        reader_a.session.release_measured_pages();
        reader_a.settle();
        assert_eq!(shared_a.borrow().cleanups, vec![1]);
        assert!(shared_b.borrow().cleanups.is_empty());
    }

    #[test]
    fn counts_one_claim_per_acquisition_when_a_rejected_request_is_also_released_by_its_render_handle(
    ) {
        let reject_request = Gate::new();
        let hold_render = Gate::new();
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        {
            let mut state = shared.borrow_mut();
            state.acquire_plans.extend([
                AcquirePlan::Gated(
                    reject_request.clone(),
                    Err("the page request failed".to_string()),
                ),
                AcquirePlan::Immediate(Ok(size(300.0, 400.0))),
                AcquirePlan::Immediate(Ok(size(300.0, 400.0))),
            ]);
            state.render_plans.extend([
                RenderPlan::Immediate(Ok(())),
                RenderPlan::Gated(hold_render.clone(), Ok(())),
            ]);
        }
        let ownership = Rc::new(PageOwnership::new());
        let mut failing = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 1, 1.0, true);
        let mut drawn = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 2, 1.0, true);
        let mut live = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 3, 1.0, true);

        failing.view(&[1], 1.0);
        failing.settle();
        drawn.view(&[1], 1.0);
        drawn.settle();
        live.view(&[1], 1.0);
        live.settle();

        reject_request.open();
        failing.settle();
        drawn.view(&[], 1.0);
        drawn.settle();
        assert!(shared.borrow().cleanups.is_empty());

        live.session.retire();
        hold_render.open();
        live.settle();
        assert_eq!(shared.borrow().cleanups, vec![1]);
    }

    #[test]
    fn asks_for_one_cleanup_when_several_claims_are_released_before_the_page_request_resolves() {
        let resolve_page = Gate::new();
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        shared.borrow_mut().acquire_gate = Some(resolve_page.clone());
        let ownership = Rc::new(PageOwnership::new());
        let mut first = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 1, 1.0, false);
        let mut second = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 2, 1.0, false);

        first.measure(1);
        first.settle();
        first.session.retire();
        second.measure(1);
        second.settle();
        second.session.retire();

        resolve_page.open();
        first.settle();
        second.settle();

        assert_eq!(shared.borrow().cleanups, vec![1]);
        assert_eq!(shared.borrow().asked.len(), 2);
    }

    #[test]
    fn does_not_clean_or_forget_a_page_a_newer_claim_holds_while_an_older_cleanup_is_pending() {
        let resolve_page = Gate::new();
        let shared = SharedDoc::new(4, &[(1, size(300.0, 400.0))]);
        shared.borrow_mut().acquire_gate = Some(resolve_page.clone());
        let ownership = Rc::new(PageOwnership::new());
        let mut first = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 1, 1.0, false);
        let mut second = session_harness(Rc::clone(&shared), Rc::clone(&ownership), 2, 1.0, false);

        first.measure(1);
        first.settle();
        first.session.retire();
        let newer_claim = second.measure(1);

        resolve_page.open();
        second.settle();
        first.settle();
        assert!(shared.borrow().cleanups.is_empty());
        assert_eq!(
            second.session.measurement_result(newer_claim),
            Some(Ok(size(300.0, 400.0)))
        );

        second.session.retire();
        second.settle();
        assert_eq!(shared.borrow().cleanups, vec![1]);
    }
}
