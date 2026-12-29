//! The reader: one document in the continuous page view (`ReaderScreen.svelte` + `ReaderPages.svelte`),
//! plus the reader half of the window bar (`WindowBar.svelte`).
//!
//! The division of labour is the Svelte one, kept: `mirk_ui_model::reader_pages` owns every decision
//! about the stack — layout, the visible window, the canvas budget, the render queue with its
//! cancellation and eviction, zoom and fit arithmetic, scroll anchors — and this module is the thin
//! part that applies those decisions to the window. It never recomputes a rule the model owns: it
//! drives [`PageSession`] through a [`ReaderHost`] implementation over pdfium (`mirk_scan`) and paints
//! the pages the model says to paint.
//!
//! # pdfium is bound per batch, never for the session
//!
//! `pdfium-render`'s `thread_safe` feature holds one process-wide mutex for as long as a `Pdfium`
//! instance is alive, so a reader that kept one would block every scan and cover in the application.
//! The workers here — [`geometry_on_worker`], [`render_page_on_worker`] and
//! [`reading_time_on_worker`] — bind the library, do their one job, and drop it before returning.
//! They run on the background executor, never on the UI thread. Required page reading times are read
//! lazily, one current page at a time, and cached per page.
//!
//! # Textures, not canvases
//!
//! GPUI 0.3 has no canvas: a rendered page becomes a [`gpui::RenderImage`] built straight from
//! pdfium's pixel buffer in the channel order GPUI paints (BGRA), so there is no PNG encode/decode
//! round-trip between the render and the screen. The host keeps those textures beside the model's
//! canvases and drops them exactly when the model clears a canvas, which is what makes eviction free
//! the page's memory instead of holding it "in case".
//!
//! # Bookkeeping
//!
//! The screen opens at the stored page and zoom (`commands::reader_position`,
//! `commands::reader_zoom`) and records what the reader did through the pure models:
//! `reader_progress::PageRecorder` for the page with a 1200 ms quiet period,
//! `reader_session::ReadingSession` for visible-and-focused reading time and page visits, and the
//! reader's chosen zoom. [`Bookkeeping`] owns those models and queues each write; the shell applies
//! the queue through `commands::reader_remember_page`, `commands::reader_remember_zoom` and
//! `commands::reader_record_session`, the same commands the Tauri shell called.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use gpui::{
    anchored, deferred, div, img, point, prelude::*, px, svg, transparent_black, AnyElement, App,
    Entity, FocusHandle, KeyDownEvent, MouseButton, ObjectFit, RenderImage, ScrollHandle,
    SharedString, Subscription, Window,
};
use mirk_app::commands;
use mirk_i18n::Translate;
use mirk_library_model::library::LibraryEntry;
use mirk_scan::{
    bind_pdfium_library, document_geometry, error_reason_code, page_reading_time_ms, render_page,
    DocumentGeometry, GeometryOutcome, PageTarget, RenderOutcome, MIN_PAGE_READING_MS,
};
use mirk_store::Store;
use mirk_ui_model::reader_pages::{
    anchor_at, clamp_scale, fit_scale, offset_for_anchor, page_layout, page_window, with_page_size,
    CanvasBuffer, CanvasId, CleanupOutcome, LayoutOptions, PageBox, PageLayout, PageOwnership,
    PageRenderSnapshot, PageSession, PageSessionOptions, PageSize, PageWindow, PageWindowOptions,
    ReaderHost, ScrollAnchor, DEFAULT_OVERSCAN, DEFAULT_WINDOW_PAGES, PAGE_GAP, PAGE_STACK_PADDING,
};
use mirk_ui_model::reader_progress::{PageRecorder, RecorderClock};
use mirk_ui_model::reader_session::{ReadingSession, SessionFacts};
use mirk_ui_model::window::{
    auto_fit_rule, encode_reader_zoom, parse_reader_zoom, reader_wide_mode, reader_zoom, FitRule,
    ReaderFit, ReaderZoom, WindowLayout,
};

use crate::actions::{ValueAction, WindowAction};
use crate::popover::{self, PopoverKey};
use crate::text_input::{
    self, FieldInput, FieldKey, FieldKeyAction, FieldLink, FieldPointerAction, FieldState,
};
use crate::theme;
use crate::window_bar::control_tooltip;

/// The four-corner glyph that enters concentration.
const ICON_CONCENTRATE: &[u8] = include_bytes!("../assets/icons/concentrate.svg");
const ICON_ZOOM: &[u8] = include_bytes!("../assets/icons/zoom.svg");
const ICON_CHEVRON_DOWN: &[u8] = include_bytes!("../assets/icons/chevron_down.svg");

/// One flick of an inertial trackpad must not turn three pages.
const TURN_COOLDOWN_MS: u64 = 180;

/// How many CSS pixels one arrow key scrolls when the page is taller than the area.
const ARROW_SCROLL_PX: f64 = 48.0;

/// The percentage ladder the zoom menu offers, the same one the design has.
const LADDER: [f64; 10] = [
    50.0, 70.0, 85.0, 100.0, 125.0, 150.0, 175.0, 200.0, 300.0, 400.0,
];

/// The three fit rules the menu offers, in the order the reader meets them.
const FITS: [ReaderFit; 3] = [ReaderFit::Page, ReaderFit::Width, ReaderFit::Auto];

/// The symmetric band `fit_scale` subtracts for the page fit so the next page never peeks below the
/// sheet: `fit_scale` doubles it, and the stack puts `PAGE_STACK_PADDING` above the page and a full
/// `PAGE_GAP` below it, so half of `padding + gap` makes a page that exactly fits end where the next
/// page begins.
const PAGE_FIT_PADDING: f64 = (PAGE_STACK_PADDING + PAGE_GAP) / 2.0;

/// The human reason a cancelled page settle carries; the model never shows it, the failure is not a
/// defect in the page (`PageRenderSet`: cancellation is not failure).
const CANCELLED_PAGE: &str = "the page is no longer wanted";

/// The reader's horizontal padding in the windowed and maximized states.
const READER_PADDING: f64 = 20.0;

/// The reader's horizontal padding while concentrating.
const CONCENTRATION_PADDING: f64 = 24.0;

/// The width of the vertical progress gutter, drawn at every reading width.
const GUTTER_WIDTH: f64 = 28.0;

/// The gap between the sheet and the gutter beside it.
const GUTTER_GAP: f64 = 26.0;

/// The concentration progress ring's radius inside its 28 px box.
const CONCENTRATION_RING_RADIUS: f64 = 12.0;

/// The top window bar's height, which the reader's screen sits under (`window_bar::BAR_HEIGHT`).
const WINDOW_BAR_HEIGHT: f64 = crate::window_bar::BAR_HEIGHT as f64;

/// The bottom reader bar's height: the fixed strip that owns the page field, zoom and concentration
/// while the reader is not concentrating.
pub const BOTTOM_BAR_HEIGHT: f32 = 46.0;

/// The id every reader generation takes; a replaced document never shares its predecessor's canvases.
static NEXT_GENERATION: AtomicU32 = AtomicU32::new(1);

/// The keys the reader surface answers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReaderKey {
    /// Leaves concentration first, then the reader (`ReaderScreen.svelte` `onKeydown`).
    Escape,
    /// F11 (or Fn+F11): enters or leaves concentration, the reader's focus mode.
    ToggleConcentration,
    PageDown,
    PageUp,
    ArrowDown,
    ArrowUp,
    Home,
    End,
}

/// The reading area's geometry, in logical pixels, computed from the window and the mode.
///
/// The Svelte screen published these measurements as CSS custom properties and measured the column and
/// the scroller with a `ResizeObserver`; here the same numbers are a pure function of the window size
/// and the layout mode, so the fit rules and the drawn column can never disagree and the arithmetic is
/// tested without a window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ReadingArea {
    /// Width of the reading column: the white sheet's width and the width the fit rules measure.
    pub column_width: f64,
    /// Height of the scrolling box (the screen below the top bar and above the bottom reader bar).
    pub body_height: f64,
    /// The gutter column's width: 28 px while reading, 0 while concentrating.
    pub gutter: f64,
    /// The gutter column's left edge, from the screen's own left edge.
    pub gutter_left: f64,
    /// The reading column's left edge, from the screen's own left edge.
    pub column_left: f64,
    /// Whether the mode is the maximized wide mode.
    pub wide: bool,
    /// Whether the vertical gutter is drawn: always while reading, never while concentrating.
    pub show_gutter: bool,
}

/// Computes the reading area for one window size, mode and concentration state.
///
/// The V2 reader draws no border around a glass card: the white sheet is capped at 530 px in the
/// windowed reader, 640 px maximized and 660 px while concentrating, and the 28 px gutter sits 26 px
/// to its right at every reading width. The sheet and gutter group is centred inside the reader's
/// horizontal padding; a narrow window shrinks the sheet so the gutter stays inside it. While reading
/// (not concentrating) the 44 px top bar is subtracted from the body height, and the 46 px bottom
/// bar only in the windowed layout: the maximized reader keeps its controls in the top bar.
/// Concentration removes both bars and the gutter.
pub fn reading_area(
    window_width: f64,
    window_height: f64,
    layout: WindowLayout,
    concentrating: bool,
) -> ReadingArea {
    let bars = if concentrating {
        0.0
    } else if bottom_bar_visible(layout, concentrating) {
        WINDOW_BAR_HEIGHT + BOTTOM_BAR_HEIGHT as f64
    } else {
        WINDOW_BAR_HEIGHT
    };
    let body_height = (window_height - bars).max(0.0);

    let wide = reader_wide_mode(layout);
    let show_gutter = !concentrating;
    let gutter = if show_gutter { GUTTER_WIDTH } else { 0.0 };
    let gap = if show_gutter { GUTTER_GAP } else { 0.0 };
    let padding = if concentrating {
        CONCENTRATION_PADDING
    } else {
        READER_PADDING
    };
    let inner_width = (window_width - 2.0 * padding).max(0.0);
    // The reading column takes every pixel the gutter leaves: zooms above 100 % are never clipped by
    // an artificial sheet cap, and the fitted rules measure the window they actually have.
    let column_width = (inner_width - gap - gutter).max(0.0);
    let column_left = padding;
    let gutter_left = column_left + column_width + gap;

    ReadingArea {
        column_width,
        body_height,
        gutter,
        gutter_left,
        column_left,
        wide,
        show_gutter,
    }
}

/// The resolved [`FitRule`] one [`ReaderFit`] stands for in a given window mode.
pub fn resolved_fit_rule(rule: ReaderFit, layout: WindowLayout) -> FitRule {
    match rule {
        ReaderFit::Auto => auto_fit_rule(layout),
        ReaderFit::Page => FitRule::Page,
        ReaderFit::Width => FitRule::Width,
    }
}

/// The key the fit effect remembers: everything a re-fit reacts to except the page sizes.
fn fit_key(rule: ReaderFit, layout: WindowLayout, width: f64, height: f64) -> String {
    format!(
        "{}|{}|{:.2}x{:.2}",
        rule.as_str(),
        layout.as_str(),
        width,
        height
    )
}

/// Whether the reader's scroll container may move itself under a wheel or touch gesture.
///
/// Under the page fit the sheet has nowhere to scroll: the whole page already sits inside the viewport
/// and the wheel turns pages instead. GPUI's scroll container must therefore keep `overflow_y_hidden`
/// there, or its own scroll listener adds the wheel delta to the offset after the page turn and shifts
/// the page out of the viewport. Every other rule lets the container scroll as usual.
pub fn manual_scroll_allowed(rule: Option<FitRule>) -> bool {
    rule != Some(FitRule::Page)
}

/// The scroll offset that puts `page` wholly inside the viewport with the stack's padding around it
/// under the page fit rule.
///
/// The stack's top padding is what the preferred offset subtracts: a page's box starts at the padding
/// plus its predecessors, while the viewport starts at the scroll offset, so `box.top - padding`
/// leaves one padding band above the sheet and, because the fit already reserved a second band below
/// it, one below as well. The result is clamped to the interval where the whole page is visible and
/// the offset stays inside the stack; a page the fit rule could not fit stays at the nearest valid
/// offset rather than inventing one.
pub fn fit_page_scroll_offset(layout: &PageLayout, page: u32, viewport_height: f64) -> Option<f64> {
    let box_ = layout
        .boxes
        .iter()
        .find(|candidate| candidate.page == page)?;
    if !viewport_height.is_finite() {
        return None;
    }
    let viewport = viewport_height.max(0.0);
    let max_top = (layout.height - viewport).max(0.0);
    let lowest = (box_.top + box_.height - viewport).max(0.0);
    let highest = box_.top.min(max_top);
    if highest < lowest {
        return Some(lowest.min(max_top));
    }
    let preferred = box_.top - layout.padding;
    Some(preferred.clamp(lowest, highest))
}

/// Clamps a stored resume page into `0..page_count`, safely yielding 0 for zero-page geometry.
pub fn clamped_resume_page(page: u32, page_count: u32) -> u32 {
    if page_count == 0 {
        0
    } else {
        page.min(page_count - 1)
    }
}

/// How far through the document the reader is, as a whole number of percent.
///
/// `None` when the page count is unknown: a rail with no total would be a rail invented from nothing.
/// Mirrors `ReaderScreen.svelte`'s `percent`, including rounding half up.
pub fn percent_read(current_page: u32, total: Option<u32>) -> Option<u32> {
    let total = total?;
    if total == 0 {
        return None;
    }
    let raw = ((current_page as f64 + 1.0) / total as f64 * 100.0).round();
    Some(raw.clamp(0.0, 100.0) as u32)
}

/// Parses the page the reader typed in the bar, as the zero-based page the view scrolls to.
///
/// The typed number is one-based, like every page number a person sees; a value outside the document is
/// clamped to its own ends rather than refused, exactly as `ReaderScreen.svelte`'s `jump` does. A field
/// with no leading integer answers `None`, which leaves the reader where it is.
pub fn parse_jump(asked: &str, total: Option<u32>) -> Option<u32> {
    let value = parse_leading_int(asked)?;
    let last = match total {
        Some(total) => total as i64,
        None => value,
    };
    let page = value.min(last.max(1)).max(1);
    Some((page - 1) as u32)
}

/// The leading base-ten integer of `text`, with its sign, as `parseInt` reads it; `None` when there is none.
fn parse_leading_int(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let mut chars = trimmed.chars().peekable();
    let sign = match chars.peek() {
        Some('-') => {
            chars.next();
            -1
        }
        Some('+') => {
            chars.next();
            1
        }
        _ => 1,
    };
    let mut digits = String::new();
    while let Some(&ch) = chars.peek() {
        if ch.is_ascii_digit() {
            digits.push(ch);
            chars.next();
        } else {
            break;
        }
    }
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|value| value * sign)
}

/// What one keystroke in the bar's page field did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JumpKey {
    /// The field's text changed.
    Changed,
    /// The reader committed the typed page.
    Submit,
    /// The reader dismissed the field.
    Close,
    /// The key has no meaning in this field.
    Ignored,
}

/// Applies one keystroke to the bar's page field.
///
/// The field takes digits only, as a number input does; anything else is ignored but still consumed so
/// it never pages the document under the field. The caret, the selection and the clipboard go through
/// the same [`FieldState`] rule every other field obeys; the clipboard keys are routed by the shell.
pub fn apply_jump_key(typed: &mut String, edit: &mut FieldState, key: &FieldKey) -> JumpKey {
    match key {
        FieldKey::Insert(text) => {
            if edit.insert(typed, text) {
                JumpKey::Changed
            } else {
                JumpKey::Ignored
            }
        }
        FieldKey::Backspace => {
            if edit.backspace(typed) {
                JumpKey::Changed
            } else {
                JumpKey::Ignored
            }
        }
        FieldKey::Delete => {
            if edit.delete(typed) {
                JumpKey::Changed
            } else {
                JumpKey::Ignored
            }
        }
        FieldKey::Left
        | FieldKey::Right
        | FieldKey::SelectLeft
        | FieldKey::SelectRight
        | FieldKey::Home
        | FieldKey::End
        | FieldKey::SelectHome
        | FieldKey::SelectEnd
        | FieldKey::SelectAll => {
            edit.apply(typed, key);
            JumpKey::Ignored
        }
        FieldKey::Enter => JumpKey::Submit,
        FieldKey::Escape => JumpKey::Close,
        FieldKey::Copy
        | FieldKey::Cut
        | FieldKey::Paste
        | FieldKey::Up
        | FieldKey::Down
        | FieldKey::None => JumpKey::Ignored,
    }
}

/// One row of the reader's zoom menu, in the order the menu draws them (T15).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ZoomOption {
    /// One of the three fit rules.
    Fit(ReaderFit),
    /// One of the percentage rungs.
    Percent(f64),
}

/// The zoom menu's rows in drawing order: the fit rules, then the percentages (T15).
pub fn zoom_options() -> Vec<ZoomOption> {
    let mut options: Vec<ZoomOption> = FITS.into_iter().map(ZoomOption::Fit).collect();
    options.extend(LADDER.into_iter().map(ZoomOption::Percent));
    options
}

/// Which row of the zoom menu's box one option is drawn as, counting the divider above the
/// percentages (T15).
pub fn zoom_row(index: usize) -> usize {
    if index < FITS.len() {
        index
    } else {
        index + 1
    }
}

/// A zoom percentage as the control writes it: `50 %`, or `150.5 %` for a stored fractional value.
pub fn format_percent(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// What the zoom button says: the rule in force, or the percentage the reader chose.
pub fn zoom_label(pinned: Option<f64>, fit_mode: ReaderFit, t: &Translate) -> String {
    match pinned {
        Some(value) => format!("{} %", format_percent(value)),
        None => t.get(&format!("reader.fit.{}", fit_mode.as_str())),
    }
}

/// The live position text `ReaderPages.svelte` announces: the visible pages out of the document's count.
pub fn position_label(visible: &[u32], num_pages: u32) -> String {
    match (visible.first().copied(), visible.last().copied()) {
        (Some(first), Some(last)) if first == last => format!("Page {first} of {num_pages}"),
        (Some(first), Some(last)) => format!("Pages {first}–{last} of {num_pages}"),
        _ => "No pages".to_string(),
    }
}

/// The work's byline: the authors joined for the bar, empty when nobody is named.
pub fn reader_byline(authors: &[String]) -> String {
    authors.join(", ")
}

/// The two pieces the page field visually shows: the current page and `/ total`.
pub fn page_field_parts(page: u32, total: Option<u32>) -> (String, Option<String>) {
    (
        page.to_string(),
        total.map(|total_pages| format!("/ {total_pages}")),
    )
}

/// The page field's full visual text, such as `63 / 174`.
pub fn page_field_text(page: u32, total: Option<u32>) -> String {
    let (current, total) = page_field_parts(page, total);
    match total {
        Some(total) => format!("{current} {total}"),
        None => current,
    }
}

/// The page field's accessible label: the localized jump control and the visual position.
pub fn page_field_aria_label(page: u32, total: Option<u32>, t: &Translate) -> String {
    format!("{}: {}", t.get("reader.jump"), page_field_text(page, total))
}

/// The page field's hover label, shared by its display and asking modes.
pub fn page_field_tooltip_label(t: &Translate) -> SharedString {
    SharedString::from(t.get("reader.jump"))
}

/// The concentration control's hover label.
pub fn concentration_tooltip_label(t: &Translate) -> SharedString {
    SharedString::from(t.get("reader.concentration"))
}

/// Whether the reader draws the bottom control bar: only the windowed layout, while not
/// concentrating. The maximized layout keeps its controls in the top bar.
pub fn bottom_bar_visible(layout: WindowLayout, concentrating: bool) -> bool {
    !concentrating && layout != WindowLayout::Auto
}

/// Whether the maximized reader's reading controls belong in the top bar: only maximized, once the
/// document is ready and while not concentrating.
pub fn top_controls_visible(layout: WindowLayout, ready: bool, concentrating: bool) -> bool {
    layout == WindowLayout::Auto && ready && !concentrating
}

/// Which way the zoom menu opens from its trigger.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ZoomMenuPlacement {
    /// Upward from the windowed bottom bar.
    Up,
    /// Downward from the maximized top bar.
    Down,
}

/// The zoom menu opens upward in the windowed bottom bar and downward from the maximized top bar.
fn zoom_menu_placement(layout: WindowLayout) -> ZoomMenuPlacement {
    if reader_wide_mode(layout) {
        ZoomMenuPlacement::Down
    } else {
        ZoomMenuPlacement::Up
    }
}

/// One page's condition as the screen states it (`ReaderPages.svelte` in the slot's markup).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageCondition<'a> {
    /// The page has a canvas holding a drawing made at the current scale.
    Drawn,
    /// A render is running for it right now.
    Drawing,
    /// A render is queued for it (or was cancelled and waits behind the renders that are stopping).
    Waiting,
    /// It could not be drawn, with the renderer's reason.
    Failed(&'a str),
}

/// Reads one page's condition out of the render set's snapshot.
///
/// A failure wins over everything, exactly as the Svelte slot checked `failureFor` before `isDrawn`.
pub fn page_condition(snapshot: &PageRenderSnapshot, page: u32) -> PageCondition<'_> {
    if let Some(failure) = snapshot.failed.iter().find(|failure| failure.page == page) {
        return PageCondition::Failed(&failure.reason);
    }
    if snapshot.drawn.contains(&page) {
        return PageCondition::Drawn;
    }
    if snapshot.drawing.contains(&page) {
        PageCondition::Drawing
    } else {
        PageCondition::Waiting
    }
}

/// Reads one keystroke into the reader key it means, or `None`.
///
/// A chord with a command modifier is not a reader key: it belongs to the window or the application.
pub fn reader_key(event: &KeyDownEvent) -> Option<ReaderKey> {
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return None;
    }
    // F11 is the desktop's own focus shortcut; Fn+F11 reaches the same key with GPUI's function
    // modifier still set, which is allowed here.
    if event.keystroke.key.eq_ignore_ascii_case("f11") {
        return Some(ReaderKey::ToggleConcentration);
    }
    match event.keystroke.key.as_str() {
        "escape" => Some(ReaderKey::Escape),
        "pagedown" => Some(ReaderKey::PageDown),
        "pageup" => Some(ReaderKey::PageUp),
        "down" => Some(ReaderKey::ArrowDown),
        "up" => Some(ReaderKey::ArrowUp),
        "home" => Some(ReaderKey::Home),
        "end" => Some(ReaderKey::End),
        _ => None,
    }
}

/// The page a turn from the page on screen lands on, clamped to the document.
///
/// Shows the same rule as `ReaderPages.svelte`'s `pageTurn`: the first visible page plus the direction,
/// never below the first page and never past the last box.
pub fn page_turn_target(visible_first: u32, direction: i32, page_count: usize) -> Option<u32> {
    if page_count == 0 {
        return None;
    }
    let target = (visible_first as i64 + direction as i64).clamp(1, page_count as i64) as u32;
    Some(target)
}

/// Why the document's geometry could not be read, for the log and the catalogue.
#[derive(Debug)]
pub struct WorkerFailure {
    /// The human reason, for stderr only (S1).
    pub reason: String,
    /// The catalogue code the screen translates (S2).
    pub reason_code: &'static str,
}

/// Reads the document's page count and per-page size on a worker thread.
///
/// Binds pdfium for this one call and drops it before returning, so the process-wide pdfium mutex is
/// never held for the life of the reader.
pub fn geometry_on_worker(document: &Path) -> Result<DocumentGeometry, WorkerFailure> {
    let pdfium = match bind_pdfium_library() {
        Ok(pdfium) => pdfium,
        Err(error) => {
            return Err(WorkerFailure {
                reason_code: error_reason_code(&error),
                reason: error.to_string(),
            });
        }
    };
    let outcome = document_geometry(&pdfium, document);
    drop(pdfium);
    match outcome {
        GeometryOutcome::Ready(geometry) => Ok(geometry),
        GeometryOutcome::Unavailable {
            reason,
            reason_code,
        } => Err(WorkerFailure {
            reason,
            reason_code,
        }),
    }
}

/// One page's pixels in the channel order GPUI's image texture paints.
#[derive(Debug)]
pub struct PagePixels {
    /// Device-pixel width of the texture.
    pub width: u32,
    /// Device-pixel height of the texture.
    pub height: u32,
    /// `width * height * 4` bytes of 8-bit BGRA, row-major, top-left origin.
    pub bgra: Vec<u8>,
}

/// Renders one page of the document on a worker thread.
///
/// `page` is the model's one-based page number. Binds pdfium for this one page and drops it before
/// returning: [`mirk_scan::render_page`] takes the crate's render lock for exactly this call, so a scan
/// or a cover in another screen can interleave between any two pages.
pub fn render_page_on_worker(document: &Path, page: u32, width: u32) -> Result<PagePixels, String> {
    let pdfium = bind_pdfium_library().map_err(|error| error.to_string())?;
    let outcome = render_page(
        &pdfium,
        document,
        page.saturating_sub(1),
        PageTarget::Width(width.max(1)),
    );
    drop(pdfium);
    match outcome {
        Ok(RenderOutcome::Rendered(bitmap)) => {
            let mirk_scan::PageBitmap {
                width,
                height,
                mut rgba,
            } = bitmap;
            // GPUI's image cache stores BGRA (`decode_static_image_from_decoder` swaps R and B); doing
            // it here keeps the pixel pass off the UI thread and hands the texture builder an owned
            // buffer with no second copy.
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            Ok(PagePixels {
                width,
                height,
                bgra: rgba,
            })
        }
        Ok(RenderOutcome::Unavailable { reason, .. }) => Err(reason),
        Err(error) => Err(error.to_string()),
    }
}

/// Reads one page's minimum reading time on a worker thread.
///
/// `page` is zero-based, exactly as `Progress.page`, `SessionVisit.page` and
/// [`mirk_scan::page_reading_time_ms`] are. Binds pdfium for this one page and drops it before
/// returning; if the library cannot be bound at all, the two-second floor is the answer, so a visit
/// is never dropped or left without a computed time for that reason.
pub fn reading_time_on_worker(document: &Path, page: u32) -> u32 {
    match bind_pdfium_library() {
        Ok(pdfium) => {
            let required_ms = page_reading_time_ms(&pdfium, document, page);
            drop(pdfium);
            required_ms
        }
        Err(_) => MIN_PAGE_READING_MS,
    }
}

/// Builds the GPUI texture for one finished page, with no encode or decode step in between.
///
/// `None` when the buffer the renderer returned cannot be a `width × height × 4` image.
pub fn texture_from_pixels(pixels: PagePixels) -> Option<std::sync::Arc<RenderImage>> {
    if pixels.width == 0 || pixels.height == 0 {
        return None;
    }
    let buffer = image::RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)?;
    Some(std::sync::Arc::new(RenderImage::new([image::Frame::new(
        buffer,
    )])))
}

/// One page render the model started and the shell must run on a worker.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RenderRequest {
    /// The reader generation that asked, so a replaced document ignores a late answer.
    pub generation: u32,
    /// The model's render id, reported back through [`PageSession::render_settled`].
    pub render_id: u64,
    /// The one-based page number.
    pub page: u32,
    /// The canvas the draw captured.
    pub canvas: CanvasId,
    /// The device-pixel width to render at.
    pub width: u32,
}

/// One page's canvas slot: the model's canvas and the texture it currently holds.
struct CanvasSlot {
    id: CanvasId,
    buffer: Option<CanvasBuffer>,
    css_width: f64,
    css_height: f64,
    image: Option<std::sync::Arc<RenderImage>>,
}

/// The state the model drives through [`ReaderHost`], shared between the session and the view.
///
/// Everything the host needs from the interface lives here — the canvases, the sizes the document's
/// geometry gave, the answers still to be delivered to the session, and the renders still to be handed
/// to workers — so the trait implementation stays a thin adapter and the view can drain the queues on
/// the UI thread right after every session call.
pub struct HostState {
    generation: u32,
    num_pages: u32,
    sizes: Vec<PageSize>,
    canvases: HashMap<u32, CanvasSlot>,
    page_by_canvas: HashMap<CanvasId, u32>,
    next_canvas: u64,
    acquire_answers: VecDeque<(u64, Result<PageSize, String>)>,
    measured: Vec<(u32, PageSize)>,
    requests: VecDeque<RenderRequest>,
    cancelled: HashSet<u64>,
    running: HashSet<u64>,
}

impl HostState {
    fn new(generation: u32, num_pages: u32, sizes: Vec<PageSize>) -> Self {
        Self {
            generation,
            num_pages,
            sizes,
            canvases: HashMap::new(),
            page_by_canvas: HashMap::new(),
            next_canvas: 0,
            acquire_answers: VecDeque::new(),
            measured: Vec::new(),
            requests: VecDeque::new(),
            cancelled: HashSet::new(),
            running: HashSet::new(),
        }
    }

    /// Registers a canvas for every page the window needs that has none yet.
    ///
    /// The Svelte view created a `<canvas>` per rendered slot before telling the session its window;
    /// this is the same step in a canvas-less toolkit.
    fn ensure_canvases(&mut self, pages: &[u32]) {
        for &page in pages {
            if !self.canvases.contains_key(&page) {
                self.next_canvas += 1;
                let id = CanvasId(self.next_canvas);
                self.canvases.insert(
                    page,
                    CanvasSlot {
                        id,
                        buffer: None,
                        css_width: 0.0,
                        css_height: 0.0,
                        image: None,
                    },
                );
                self.page_by_canvas.insert(id, page);
            }
        }
    }

    /// Drops the slots of pages that left the window, releasing their textures.
    fn retain_pages(&mut self, pages: &[u32]) {
        let keep: HashSet<u32> = pages.iter().copied().collect();
        let dropped: Vec<u32> = self
            .canvases
            .keys()
            .copied()
            .filter(|page| !keep.contains(page))
            .collect();
        for page in dropped {
            if let Some(slot) = self.canvases.remove(&page) {
                self.page_by_canvas.remove(&slot.id);
            }
        }
    }

    fn take_acquire_answers(&mut self) -> Vec<(u64, Result<PageSize, String>)> {
        self.acquire_answers.drain(..).collect()
    }

    fn take_measured(&mut self) -> Vec<(u32, PageSize)> {
        std::mem::take(&mut self.measured)
    }

    /// The requests the model cancelled before a worker ever took them: they are settled without a
    /// render, since nothing can still be writing to their canvas.
    fn take_cancelled_requests(&mut self) -> Vec<u64> {
        let mut settled = Vec::new();
        let mut remaining = VecDeque::new();
        while let Some(request) = self.requests.pop_front() {
            if self.cancelled.remove(&request.render_id) {
                self.running.remove(&request.render_id);
                settled.push(request.render_id);
            } else {
                remaining.push_back(request);
            }
        }
        self.requests = remaining;
        settled
    }

    fn take_requests(&mut self) -> Vec<RenderRequest> {
        self.requests.drain(..).collect()
    }

    fn is_cancelled(&self, render_id: u64) -> bool {
        self.cancelled.contains(&render_id)
    }

    fn finish_render(&mut self, render_id: u64) {
        self.running.remove(&render_id);
        self.cancelled.remove(&render_id);
    }

    fn set_image(&mut self, canvas: CanvasId, image: std::sync::Arc<RenderImage>) {
        if let Some(page) = self.page_by_canvas.get(&canvas).copied() {
            if let Some(slot) = self.canvases.get_mut(&page) {
                slot.image = Some(image);
            }
        }
    }

    /// The texture a page currently holds, if its canvas was drawn.
    pub fn image_for(&self, page: u32) -> Option<std::sync::Arc<RenderImage>> {
        self.canvases.get(&page).and_then(|slot| slot.image.clone())
    }
}

/// The [`ReaderHost`] the GPUI shell gives a [`PageSession`].
struct GpuiHost {
    shared: Rc<RefCell<HostState>>,
}

impl ReaderHost for GpuiHost {
    fn num_pages(&self) -> u32 {
        self.shared.borrow().num_pages
    }

    fn acquire_page(&mut self, request_id: u64, page: u32) {
        let mut host = self.shared.borrow_mut();
        let answer = match (page as usize)
            .checked_sub(1)
            .and_then(|index| host.sizes.get(index).copied())
        {
            Some(size) => Ok(size),
            None => Err(format!("page {page} is not in this document")),
        };
        host.acquire_answers.push_back((request_id, answer));
    }

    fn cleanup_page(&mut self, _page: u32) -> CleanupOutcome {
        // This shell keeps no pdfium page objects between renders: each render loads the document,
        // draws its one page and releases it, so there is nothing left to clean.
        CleanupOutcome::Cleaned
    }

    fn canvas(&mut self, page: u32) -> Option<CanvasId> {
        self.shared.borrow().canvases.get(&page).map(|slot| slot.id)
    }

    fn configure_canvas(
        &mut self,
        canvas: CanvasId,
        buffer: CanvasBuffer,
        css_width: f64,
        css_height: f64,
    ) {
        let mut host = self.shared.borrow_mut();
        if let Some(page) = host.page_by_canvas.get(&canvas).copied() {
            if let Some(slot) = host.canvases.get_mut(&page) {
                slot.buffer = Some(buffer);
                slot.css_width = css_width;
                slot.css_height = css_height;
            }
        }
    }

    fn clear_canvas(&mut self, canvas: CanvasId) {
        let mut host = self.shared.borrow_mut();
        if let Some(page) = host.page_by_canvas.get(&canvas).copied() {
            if let Some(slot) = host.canvases.get_mut(&page) {
                slot.image = None;
                slot.buffer = None;
            }
        }
    }

    fn start_render(
        &mut self,
        render_id: u64,
        page: u32,
        canvas: CanvasId,
        viewport: PageSize,
    ) -> Result<(), String> {
        if !viewport.width.is_finite() || viewport.width <= 0.0 {
            return Err(format!(
                "the page's render width is not a size: {}",
                viewport.width
            ));
        }
        let width = viewport.width.round().min(i32::MAX as f64).max(1.0) as u32;
        let mut host = self.shared.borrow_mut();
        if host.canvases.get(&page).map(|slot| slot.id) != Some(canvas) {
            return Err(format!("page {page} has no canvas to draw into"));
        }
        let generation = host.generation;
        host.running.insert(render_id);
        host.requests.push_back(RenderRequest {
            generation,
            render_id,
            page,
            canvas,
            width,
        });
        Ok(())
    }

    fn cancel_render(&mut self, render_id: u64) {
        self.shared.borrow_mut().cancelled.insert(render_id);
    }

    fn changed(&mut self) {
        // The view re-reads the model's snapshot after every session call it makes, so there is no
        // external listener to wake from inside the model's own call stack.
    }

    fn page_measured(&mut self, page: u32, size: PageSize) {
        self.shared.borrow_mut().measured.push((page, size));
    }
}

/// One write the reader's bookkeeping produced for the shell to apply with the store.
///
/// The models decide when a page, a zoom or a session is worth recording; this is the small queue the
/// shell drains and hands to `mirk_app::commands` with the store the shell owns.
#[derive(Debug, Clone, PartialEq)]
pub enum BookkeepingWrite {
    /// The quiet-period recorder committed one zero-based page.
    Page { id: i64, page: u32 },
    /// The reader chose a zoom for this page, or closed after choosing one.
    Zoom {
        id: i64,
        page: u32,
        zoom: ReaderZoom,
    },
    /// The reading session finished; its visits travel inside the facts.
    Session { id: i64, facts: SessionFacts },
}

/// A recorder clock the shell can also poll for the deadline at which it must wake the recorder.
///
/// `PageRecorder` schedules at most one wake-up at a time; this is the same injectable clock shape the
/// model already exposes, with the one query a GPUI timer task needs to know how long to wait.
pub trait BookkeepingClock: RecorderClock {
    /// The instant the pending wake-up is due, or `None` when nothing is scheduled.
    fn next_deadline(&self) -> Option<Instant>;
    /// Reports whether the pending wake-up is due now, clearing it so it is reported once.
    fn take_due(&mut self) -> bool;
}

/// The production recorder clock: a monotonic deadline for the one pending quiet period.
#[derive(Debug, Default)]
pub struct DeadlineClock {
    next_handle: u64,
    pending: Option<(u64, Instant)>,
}

impl DeadlineClock {
    pub fn new() -> Self {
        Self::default()
    }
}

impl RecorderClock for DeadlineClock {
    fn set_timeout(&mut self, ms: u64) -> u64 {
        self.next_handle += 1;
        let handle = self.next_handle;
        self.pending = Some((handle, Instant::now() + Duration::from_millis(ms)));
        handle
    }

    fn clear_timeout(&mut self, handle: u64) {
        if self
            .pending
            .is_some_and(|(scheduled, _)| scheduled == handle)
        {
            self.pending = None;
        }
    }
}

impl BookkeepingClock for DeadlineClock {
    fn next_deadline(&self) -> Option<Instant> {
        self.pending.map(|(_, deadline)| deadline)
    }

    fn take_due(&mut self) -> bool {
        let due = self
            .pending
            .is_some_and(|(_, deadline)| deadline <= Instant::now());
        if due {
            self.pending = None;
        }
        due
    }
}

/// Unix milliseconds, the instant unit `ReadingSession` integrates in.
fn system_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// The reader's bookkeeping moments, wired to the already-ported pure models.
///
/// - [`opened`](Bookkeeping::opened): the document settled and the first page is on screen; the
///   recorder starts and the session takes its first visit.
/// - [`page_reported`](Bookkeeping::page_reported): the page the reader is on changed, which the
///   recorder observes after the quiet period and the session records as a visit and an interaction.
/// - [`zoom_chosen`](Bookkeeping::zoom_chosen): the reader named a zoom in the control (only a choice
///   is written — an untouched zoom writes nothing).
/// - [`closed`](Bookkeeping::closed): the reader is leaving; the last quiet period is flushed, the
///   chosen zoom is written again and the session's facts are written once.
/// - [`set_required_ms`](Bookkeeping::set_required_ms): a background worker answered a current
///   page's required reading time; it is attached to the current visit or cached for a later one.
///
/// The writes are queued in [`BookkeepingWrite`] order and drained by the shell; nothing here touches
/// the store, so the rules stay testable with injected clocks.
pub struct Bookkeeping {
    id: Option<i64>,
    last_page: Option<u32>,
    recorder: Option<PageRecorder>,
    session: Option<ReadingSession>,
    writes: Rc<RefCell<Vec<BookkeepingWrite>>>,
    clock: Box<dyn BookkeepingClock>,
    now: Rc<dyn Fn() -> i64>,
    zoom_chosen: bool,
    /// Required reading times the workers already answered, per zero-based page.
    required_ms: HashMap<u32, i64>,
    /// Pages whose required time was already requested, so each page asks a worker at most once.
    required_requested: HashSet<u32>,
    /// Pages that became current and still need a required-time worker request.
    required_pending: VecDeque<u32>,
}

impl Default for Bookkeeping {
    fn default() -> Self {
        Self::new()
    }
}

impl Bookkeeping {
    /// The production bookkeeping: monotonic recorder deadlines and the Unix wall clock.
    pub fn new() -> Self {
        Self::with_clock_and_now(
            Box::new(DeadlineClock::new()),
            Rc::new(system_now_ms) as Rc<dyn Fn() -> i64>,
        )
    }

    /// The bookkeeping over an injected recorder clock and session clock, for tests.
    pub fn with_clock_and_now(clock: Box<dyn BookkeepingClock>, now: Rc<dyn Fn() -> i64>) -> Self {
        Self {
            id: None,
            last_page: None,
            recorder: None,
            session: None,
            writes: Rc::new(RefCell::new(Vec::new())),
            clock,
            now,
            zoom_chosen: false,
            required_ms: HashMap::new(),
            required_requested: HashSet::new(),
            required_pending: VecDeque::new(),
        }
    }

    /// The document settled and the first page is on screen.
    pub fn opened(&mut self, id: i64, page: u32) {
        self.id = Some(id);
        self.last_page = Some(page);
        self.required_ms.clear();
        self.required_requested.clear();
        self.required_pending.clear();
        let writes = Rc::clone(&self.writes);
        self.recorder = Some(PageRecorder::new(
            Box::new(move |changed| {
                writes
                    .borrow_mut()
                    .push(BookkeepingWrite::Page { id, page: changed });
                Ok(())
            }),
            None,
        ));
        let now = Rc::clone(&self.now);
        let mut session = ReadingSession::new(move || now());
        session.page(page);
        self.session = Some(session);
        self.request_required_time(page);
    }

    /// The page the reader is on changed.
    pub fn page_reported(&mut self, id: i64, page: u32) {
        if self.id != Some(id) || self.last_page == Some(page) {
            return;
        }
        self.last_page = Some(page);
        {
            let Self {
                recorder,
                session,
                clock,
                ..
            } = self;
            if let Some(recorder) = recorder.as_mut() {
                let recorder_clock: &mut dyn RecorderClock = &mut **clock;
                recorder.observe(page, recorder_clock);
            }
            if let Some(session) = session.as_mut() {
                session.page(page);
                session.interact();
            }
        }
        self.request_required_time(page);
    }

    /// Caches a page's worker-computed required time and, when that page is still current, attaches
    /// it to the current visit. A result for a page already left stays cached for the next visit and
    /// the visit that was left keeps `None`, so history applies the floor to it.
    pub fn set_required_ms(&mut self, page: u32, required_ms: i64) {
        if required_ms < 0 {
            return;
        }
        self.required_ms.insert(page, required_ms);
        if self.last_page == Some(page) {
            if let Some(session) = self.session.as_mut() {
                session.set_page_required_ms(page, required_ms);
            }
        }
    }

    /// Drains the pages that became current and still need their required time computed.
    pub fn take_required_requests(&mut self) -> Vec<u32> {
        self.required_pending.drain(..).collect()
    }

    /// Attaches a cached answer immediately, or queues one worker request for a page not asked yet.
    fn request_required_time(&mut self, page: u32) {
        if let Some(required_ms) = self.required_ms.get(&page).copied() {
            if let Some(session) = self.session.as_mut() {
                session.set_page_required_ms(page, required_ms);
            }
            return;
        }
        if self.required_requested.insert(page) {
            self.required_pending.push_back(page);
        }
    }

    /// The window is visible and focused, or it is not.
    pub fn set_active(&mut self, active: bool) {
        if let Some(session) = self.session.as_mut() {
            session.set_active(active);
        }
    }

    /// The reader did something: a scroll, a key, a click.
    pub fn interact(&mut self) {
        if let Some(session) = self.session.as_mut() {
            session.interact();
        }
    }

    /// The reader named a zoom in the control; only a choice is ever written.
    pub fn zoom_chosen(&mut self, id: i64, page: u32, zoom: ReaderZoom) {
        self.zoom_chosen = true;
        self.writes
            .borrow_mut()
            .push(BookkeepingWrite::Zoom { id, page, zoom });
    }

    /// The quiet period elapsed: write the pending page, if any.
    pub fn timeout_elapsed(&mut self) {
        if self.clock.take_due() {
            if let Some(recorder) = self.recorder.as_mut() {
                recorder.timeout_elapsed();
            }
        }
    }

    /// The reader is leaving: flush the pending page, remember a chosen zoom and finish the session.
    pub fn closed(&mut self, id: i64, page: u32, zoom: ReaderZoom) {
        if self.id != Some(id) {
            return;
        }
        if self.zoom_chosen {
            self.writes
                .borrow_mut()
                .push(BookkeepingWrite::Zoom { id, page, zoom });
        }
        {
            let Self {
                recorder, clock, ..
            } = self;
            if let Some(recorder) = recorder.as_mut() {
                let recorder_clock: &mut dyn RecorderClock = &mut **clock;
                recorder.flush(recorder_clock);
                recorder.stop(recorder_clock);
            }
        }
        self.recorder = None;
        if let Some(mut session) = self.session.take() {
            let facts = session.finish();
            self.writes
                .borrow_mut()
                .push(BookkeepingWrite::Session { id, facts });
        }
        self.id = None;
        self.last_page = None;
        self.required_ms.clear();
        self.required_requested.clear();
        self.required_pending.clear();
    }

    /// The deadline the shell's timer task must wake at, if any.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.clock.next_deadline()
    }

    /// Drains the writes queued since the last drain.
    pub fn take_writes(&mut self) -> Vec<BookkeepingWrite> {
        std::mem::take(&mut *self.writes.borrow_mut())
    }
}

/// Applies one bookkeeping write through the commands the Tauri shell exposed.
///
/// `reader_remember_page` records the page with the built-in reader's provenance (`Native`, `Exact`)
/// and a `read_at`, so this path cannot confuse it with a manual or external position; the command owns
/// that decision and this helper does not re-derive it. A failed write is reported to stderr and not
/// retried, the same stance a page recorder takes.
pub fn apply_bookkeeping_write(store: &Store, write: BookkeepingWrite) {
    match write {
        BookkeepingWrite::Page { id, page } => {
            if let Err(error) = commands::reader_remember_page(store, id, page) {
                eprintln!("the reader's page could not be stored: {error}");
            }
        }
        BookkeepingWrite::Zoom { id, page, zoom } => {
            let encoded = encode_reader_zoom(&zoom);
            if let Err(error) = commands::reader_remember_zoom(store, id, page, &encoded) {
                eprintln!("the reader's zoom could not be stored: {error}");
            }
        }
        BookkeepingWrite::Session { id, facts } => {
            let facts = commands::ReaderSessionFacts {
                started_at: facts.started_at,
                ended_at: facts.ended_at,
                active_ms: facts.active_ms,
                visits: facts
                    .visits
                    .into_iter()
                    .map(|visit| commands::ReaderSessionVisit {
                        page: visit.page,
                        observed_at: visit.observed_at,
                        visible_ms: visit.visible_ms,
                        required_ms: visit.required_ms,
                    })
                    .collect(),
            };
            if let Err(error) = commands::reader_record_session(store, id, facts) {
                eprintln!("the reading session could not be stored: {error}");
            }
        }
    }
}

/// One document's layout, render session and scroll state (`ReaderPages.svelte`).
pub struct Document {
    host: Rc<RefCell<HostState>>,
    session: PageSession,
    /// Each page's native size at scale 1, as `document_geometry` read it in one load.
    sizes: Vec<Option<PageSize>>,
    scale: f64,
    fit_rule: Option<ReaderFit>,
    fitted_for: Option<String>,
    snapshot: PageRenderSnapshot,
    layout: Option<PageLayout>,
    plan: Option<PageWindow>,
    boxes: Vec<PageBox>,
    scroller: ScrollHandle,
    scroll_top: f64,
    viewport_width: f64,
    viewport_height: f64,
    resumed: bool,
    last_turn: Option<Instant>,
    reported: Option<u32>,
    sizes_dirty: bool,
}

impl Document {
    fn compute_layout(&self) -> Option<PageLayout> {
        page_layout(
            &self.sizes,
            LayoutOptions::new(self.scale).with_padding(PAGE_STACK_PADDING),
        )
        .ok()
    }

    /// Writes a scroll offset into the handle (GPUI's offsets are negative going down).
    fn set_offset(&self, scroll_top: f64) {
        self.scroller
            .set_offset(point(px(0.0), px(-scroll_top as f32)));
    }

    /// Changes the zoom and keeps the reader where they were, anchored on page plus page fraction.
    ///
    /// The anchor is read from the layout in force before the change and applied in the new layout, the
    /// same rule `ReaderPages.svelte`'s `applyScale` applies through the model's pure functions.
    fn apply_scale(&mut self, next: f64) -> Option<PageLayout> {
        let clamped = clamp_scale(next).ok()?;
        if clamped == self.scale {
            return None;
        }
        let anchor = self
            .layout
            .as_ref()
            .and_then(|layout| anchor_at(layout, self.scroll_top).ok().flatten());
        self.scale = clamped;
        let next_layout = self.compute_layout();
        if let (Some(anchor), Some(layout)) = (anchor, next_layout.as_ref()) {
            if let Some(offset) = offset_for_anchor(layout, anchor) {
                self.scroll_top = offset;
                self.set_offset(offset);
            }
        }
        self.layout = next_layout.clone();
        next_layout
    }

    /// Replaces one page's estimated size with the size it really has, keeping the reader where they were.
    fn correct_page_size(&mut self, page: u32, size: PageSize) -> bool {
        let Some(index) = (page as usize).checked_sub(1) else {
            return false;
        };
        if index >= self.sizes.len() {
            return false;
        }
        if let Some(known) = self.sizes[index] {
            if known.width == size.width && known.height == size.height {
                return false;
            }
        }
        let anchor = self
            .layout
            .as_ref()
            .and_then(|layout| anchor_at(layout, self.scroll_top).ok().flatten());
        let next = match with_page_size(&self.sizes, page, size) {
            Ok(next) => next,
            Err(_) => return false,
        };
        self.sizes = next;
        self.sizes_dirty = true;
        if let (Some(anchor), Some(layout)) = (anchor, self.compute_layout()) {
            if let Some(offset) = offset_for_anchor(&layout, anchor) {
                self.scroll_top = offset;
                self.set_offset(offset);
            }
        }
        true
    }

    /// Delivers every settled answer and every cancelled request the model is waiting on, and collects
    /// the draws it asked to start.
    fn drain(&mut self) -> Vec<RenderRequest> {
        let mut spawnable = Vec::new();
        for _ in 0..8 {
            let answers = self.host.borrow_mut().take_acquire_answers();
            let measured = self.host.borrow_mut().take_measured();
            let cancelled = self.host.borrow_mut().take_cancelled_requests();
            let mut progressed = false;
            for (request_id, outcome) in answers {
                self.session.page_request_settled(request_id, outcome);
                progressed = true;
            }
            for (page, size) in measured {
                if self.correct_page_size(page, size) {
                    self.sizes_dirty = true;
                }
                progressed = true;
            }
            for render_id in cancelled {
                self.session
                    .render_settled(render_id, Err(CANCELLED_PAGE.to_string()));
                progressed = true;
            }
            spawnable.extend(self.host.borrow_mut().take_requests());
            if !progressed {
                break;
            }
        }
        spawnable
    }

    /// Reports a finished render to the session, keeping the texture when the page is still wanted.
    fn settle_render(
        &mut self,
        render_id: u64,
        canvas: CanvasId,
        outcome: Result<PagePixels, String>,
    ) -> Vec<RenderRequest> {
        let cancelled = self.host.borrow().is_cancelled(render_id);
        let settled = if cancelled {
            Err(CANCELLED_PAGE.to_string())
        } else {
            match outcome {
                Ok(pixels) => match texture_from_pixels(pixels) {
                    Some(image) => {
                        self.host.borrow_mut().set_image(canvas, image);
                        Ok(())
                    }
                    None => Err("the page's pixels could not be built into a texture".to_string()),
                },
                Err(reason) => {
                    eprintln!("the page could not be drawn: {reason}");
                    Err(reason)
                }
            }
        };
        self.host.borrow_mut().finish_render(render_id);
        self.session.render_settled(render_id, settled);
        let requests = self.drain();
        self.snapshot = self.session.snapshot();
        requests
    }

    /// Tries one failed page again, through the model's own retry rule.
    fn retry(&mut self, page: u32) -> Vec<RenderRequest> {
        self.session.retry(page);
        let requests = self.drain();
        self.snapshot = self.session.snapshot();
        requests
    }

    /// The texture a page holds, or `None` while it has none.
    pub fn image(&self, page: u32) -> Option<std::sync::Arc<RenderImage>> {
        self.host.borrow().image_for(page)
    }
}

/// Where the reader screen stands.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ReaderPhase {
    /// The document's geometry is being read.
    Opening,
    /// The document loaded and the page view owns it.
    Ready,
    /// The document could not be opened; the catalogue code names the sentence the screen shows.
    Failed { reason_code: String },
}

/// The open reader: the document's screen state, its zoom controls and its page view.
pub struct Reader {
    /// The document's id in the store.
    pub id: i64,
    /// The document's path on disk.
    pub path: PathBuf,
    /// The work's title, as the listing resolved it.
    pub title: String,
    /// The authors joined for the bar; empty when nobody is named.
    pub byline: String,
    /// The work's cover on disk, when one exists; the shell resolves it through its cover cache, so a
    /// cover materialized on demand appears in the bar on the next frame.
    pub cover_path: Option<PathBuf>,
    /// The document's length as the listing knows it, or `None`.
    pub total: Option<u32>,
    /// The generation that keys this reader's canvases and late worker answers.
    pub generation: u32,
    /// Where the screen stands.
    pub phase: ReaderPhase,
    /// The page on screen, zero-based.
    pub current_page: u32,
    /// The page the reader asked to jump to, zero-based; applied once and cleared.
    pub jump_to_page: Option<u32>,
    /// Concentration: no chrome at all and the window in real fullscreen (S8).
    pub concentrating: bool,
    /// The fit rule the control names when no percentage pins the zoom.
    pub fit_mode: ReaderFit,
    /// The percentage the reader pinned, or `None` while a fit rule is in force.
    pub pinned: Option<f64>,
    /// Whether the zoom menu is open.
    pub zooming: bool,
    /// Whether the reader actually chose a zoom (only a choice is written).
    pub zoom_chosen: bool,
    /// Whether the bar's page field is open.
    pub asking: bool,
    /// What the reader typed in the page field.
    pub typed: String,
    /// The page field's caret and selection (T15).
    pub typed_edit: FieldState,
    /// The page field's text-input adapter (T15).
    pub typed_input: Entity<FieldInput>,
    /// The option the open zoom menu's arrows are on (T15).
    pub zoom_highlight: Option<usize>,
    /// The zoom button's focus handle, so the open menu's arrows and Escape reach it (T15).
    pub zoom_focus: FocusHandle,
    /// Keeps the open zoom menu's highlighted row scrolled into view (T15).
    pub zoom_scroll: ScrollHandle,
    /// The reader surface's focus handle: the keys belong to the pages while it holds focus.
    pub focus: FocusHandle,
    /// The page field's focus handle.
    pub jump_focus: FocusHandle,
    /// The window's mode, as the shell has it (read by the fit rules and the wide/narrow chrome).
    pub window_layout: WindowLayout,
    /// The reading area measured from the window this frame.
    pub area: ReadingArea,
    /// The page the reader opened at, zero-based, from the store.
    pub initial_page: u32,
    /// The screen's device pixel ratio, captured when the reader opened.
    pub pixel_ratio: f64,
    /// The reader's page recorder, session clock and chosen zoom.
    pub bookkeeping: Bookkeeping,
    doc: Option<Document>,
    /// Keeps the page field's blur subscription alive for exactly as long as the reader is open.
    _jump_blur: Option<Subscription>,
}

impl Reader {
    /// Builds the reader for one document: reads the stored page and zoom and starts from "opening".
    ///
    /// The store read is the same `reader_position` and `reader_zoom` the web shell invoked; the
    /// document's geometry and pages are asked for separately on the background executor.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        entry: &LibraryEntry,
        store: Option<&Store>,
        pixel_ratio: f64,
        focus: FocusHandle,
        jump_focus: FocusHandle,
        jump_blur: Subscription,
        cx: &mut App,
        jump_link: FieldLink,
    ) -> Self {
        let typed_input = cx.new(|_| FieldInput::new(jump_link, jump_focus.clone()));
        let zoom_focus = cx.focus_handle();
        let position = match store {
            Some(store) => match commands::reader_position(store, entry.id) {
                Ok(page) => page,
                Err(error) => {
                    eprintln!("the reader's stored page could not be read: {error}");
                    None
                }
            },
            None => None,
        };
        let stored_zoom = match store {
            Some(store) => match commands::reader_zoom(store, entry.id) {
                Ok(zoom) => zoom,
                Err(error) => {
                    eprintln!("the reader's stored zoom could not be read: {error}");
                    None
                }
            },
            None => None,
        };
        let zoom = reader_zoom(parse_reader_zoom(stored_zoom.as_deref()));
        let (fit_mode, pinned) = match zoom {
            ReaderZoom::Fit { rule } => (rule, None),
            ReaderZoom::Percent { value } => (ReaderFit::Auto, Some(value)),
        };
        let initial_page = position.unwrap_or(0);
        Self {
            id: entry.id,
            path: PathBuf::from(&entry.path),
            title: entry.title.clone(),
            byline: reader_byline(&entry.authors),
            cover_path: None,
            total: entry.pages,
            generation: NEXT_GENERATION.fetch_add(1, Ordering::Relaxed),
            phase: ReaderPhase::Opening,
            current_page: initial_page,
            jump_to_page: None,
            concentrating: false,
            fit_mode,
            pinned,
            zooming: false,
            zoom_chosen: false,
            asking: false,
            typed: String::new(),
            typed_edit: FieldState::digits(),
            typed_input,
            zoom_highlight: None,
            zoom_focus,
            zoom_scroll: ScrollHandle::new(),
            focus,
            jump_focus,
            window_layout: WindowLayout::Auto,
            area: reading_area(0.0, 0.0, WindowLayout::Auto, false),
            initial_page,
            pixel_ratio,
            bookkeeping: Bookkeeping::new(),
            doc: None,
            _jump_blur: Some(jump_blur),
        }
    }

    /// Adopts the geometry a worker read: the sizes, the session and its render set.
    pub fn adopt_geometry(&mut self, outcome: Result<DocumentGeometry, WorkerFailure>) {
        match outcome {
            Ok(geometry) => {
                let sizes: Vec<Option<PageSize>> = geometry
                    .pages
                    .iter()
                    .map(|page| {
                        Some(PageSize {
                            width: page.width as f64,
                            height: page.height as f64,
                        })
                    })
                    .collect();
                let num_pages = sizes.len() as u32;
                let host_sizes: Vec<PageSize> = sizes.iter().flatten().copied().collect();
                let host = Rc::new(RefCell::new(HostState::new(
                    self.generation,
                    num_pages,
                    host_sizes,
                )));
                let session = match PageSession::new(
                    GpuiHost {
                        shared: host.clone(),
                    },
                    Rc::new(PageOwnership::new()),
                    PageSessionOptions::new(self.generation, self.pixel_ratio),
                ) {
                    Ok(session) => session,
                    Err(error) => {
                        eprintln!("the reader's page session could not be created: {error}");
                        self.phase = ReaderPhase::Failed {
                            reason_code: mirk_scan::reason::UNKNOWN.to_string(),
                        };
                        return;
                    }
                };
                let scale = clamp_scale(self.initial_scale()).unwrap_or(1.0);
                let fit_rule = self.initial_fit_rule();
                self.doc = Some(Document {
                    host,
                    session,
                    sizes,
                    scale,
                    fit_rule,
                    fitted_for: None,
                    snapshot: PageRenderSnapshot {
                        scale,
                        window: Vec::new(),
                        drawn: Vec::new(),
                        drawing: Vec::new(),
                        failed: Vec::new(),
                    },
                    layout: None,
                    plan: None,
                    boxes: Vec::new(),
                    scroller: ScrollHandle::new(),
                    scroll_top: 0.0,
                    viewport_width: 0.0,
                    viewport_height: 0.0,
                    resumed: false,
                    last_turn: None,
                    reported: None,
                    sizes_dirty: false,
                });
                let initial_page = clamped_resume_page(self.initial_page, num_pages);
                self.initial_page = initial_page;
                self.current_page = initial_page;
                self.phase = ReaderPhase::Ready;
                self.bookkeeping.opened(self.id, initial_page);
            }
            Err(failure) => {
                eprintln!("the document could not be laid out: {}", failure.reason);
                self.phase = ReaderPhase::Failed {
                    reason_code: failure.reason_code.to_string(),
                };
            }
        }
    }

    /// The scale the screen opens at: a pinned percentage, or 1 for a fit rule to fit from.
    fn initial_scale(&self) -> f64 {
        match self.pinned {
            Some(value) => value / 100.0,
            None => 1.0,
        }
    }

    /// The fit rule the page view starts under, or `None` when a percentage pins the zoom or
    /// `auto` pins it at 100 %.
    fn initial_fit_rule(&self) -> Option<ReaderFit> {
        match self.pinned {
            Some(_) => None,
            None if self.fit_mode == ReaderFit::Auto => None,
            None => Some(self.fit_mode),
        }
    }

    /// The zoom in force, in the shape the work remembers it by (S18).
    pub fn current_zoom(&self) -> ReaderZoom {
        match self.pinned {
            Some(value) => ReaderZoom::Percent { value },
            None => ReaderZoom::Fit {
                rule: self.fit_mode,
            },
        }
    }

    /// The resolved fit rule in force, or `None` while a percentage pins the zoom.
    pub fn fitted_rule(&self) -> Option<FitRule> {
        let rule = self.doc.as_ref()?.fit_rule?;
        Some(resolved_fit_rule(rule, self.window_layout))
    }

    /// Brings the page view in step with the window: fit, resume, jump, the visible window, its
    /// canvases and the render queue. Answers the page renders the shell must start on workers.
    pub fn sync(
        &mut self,
        viewport: gpui::Size<gpui::Pixels>,
        layout: WindowLayout,
    ) -> Vec<RenderRequest> {
        self.window_layout = layout;
        self.area = reading_area(
            viewport.width.to_f64(),
            viewport.height.to_f64(),
            layout,
            self.concentrating,
        );
        let mut requests = Vec::new();
        // A page whose real size corrected the stack invalidates the plan it was given: apply the view
        // once more, bounded, as `ReaderPages.svelte` applied it again after the DOM caught up.
        for _ in 0..2 {
            requests.extend(self.sync_once());
            let dirty = self
                .doc
                .as_mut()
                .is_some_and(|doc| std::mem::take(&mut doc.sizes_dirty));
            if !dirty {
                break;
            }
        }
        requests
    }

    fn sync_once(&mut self) -> Vec<RenderRequest> {
        let area = self.area;
        let initial_page = self.initial_page;
        let Reader {
            doc,
            current_page,
            bookkeeping,
            id,
            jump_to_page,
            ..
        } = self;
        let Some(doc) = doc.as_mut() else {
            return Vec::new();
        };

        doc.viewport_width = area.column_width;
        doc.viewport_height = area.body_height;
        doc.scroll_top = (-doc.scroller.offset().y).to_f64().max(0.0);

        let Some(mut layout) = doc.compute_layout() else {
            return Vec::new();
        };
        // The browser clamps a scroll offset into the stack at paint; GPUI does the same at prepaint,
        // so the window is chosen against the clamped offset rather than an overscroll.
        let max_top = (layout.height - doc.viewport_height).max(0.0);
        if doc.scroll_top > max_top {
            doc.scroll_top = max_top;
            doc.set_offset(max_top);
        }
        doc.layout = Some(layout.clone());

        // The page the store remembers, applied once when the layout first exists.
        if !doc.resumed {
            doc.resumed = true;
            if initial_page > 0 {
                if let Some(offset) = offset_for_anchor(
                    &layout,
                    ScrollAnchor {
                        page: initial_page + 1,
                        ratio: 0.0,
                    },
                ) {
                    doc.scroll_top = offset;
                    doc.set_offset(offset);
                }
            }
        }

        // The fit rule in force, re-applied whenever it or the area changes.
        if let Some(rule) = doc.fit_rule {
            if doc.viewport_width > 0.0 && doc.viewport_height > 0.0 {
                let key = fit_key(
                    rule,
                    self.window_layout,
                    doc.viewport_width,
                    doc.viewport_height,
                );
                if doc.fitted_for.as_deref() != Some(key.as_str()) {
                    let resolved = resolved_fit_rule(rule, self.window_layout);
                    if let Some(fitted) = fit_scale(
                        resolved,
                        &doc.sizes,
                        doc.viewport_width,
                        doc.viewport_height,
                        PAGE_FIT_PADDING,
                    ) {
                        doc.fitted_for = Some(key);
                        if let Some(updated) = doc.apply_scale(fitted) {
                            layout = updated;
                        }
                    }
                }
            }
        }
        let max_top = (layout.height - doc.viewport_height).max(0.0);
        if doc.scroll_top > max_top {
            doc.scroll_top = max_top;
            doc.set_offset(max_top);
        }
        doc.layout = Some(layout.clone());

        // The page fit keeps the page the reader is on wholly inside the viewport (T20). A page turn
        // and a jump leave an offset inside these bounds already; this only corrects an offset left by
        // an earlier zoom or a manual scroll under another rule.
        let page_fit = doc
            .fit_rule
            .map(|rule| resolved_fit_rule(rule, self.window_layout))
            == Some(FitRule::Page);
        let max_top = (layout.height - doc.viewport_height).max(0.0);

        // The page the reader typed in the bar, brought to the top of the viewport.
        if let Some(target) = jump_to_page.take() {
            if let Some(box_) = layout.boxes.get(target as usize) {
                let offset = if page_fit {
                    fit_page_scroll_offset(&layout, target + 1, doc.viewport_height)
                        .unwrap_or(box_.top.min(max_top))
                } else {
                    box_.top.min(max_top)
                };
                doc.scroll_top = offset;
                doc.set_offset(offset);
                doc.reported = Some(target + 1);
                *current_page = target;
                bookkeeping.page_reported(*id, target);
            }
        }
        if doc.scroll_top > max_top {
            doc.scroll_top = max_top;
            doc.set_offset(max_top);
        }
        if page_fit {
            let target = doc
                .reported
                .unwrap_or_else(|| current_page.saturating_add(1))
                .clamp(1, layout.boxes.len().max(1) as u32);
            if let Some(offset) = fit_page_scroll_offset(&layout, target, doc.viewport_height) {
                if (offset - doc.scroll_top).abs() >= 0.5 {
                    doc.scroll_top = offset;
                    doc.set_offset(offset);
                }
            }
        }

        let plan = match page_window(
            &layout,
            PageWindowOptions {
                scroll_top: doc.scroll_top,
                viewport_height: doc.viewport_height,
                overscan: DEFAULT_OVERSCAN,
                max_pages: DEFAULT_WINDOW_PAGES,
            },
        ) {
            Ok(plan) => plan,
            Err(error) => {
                eprintln!("the reader could not choose its pages: {error}");
                return Vec::new();
            }
        };
        doc.boxes = layout
            .boxes
            .get(plan.start..plan.end)
            .map(<[PageBox]>::to_vec)
            .unwrap_or_default();

        // The model names the page the reader is on: the first visible page, or the last one at the
        // document's end even when the previous page still shows a sliver above it. When the whole
        // layout fits in the viewport there is no scroll evidence for that, so an explicit page turn
        // or jump keeps naming the page instead of being reset to the first visible one.
        if max_top > 0.5 {
            if let Some(current) = plan.current {
                if doc.reported != Some(current) {
                    doc.reported = Some(current);
                    *current_page = current.saturating_sub(1);
                    bookkeeping.page_reported(*id, *current_page);
                }
            }
        }

        doc.host.borrow_mut().ensure_canvases(&plan.pages);
        let scale = doc.scale;
        if let Err(error) = doc.session.set_view(&plan.pages, scale) {
            eprintln!("the reader could not apply its page view: {error}");
        }
        let requests = doc.drain();
        doc.snapshot = doc.session.snapshot();
        doc.host.borrow_mut().retain_pages(&plan.pages);
        doc.plan = Some(plan);
        requests
    }

    /// Reports a finished page render from a worker and answers the renders the model now wants.
    pub fn render_settled(
        &mut self,
        render_id: u64,
        canvas: CanvasId,
        outcome: Result<PagePixels, String>,
    ) -> Vec<RenderRequest> {
        match self.doc.as_mut() {
            Some(doc) => doc.settle_render(render_id, canvas, outcome),
            None => Vec::new(),
        }
    }

    /// Tries one failed page again.
    pub fn retry(&mut self, page: u32) -> Vec<RenderRequest> {
        match self.doc.as_mut() {
            Some(doc) => doc.retry(page),
            None => Vec::new(),
        }
    }

    /// Retires the session and runs the leaving hook; called once, when the reader closes.
    pub fn retire(&mut self) {
        let page = self.current_page;
        let zoom = self.current_zoom();
        self.bookkeeping.closed(self.id, page, zoom);
        if let Some(doc) = self.doc.as_mut() {
            doc.session.retire();
        }
        self.doc = None;
    }

    /// Opens or closes the zoom menu.
    pub fn toggle_zoom_menu(&mut self) {
        self.zooming = !self.zooming;
        self.zoom_highlight = None;
    }

    /// Applies one keystroke to the open zoom menu: the arrows walk its rows, Enter chooses the
    /// highlighted row and Escape closes it choosing nothing (T15).
    pub fn zoom_key(&mut self, key: PopoverKey) {
        let options = zoom_options();
        match key {
            PopoverKey::Up | PopoverKey::Down => {
                self.zoom_highlight = popover::step(self.zoom_highlight, options.len(), key);
                if let Some(index) = self.zoom_highlight {
                    self.zoom_scroll.scroll_to_item(zoom_row(index));
                }
            }
            PopoverKey::Enter => match self
                .zoom_highlight
                .and_then(|index| options.get(index).copied())
            {
                Some(ZoomOption::Fit(mode)) => self.choose_fit(mode),
                Some(ZoomOption::Percent(value)) => self.choose_percent(value),
                None => {
                    self.zooming = false;
                    self.zoom_highlight = None;
                }
            },
            PopoverKey::Escape => {
                self.zooming = false;
                self.zoom_highlight = None;
            }
            PopoverKey::None => {}
        }
    }

    /// Applies one of the three fit rules; the menu that named it closes itself.
    ///
    /// `auto` means the page's actual size (100 %): it pins the scale instead of following the window,
    /// so it cannot be the same thing as fitting the width.
    pub fn choose_fit(&mut self, mode: ReaderFit) {
        self.zooming = false;
        self.zoom_highlight = None;
        self.zoom_chosen = true;
        self.fit_mode = mode;
        self.pinned = None;
        if let Some(doc) = self.doc.as_mut() {
            if mode == ReaderFit::Auto {
                doc.fit_rule = None;
                doc.fitted_for = None;
                doc.apply_scale(1.0);
            } else {
                doc.fit_rule = Some(mode);
                doc.fitted_for = None;
            }
        }
        let zoom = self.current_zoom();
        self.bookkeeping
            .zoom_chosen(self.id, self.current_page, zoom);
    }

    /// Applies a named percentage; a percentage is an instruction, not a hint.
    pub fn choose_percent(&mut self, value: f64) {
        self.zooming = false;
        self.zoom_highlight = None;
        self.zoom_chosen = true;
        self.pinned = Some(value);
        self.fit_mode = ReaderFit::Auto;
        if let Some(doc) = self.doc.as_mut() {
            doc.fit_rule = None;
            doc.apply_scale(value / 100.0);
        }
        let zoom = self.current_zoom();
        self.bookkeeping
            .zoom_chosen(self.id, self.current_page, zoom);
    }

    /// Opens the bar's page field.
    pub fn open_jump_field(&mut self) {
        self.asking = true;
        self.typed.clear();
        self.typed_edit.reset();
    }

    /// Closes the bar's page field and clears what was typed.
    pub fn close_jump_field(&mut self) {
        self.asking = false;
        self.typed.clear();
        self.typed_edit.reset();
    }

    /// Applies one keystroke to the page field; `true` when the field closed and focus must return.
    pub fn jump_field_key(&mut self, key: &FieldKey) -> bool {
        match apply_jump_key(&mut self.typed, &mut self.typed_edit, key) {
            JumpKey::Changed | JumpKey::Ignored => false,
            JumpKey::Submit => {
                if let Some(target) = parse_jump(&self.typed, self.total) {
                    self.jump_to_page = Some(target);
                }
                self.close_jump_field();
                true
            }
            JumpKey::Close => {
                self.close_jump_field();
                true
            }
        }
    }

    /// Enters concentration: the chrome leaves and the bottom exit hint and progress ring stand in.
    pub fn enter_concentration(&mut self) {
        self.concentrating = true;
        self.zooming = false;
        self.asking = false;
    }

    /// Leaves concentration.
    pub fn leave_concentration(&mut self) {
        self.concentrating = false;
    }

    /// Answers one reader key, leaving Escape to the shell (it may have to leave fullscreen).
    pub fn key(&mut self, key: ReaderKey) {
        let page_fit = self.fitted_rule() == Some(FitRule::Page);
        match key {
            ReaderKey::Escape | ReaderKey::ToggleConcentration => {}
            ReaderKey::ArrowDown => {
                self.vertical_step(1, ARROW_SCROLL_PX, page_fit);
            }
            ReaderKey::PageDown => {
                self.vertical_step(1, self.viewport_height(), page_fit);
            }
            ReaderKey::ArrowUp => {
                self.vertical_step(-1, ARROW_SCROLL_PX, page_fit);
            }
            ReaderKey::PageUp => {
                self.vertical_step(-1, self.viewport_height(), page_fit);
            }
            ReaderKey::Home => {
                self.scroll_to(0.0);
                self.jump_current_page(1);
            }
            ReaderKey::End => {
                self.scroll_to(f64::INFINITY);
                let last = self
                    .doc
                    .as_ref()
                    .and_then(|doc| doc.layout.as_ref())
                    .map(|layout| layout.boxes.len() as u32)
                    .unwrap_or(0);
                if last > 0 {
                    self.jump_current_page(last);
                }
            }
        }
    }

    /// One arrow or page key: a page turn under the page fit, a scroll otherwise.
    fn vertical_step(&mut self, direction: i32, amount: f64, page_fit: bool) -> bool {
        if page_fit {
            return self.page_turn(direction);
        }
        let current = self.scroll_top();
        let max_top = self
            .doc
            .as_ref()
            .and_then(|doc| doc.layout.as_ref())
            .map(|layout| (layout.height - self.viewport_height()).max(0.0))
            .unwrap_or(0.0);
        let target = (current + direction as f64 * amount).clamp(0.0, max_top);
        if (target - current).abs() < 0.5 {
            // No scroll room left in that direction (a small zoom where several pages fit): the step
            // moves to the neighbouring page instead of doing nothing.
            return self.page_turn(direction);
        }
        self.scroll_to(target)
    }

    /// Makes `page` (one-based) the current page without needing scroll movement: the layout may fit
    /// entirely in the viewport, so the page change is reported explicitly.
    fn jump_current_page(&mut self, page: u32) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        if page == 0 || doc.reported == Some(page) {
            return;
        }
        doc.reported = Some(page);
        self.current_page = page - 1;
        self.bookkeeping.page_reported(self.id, page - 1);
    }

    /// A wheel gesture over the pages; only the page fit turns pages, anything else is the scroller's.
    pub fn wheel(&mut self, delta: f32) -> bool {
        if delta.abs() < 4.0 {
            return false;
        }
        {
            let Some(doc) = self.doc.as_ref() else {
                return false;
            };
            if let Some(last) = doc.last_turn {
                if last.elapsed() < Duration::from_millis(TURN_COOLDOWN_MS) {
                    return false;
                }
            }
        }
        // The page fit turns pages on the wheel; any other zoom lets the scroller scroll, except when
        // the whole layout fits and there is nothing to scroll, where the wheel still turns pages.
        let fits_without_scroll = self
            .doc
            .as_ref()
            .and_then(|doc| doc.layout.as_ref())
            .map(|layout| layout.height <= self.area.body_height + 0.5)
            .unwrap_or(false);
        if self.fitted_rule() != Some(FitRule::Page) && !fits_without_scroll {
            return false;
        }
        // GPUI's wheel delta is negative going down; the reader turns forward with a downward gesture.
        let direction = if delta < 0.0 { 1 } else { -1 };
        let turned = self.page_turn(direction);
        if turned {
            if let Some(doc) = self.doc.as_mut() {
                doc.last_turn = Some(Instant::now());
            }
        }
        turned
    }

    fn viewport_height(&self) -> f64 {
        self.doc
            .as_ref()
            .map(|doc| doc.viewport_height)
            .unwrap_or(0.0)
    }

    fn scroll_top(&self) -> f64 {
        self.doc.as_ref().map(|doc| doc.scroll_top).unwrap_or(0.0)
    }

    /// Moves the scroller to `top`, clipped to the stack; answers whether it moved.
    fn scroll_to(&mut self, top: f64) -> bool {
        let Some(doc) = self.doc.as_mut() else {
            return false;
        };
        let max_top = doc
            .layout
            .as_ref()
            .map(|layout| (layout.height - doc.viewport_height).max(0.0))
            .unwrap_or(0.0);
        let next = top.clamp(0.0, max_top);
        if (next - doc.scroll_top).abs() < 0.5 {
            return false;
        }
        doc.scroll_top = next;
        doc.set_offset(next);
        true
    }

    /// Turns to the neighbouring page, which is how a fitted page moves.
    pub fn page_turn(&mut self, direction: i32) -> bool {
        let target_and_top = {
            let Some(doc) = self.doc.as_mut() else {
                return false;
            };
            let Some(layout) = doc.layout.as_ref() else {
                return false;
            };
            let shown = doc
                .plan
                .as_ref()
                .and_then(|plan| plan.visible.first().copied())
                .unwrap_or(1);
            let Some(target) = page_turn_target(shown, direction, layout.boxes.len()) else {
                return false;
            };
            let Some(box_) = layout.boxes.get(target as usize - 1) else {
                return false;
            };
            let max_top = (layout.height - doc.viewport_height).max(0.0);
            (target, box_.top.min(max_top))
        };
        let (target, top) = target_and_top;
        if let Some(doc) = self.doc.as_mut() {
            doc.scroll_top = top;
            doc.set_offset(top);
            doc.reported = Some(target);
        }
        self.current_page = target - 1;
        self.bookkeeping.page_reported(self.id, self.current_page);
        true
    }
}

/// The zoom label the zoom control states in its accessible name.
pub fn zoom_button_label(reader: &Reader, t: &Translate) -> String {
    zoom_label(reader.pinned, reader.fit_mode, t)
}

/// The accessible name of the `Aa` zoom control: the localized control name and the zoom in force.
pub fn zoom_control_aria_label(current: &str, t: &Translate) -> String {
    format!("{}: {current}", t.get("reader.zoom"))
}

/// What the reader's controls do in the shell, as closures over the shell entity.
pub struct ReaderActions {
    /// Back control: leaves concentration first, then the reader for its origin screen.
    pub close: WindowAction,
    /// Opens the document with the system's own viewer when the reader cannot lay it out.
    pub fallback: WindowAction,
    /// Opens or closes the zoom menu.
    pub zoom_toggle: WindowAction,
    /// One keystroke in the open zoom menu (T15).
    pub zoom_key: ValueAction<PopoverKey>,
    /// Applies one fit rule.
    pub choose_fit: ValueAction<ReaderFit>,
    /// Pins one percentage.
    pub choose_percent: ValueAction<f64>,
    /// Enters concentration (and real fullscreen).
    pub concentrate: WindowAction,
    /// Leaves concentration (and real fullscreen).
    pub leave_concentration: WindowAction,
    /// Opens the bar's page field and focuses it.
    pub jump_open: WindowAction,
    /// Focuses the open page field without clearing what is typed (T15).
    pub jump_focus: WindowAction,
    /// One keystroke in the page field.
    pub jump_key: FieldKeyAction,
    /// One pointer gesture in the page field (T15).
    pub jump_pointer: FieldPointerAction,
    /// One reader key (keys that page or scroll the pages).
    pub key: ValueAction<ReaderKey>,
    /// One wheel gesture's vertical delta in pixels.
    pub wheel: ValueAction<f32>,
    /// The reader did something: a key, a click, a scroll.
    pub interact: WindowAction,
    /// Tries one failed page again.
    pub retry: ValueAction<u32>,
}

/// Renders the reader screen: the state while opening or failed, or the pages and their chrome,
/// with the bottom reader bar in the windowed layout whenever the reader is not concentrating.
pub fn render(
    reader: &Reader,
    t: Translate,
    actions: &ReaderActions,
    jump_focused: bool,
) -> AnyElement {
    let concentrating = reader.concentrating;
    let key_action = actions.key.clone();
    let interact_mouse = actions.interact.clone();
    let interact_key = actions.interact.clone();

    let mut root = div()
        .id("reader-screen")
        .track_focus(&reader.focus)
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(theme::canvas())
        .capture_any_mouse_down(move |_event, window, cx| {
            interact_mouse(window, cx);
        })
        .capture_key_down(move |_event, window, cx| {
            interact_key(window, cx);
        })
        .on_key_down(move |event, window, cx| {
            if let Some(key) = reader_key(event) {
                key_action(key, window, cx);
            }
        });

    match &reader.phase {
        ReaderPhase::Opening => {
            root = root.child(state_box(t.get("reader.opening"), None));
        }
        ReaderPhase::Failed { reason_code } => {
            let message = t.with(
                "reader.failed",
                &[("message", &t.error_sentence(Some(reason_code.as_str())))],
            );
            root = root.child(state_box(
                message,
                Some((t.get("reader.fallback"), actions.fallback.clone())),
            ));
        }
        ReaderPhase::Ready => {
            root = root.child(render_ready(reader, t, actions));
        }
    }

    if bottom_bar_visible(reader.window_layout, concentrating) {
        root = root.child(bottom_bar(reader, t, actions, jump_focused));
    }

    if concentrating {
        root = root.child(concentration_exit_hint(t, actions));
        if let Some(percent) = percent_read(reader.current_page, reader.total) {
            root = root.child(concentration_ring(percent, &t));
        }
    }
    root.into_any_element()
}

/// The centred state block: a sentence, and optionally the fallback button.
fn state_box(message: String, fallback: Option<(String, WindowAction)>) -> AnyElement {
    let mut block = div()
        .flex()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme::space_3())
        .p(theme::space_6())
        .text_size(theme::text_sm())
        .text_color(theme::fg_muted())
        .text_center()
        .child(SharedString::from(message));
    if let Some((label, action)) = fallback {
        block = block.child(
            div()
                .id("reader-fallback")
                .px(px(14.0))
                .py(px(6.0))
                .border_1()
                .border_color(theme::line_strong())
                .rounded(theme::r_sm())
                .text_color(theme::fg())
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_2()))
                .on_click(move |_event, window, cx| action(window, cx))
                .child(SharedString::from(label)),
        );
    }
    block.into_any_element()
}

/// The loaded document: the page stack and its vertical progress gutter, with no footer.
fn render_ready(reader: &Reader, t: Translate, actions: &ReaderActions) -> AnyElement {
    let Some(doc) = reader.doc.as_ref() else {
        return state_box(t.get("reader.opening"), None);
    };
    let area = reader.area;
    let percent = percent_read(reader.current_page, reader.total);

    let mut body = div().relative().flex_1().min_h_0().w_full();
    if let Some(layout) = doc.layout.as_ref() {
        body = body.child(scroller(reader, doc, layout, actions));
        if area.show_gutter {
            body = body.child(gutter(reader, area, layout.width, percent, &t));
        }
    }
    body.into_any_element()
}

/// The stack's left offset inside the clipped reading column.
///
/// Narrower sheets centre in the column; a sheet wider than the column (a 100 % page wider than the
/// 530 px windowed sheet) centres too, with both overflow sides clipped by the column rather than
/// spilling over the progress gutter.
pub fn stack_left_in_column(column_width: f64, layout_width: f64) -> f64 {
    (column_width - layout_width) / 2.0
}

/// The gutter's left edge for a sheet of `sheet_width`: a fixed gap to the right of the visible
/// sheet while it is narrower than the reading column, or the column's right edge when the sheet
/// fills or overflows it.
pub fn gutter_left_for(area: ReadingArea, sheet_width: f64) -> f64 {
    let at_sheet = area.column_left
        + stack_left_in_column(area.column_width, sheet_width)
        + sheet_width
        + GUTTER_GAP;
    at_sheet.min(area.gutter_left)
}

/// The scrolling surface: a stack as tall as the layout, with a slot for each page in the window.
fn scroller(
    reader: &Reader,
    doc: &Document,
    layout: &PageLayout,
    actions: &ReaderActions,
) -> AnyElement {
    let area = reader.area;
    let stack_left = stack_left_in_column(area.column_width, layout.width);

    let mut stack = div()
        .relative()
        .w_full()
        .h(px(layout.height.max(0.0) as f32));
    for box_ in doc.boxes.iter() {
        stack = stack.child(page_slot(doc, box_, stack_left, actions));
    }

    let wheel = actions.wheel.clone();
    let position = doc
        .plan
        .as_ref()
        .map(|plan| position_label(&plan.visible, doc.session.num_pages()))
        .unwrap_or_else(|| "No pages".to_string());

    // The scroller ends at the reading column, before the gutter: a page wider than the sheet is
    // clipped inside the column instead of painting under the progress rail.
    let mut surface = div()
        .id("reader-scroller")
        .absolute()
        .top(px(0.0))
        .left(px(area.column_left as f32))
        .w(px(area.column_width.max(0.0) as f32))
        .bottom(px(0.0));
    surface = if manual_scroll_allowed(reader.fitted_rule()) {
        surface.overflow_y_scroll()
    } else {
        surface.overflow_y_hidden()
    };
    surface
        .overflow_x_hidden()
        .track_scroll(&doc.scroller)
        .aria_label(SharedString::from(position))
        .on_scroll(move |event: &gpui::ScrollEvent, window, cx| {
            let delta = event.delta.pixel_delta(window.line_height()).y.to_f64() as f32;
            wheel(delta, window, cx);
        })
        .child(stack)
        .into_any_element()
}

/// One page's slot: the paper, its texture when drawn, or the status that says what is happening.
fn page_slot(
    doc: &Document,
    box_: &PageBox,
    stack_left: f64,
    actions: &ReaderActions,
) -> AnyElement {
    let left = stack_left + box_.left;
    let mut slot = div()
        .id(SharedString::from(format!("reader-page-{}", box_.page)))
        .absolute()
        .top(px(box_.top.max(0.0) as f32))
        .left(px(left as f32))
        .w(px(box_.width.max(0.0) as f32))
        .h(px(box_.height.max(0.0) as f32))
        .overflow_hidden()
        .rounded(px(3.0))
        .bg(theme::paper())
        .shadow(theme::page_shadow());

    if let Some(image) = doc.image(box_.page) {
        return slot
            .child(img(image).w_full().h_full().object_fit(ObjectFit::Fill))
            .into_any_element();
    }

    let page = box_.page;
    match page_condition(&doc.snapshot, page) {
        PageCondition::Drawn => {}
        PageCondition::Failed(reason) => {
            let retry = actions.retry.clone();
            slot = slot.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(theme::space_3())
                    .p(theme::space_4())
                    .bg(theme::page_failure_scrim())
                    .text_size(theme::text_sm())
                    .text_color(theme::fg())
                    .text_center()
                    .child(SharedString::from(format!(
                        "Page {page} could not be drawn: {reason}"
                    )))
                    .child(
                        div()
                            .id(SharedString::from(format!("reader-retry-{page}")))
                            .px(theme::space_3())
                            .py(theme::space_1())
                            .border_1()
                            .border_color(transparent_black())
                            .rounded(theme::r_sm())
                            .bg(theme::fg())
                            .text_color(theme::fg_on_loud())
                            .font_weight(theme::weight_medium())
                            .cursor_pointer()
                            .hover(|style| style.bg(theme::primary_hover()))
                            .aria_label(SharedString::from(format!("Retry page {page}")))
                            .on_click(move |_event, window, cx| retry(page, window, cx))
                            .child("Try again"),
                    ),
            );
        }
        PageCondition::Drawing | PageCondition::Waiting => {
            let message = if matches!(page_condition(&doc.snapshot, page), PageCondition::Drawing) {
                format!("Drawing page {page}…")
            } else {
                format!("Waiting to draw page {page}…")
            };
            slot = slot.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(theme::space_3())
                    .p(theme::space_4())
                    .bg(theme::page_loading_scrim())
                    .text_size(theme::text_sm())
                    .text_color(theme::fg())
                    .text_center()
                    .child(div().size(px(8.0)).rounded_full().bg(theme::brand()))
                    .child(SharedString::from(message)),
            );
        }
    }
    slot.into_any_element()
}

/// The vertical gutter beside the sheet: current page on top, the filled rail and total below.
fn gutter(
    reader: &Reader,
    area: ReadingArea,
    sheet_width: f64,
    percent: Option<u32>,
    t: &Translate,
) -> AnyElement {
    let fraction = percent.unwrap_or(0).min(100) as f32 / 100.0;
    let progress_label = match percent {
        Some(percent) => format!("{}: {percent} %", t.get("library.sort.progress")),
        None => t.get("library.sort.progress"),
    };
    let total = reader
        .total
        .map(|total_pages| total_pages.to_string())
        .unwrap_or_else(|| "—".to_string());

    div()
        .id("reader-gutter")
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(gutter_left_for(area, sheet_width) as f32))
        .w(px(area.gutter as f32))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .pt(px(6.0))
        .pb(px(4.0))
        .text_size(px(11.0))
        .text_color(theme::fg_muted())
        .aria_label(SharedString::from(progress_label))
        .child(SharedString::from((reader.current_page + 1).to_string()))
        .child(
            div()
                .w(px(2.0))
                .flex_1()
                .min_h(px(0.0))
                .rounded(px(2.0))
                .bg(theme::track())
                .overflow_hidden()
                .child(
                    div()
                        .w_full()
                        .h(gpui::relative(fraction))
                        .bg(theme::rail_fill()),
                ),
        )
        .child(SharedString::from(total))
        .into_any_element()
}

/// The windowed bottom reader bar: page field left, zoom menu centred and concentration right.
fn bottom_bar(
    reader: &Reader,
    t: Translate,
    actions: &ReaderActions,
    jump_focused: bool,
) -> AnyElement {
    let page = page_field(reader, &t, actions, jump_focused);
    let zoom = zoom_control(
        reader,
        t,
        actions,
        zoom_menu_placement(reader.window_layout),
    );
    let concentrate = concentration_control(t, actions);
    div()
        .id("reader-bottom-bar")
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .h(px(BOTTOM_BAR_HEIGHT))
        .w_full()
        .px(px(18.0))
        .bg(theme::canvas())
        .border_t_1()
        .border_color(theme::line())
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .w(px(74.0))
                .child(page),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .child(zoom),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .w(px(74.0))
                .child(concentrate),
        )
        .into_any_element()
}

/// The maximized reader's reading controls in the top bar: page field, zoom menu and concentration,
/// right-aligned before the window controls in that order.
pub fn top_controls(
    reader: &Reader,
    t: Translate,
    actions: &ReaderActions,
    jump_focused: bool,
) -> AnyElement {
    let page = page_field(reader, &t, actions, jump_focused);
    let zoom = zoom_control(
        reader,
        t,
        actions,
        zoom_menu_placement(reader.window_layout),
    );
    let concentrate = concentration_control(t, actions);
    div()
        .id("reader-top-controls")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .mx(px(4.0))
                .child(page),
        )
        .child(zoom)
        .child(concentrate)
        .into_any_element()
}

/// The page field in the bottom bar: the underline control showing `63 / 174`, or the open text
/// field while `asking`. Opening focuses it through `jump_open`; typing, pointer moves and focus go
/// through the reader's own field state and handlers.
fn page_field(
    reader: &Reader,
    t: &Translate,
    actions: &ReaderActions,
    jump_focused: bool,
) -> AnyElement {
    let page = reader.current_page + 1;
    let page_tooltip = page_field_tooltip_label(t);
    if reader.asking {
        let jump_label = t.get("reader.jump");
        let jump_key = actions.jump_key.clone();
        let field = text_input::render_field(
            SharedString::from("reader-jump"),
            &reader.typed,
            &reader.typed_edit,
            &reader.typed_input,
            None,
            SharedString::from(jump_label),
            &reader.jump_focus,
            jump_focused,
            text_input::FieldLook::Compact,
            actions.jump_focus.clone(),
            Rc::new(move |key: FieldKey, window: &mut Window, cx: &mut App| {
                // The page field is the reader's while it is open: the pages under it must not also
                // page on the same key. A key the field has no use for keeps bubbling, so F11 still
                // reaches the reader's own concentration shortcut.
                if !matches!(key, FieldKey::None) {
                    cx.stop_propagation();
                }
                jump_key(key, window, cx);
            }),
            actions.jump_pointer.clone(),
        )
        .flex_none()
        .w(px(32.0))
        .h(px(24.0))
        .px(px(0.0))
        .rounded(px(0.0))
        .border_0()
        .bg(transparent_black())
        .text_size(px(13.0));
        let mut row = div()
            .id("reader-page-field")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .h(px(30.0))
            .px(px(2.0))
            .border_b_1()
            .border_color(theme::line_strong())
            .text_size(px(11.0))
            .text_color(theme::fg_muted())
            .tooltip(control_tooltip(page_tooltip))
            .child(field);
        if let Some(total) = reader.total {
            row = row.child(SharedString::from(format!("/ {total}")));
        }
        row.into_any_element()
    } else {
        let open = actions.jump_open.clone();
        let label = page_field_aria_label(page, reader.total, t);
        let (current, total) = page_field_parts(page, reader.total);
        let mut field = div()
            .id("reader-page-field")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .h(px(30.0))
            .px(px(2.0))
            .border_b_1()
            .border_color(theme::line_strong())
            .text_size(px(11.0))
            .text_color(theme::fg_muted())
            .cursor_text()
            .aria_label(SharedString::from(label))
            .tooltip(control_tooltip(page_tooltip))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_event, window, cx| open(window, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .w(px(32.0))
                    .text_size(px(13.0))
                    .text_color(theme::fg())
                    .child(SharedString::from(current)),
            );
        if let Some(total) = total {
            field = field.child(SharedString::from(total));
        }
        field.into_any_element()
    }
}

/// The `Aa` zoom control and its menu; the menu opens upward above the bottom bar or downward from
/// the top bar and snaps inside the window when it would overflow.
fn zoom_control(
    reader: &Reader,
    t: Translate,
    actions: &ReaderActions,
    placement: ZoomMenuPlacement,
) -> AnyElement {
    let label = zoom_button_label(reader, &t);
    let zoom_tip = SharedString::from(zoom_control_aria_label(&label, &t));
    let toggle = actions.zoom_toggle.clone();
    let mut zoom_button = div()
        .id("reader-zoom")
        .track_focus(&reader.zoom_focus)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .h(px(28.0))
        .px(px(9.0))
        .rounded(theme::r_sm())
        .text_size(px(13.0))
        .text_color(theme::fg_muted())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
        .aria_label(zoom_tip.clone())
        .tooltip(control_tooltip(zoom_tip))
        .aria_expanded(reader.zooming)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_event, window, cx| toggle(window, cx))
        .child(
            svg()
                .data(ICON_ZOOM)
                .size(px(14.0))
                .text_color(theme::fg_muted()),
        )
        .child(SharedString::from(label.clone()))
        .child(
            svg()
                .data(ICON_CHEVRON_DOWN)
                .size(px(12.0))
                .text_color(theme::fg_muted()),
        );
    if reader.zooming {
        let zoom_key = actions.zoom_key.clone();
        zoom_button = zoom_button.on_key_down(move |event, window, cx| {
            let key = popover::popover_key(event);
            if key != PopoverKey::None {
                cx.stop_propagation();
                zoom_key(key, window, cx);
            }
        });
    }

    let mut zoom = div().relative().flex_none().child(zoom_button);
    if reader.zooming {
        let mut menu = div()
            .id("reader-zoom-menu")
            .flex()
            .flex_col()
            .p(px(6.0))
            .w(px(176.0))
            .max_h(px(320.0))
            .overflow_y_scroll()
            .track_scroll(&reader.zoom_scroll)
            .bg(theme::menu_bg())
            .border_1()
            .border_color(theme::line_strong())
            .rounded(theme::r_md())
            .shadow(theme::modal_shadow())
            .occlude();
        for (index, fit) in FITS.into_iter().enumerate() {
            let selected = reader.pinned.is_none() && reader.fit_mode == fit;
            let highlighted = reader.zoom_highlight == Some(index);
            let choose = actions.choose_fit.clone();
            let mut row = div()
                .id(SharedString::from(format!("reader-zoom-{}", fit.as_str())))
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::space_3())
                .w_full()
                .h(px(26.0))
                .px(theme::space_2())
                .rounded(theme::r_sm())
                .text_size(theme::text_xs())
                .text_color(if selected {
                    theme::fg()
                } else {
                    theme::fg_muted()
                })
                .cursor_pointer()
                .aria_selected(highlighted)
                .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_event, window, cx| choose(fit, window, cx))
                .child(SharedString::from(
                    t.get(&format!("reader.fit.{}", fit.as_str())),
                ))
                .child(
                    div()
                        .size(px(12.0))
                        .rounded_full()
                        .when(selected, |dot| dot.bg(theme::success()))
                        .when(!selected, |dot| dot.bg(theme::surface_3())),
                );
            if highlighted {
                row = row.bg(theme::surface_2());
            }
            menu = menu.child(row);
        }
        menu = menu.child(div().h(px(1.0)).my(px(6.0)).mx(px(8.0)).bg(theme::line()));
        for (offset, value) in LADDER.into_iter().enumerate() {
            let selected = reader.pinned == Some(value);
            let highlighted = reader.zoom_highlight == Some(FITS.len() + offset);
            let choose = actions.choose_percent.clone();
            let mut row = div()
                .id(SharedString::from(format!("reader-zoom-{}", value as i64)))
                .flex()
                .items_center()
                .w_full()
                .h(px(26.0))
                .px(theme::space_2())
                .rounded(theme::r_sm())
                .text_size(theme::text_xs())
                .text_color(if selected {
                    theme::fg()
                } else {
                    theme::fg_muted()
                })
                .cursor_pointer()
                .aria_selected(highlighted)
                .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_event, window, cx| choose(value, window, cx))
                .child(SharedString::from(format!("{} %", format_percent(value))));
            if highlighted {
                row = row.bg(theme::surface_2());
            }
            menu = menu.child(row);
        }
        let (anchor, y) = match placement {
            ZoomMenuPlacement::Up => (gpui::Anchor::BottomLeft, -6.0),
            // The 28 px trigger plus a 6 px gap puts the menu below the top bar control.
            ZoomMenuPlacement::Down => (gpui::Anchor::TopLeft, 34.0),
        };
        let overlay = anchored()
            .position_mode(gpui::AnchoredPositionMode::Local)
            .anchor(anchor)
            .position(point(px(0.0), px(y)))
            .snap_to_window_with_margin(px(8.0))
            .child(menu);
        zoom = zoom.child(deferred(overlay));
    }
    zoom.into_any_element()
}

/// The way into concentration, at the right of the windowed bottom bar or after zoom when the
/// maximized bar aligns everything to the left.
fn concentration_control(t: Translate, actions: &ReaderActions) -> AnyElement {
    let concentrate = actions.concentrate.clone();
    let concentrate_label = concentration_tooltip_label(&t);
    div()
        .id("reader-concentrate")
        .group("reader-concentrate-icon")
        .flex()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded(theme::r_sm())
        .text_color(theme::fg_muted())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
        .aria_label(concentrate_label.clone())
        .tooltip(control_tooltip(concentrate_label))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_event, window, cx| concentrate(window, cx))
        .child(
            svg()
                .data(ICON_CONCENTRATE)
                .size(px(18.0))
                .text_color(theme::fg_muted())
                .group_hover("reader-concentrate-icon", |style| {
                    style.text_color(theme::fg())
                }),
        )
        .into_any_element()
}

/// The circular progress ring's filled and total stroke lengths for `percent`.
pub fn progress_ring_dashes(percent: u32) -> (f64, f64) {
    let total = 2.0 * std::f64::consts::PI * CONCENTRATION_RING_RADIUS;
    let filled = total * percent.min(100) as f64 / 100.0;
    (filled, total)
}

/// The 28 px concentration progress ring as SVG, filled to the real reading percentage.
pub fn progress_ring_svg(percent: u32) -> String {
    let (filled, total) = progress_ring_dashes(percent);
    let rest = (total - filled).max(0.0);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="28" height="28" viewBox="0 0 28 28"><circle cx="14" cy="14" r="11" fill="#0a0714"/><circle cx="14" cy="14" r="12" fill="none" stroke="#ffffff1c" stroke-width="2"/><circle cx="14" cy="14" r="12" fill="none" stroke="#c47aa8" stroke-width="2" stroke-linecap="round" stroke-dasharray="{filled:.2} {rest:.2}" transform="rotate(-90 14 14)"/></svg>"##
    )
}

/// The subtle bottom-centre exit hint while concentrating; Escape (and a click) still leaves.
fn concentration_exit_hint(t: Translate, actions: &ReaderActions) -> AnyElement {
    let leave = actions.leave_concentration.clone();
    div()
        .absolute()
        .bottom(px(18.0))
        .left(px(0.0))
        .right(px(0.0))
        .flex()
        .justify_center()
        .child(
            div()
                .id("reader-leave-concentration")
                .flex()
                .items_center()
                .h(px(28.0))
                .px(px(12.0))
                .border_1()
                .border_color(theme::glass_border())
                .rounded(theme::r_full())
                .bg(theme::glass())
                .text_size(px(11.0))
                .text_color(theme::fg_muted())
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
                .aria_label(SharedString::from(t.get("reader.exitConcentration")))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_event, window, cx| leave(window, cx))
                .child(SharedString::from(t.get("reader.exitHint"))),
        )
        .into_any_element()
}

/// The small bottom-right circular ring showing the real reading percentage.
fn concentration_ring(percent: u32, t: &Translate) -> AnyElement {
    let data = progress_ring_svg(percent);
    div()
        .id("reader-concentration-progress")
        .absolute()
        .right(px(26.0))
        .bottom(px(22.0))
        .size(px(28.0))
        .aria_label(SharedString::from(format!(
            "{}: {percent} %",
            t.get("library.sort.progress")
        )))
        .child(svg().data(data.as_bytes()).size(px(28.0)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, Modifiers};

    fn pressed(key: &str, key_char: Option<&str>) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers::default(),
                key: key.to_string(),
                key_char: key_char.map(str::to_string),
            },
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn the_reading_area_reserves_the_top_bar_the_bottom_bar_and_the_gutter() {
        // Windowed three columns: the 28 px gutter is always drawn beside the column, with no border
        // around the whole reader. The column fills the inner width.
        let windowed = reading_area(634.0, 844.0, WindowLayout::Columns3, false);
        assert!(!windowed.wide);
        assert!(windowed.show_gutter);
        assert_eq!(windowed.gutter, 28.0);
        // inner 594; column = 594 - 26 gap - 28 gutter.
        assert_eq!(windowed.column_width, 540.0);
        assert_eq!(windowed.column_left, 20.0);
        assert_eq!(windowed.gutter_left, 20.0 + 540.0 + 26.0);
        // The scroller is the screen less the 44 px top bar and the 46 px bottom reader bar.
        assert_eq!(BOTTOM_BAR_HEIGHT, 46.0);
        assert_eq!(windowed.body_height, 844.0 - 44.0 - 46.0);
    }

    #[test]
    fn the_maximized_reader_fills_the_window_with_the_28_px_gutter_beside_it() {
        let wide = reading_area(1200.0, 844.0, WindowLayout::Auto, false);
        assert!(wide.wide && wide.show_gutter);
        assert_eq!(wide.gutter, 28.0);
        assert_eq!(wide.column_width, 1106.0);
        assert_eq!(wide.column_left, 20.0);
        assert_eq!(wide.gutter_left, 20.0 + 1106.0 + 26.0);
        // Maximized keeps the controls in the top bar and draws no bottom bar.
        assert_eq!(wide.body_height, 844.0 - 44.0);
    }

    #[test]
    fn the_bottom_bar_is_drawn_only_in_the_windowed_layout() {
        assert!(bottom_bar_visible(WindowLayout::Columns3, false));
        assert!(!bottom_bar_visible(WindowLayout::Auto, false));
        assert!(!bottom_bar_visible(WindowLayout::Columns3, true));
        assert!(!bottom_bar_visible(WindowLayout::Auto, true));
    }

    #[test]
    fn the_maximized_reader_puts_its_controls_in_the_top_bar_only_when_ready() {
        assert!(top_controls_visible(WindowLayout::Auto, true, false));
        assert!(!top_controls_visible(WindowLayout::Columns3, true, false));
        assert!(!top_controls_visible(WindowLayout::Auto, false, false));
        assert!(!top_controls_visible(WindowLayout::Auto, true, true));
    }

    #[test]
    fn the_zoom_menu_opens_up_from_the_bottom_bar_and_down_from_the_top_bar() {
        assert_eq!(
            zoom_menu_placement(WindowLayout::Columns3),
            ZoomMenuPlacement::Up
        );
        assert_eq!(
            zoom_menu_placement(WindowLayout::Auto),
            ZoomMenuPlacement::Down
        );
    }

    #[test]
    fn the_reader_byline_joins_the_authors_as_before() {
        assert_eq!(
            reader_byline(&["Jorge Luis Borges".to_string()]),
            "Jorge Luis Borges"
        );
        assert_eq!(
            reader_byline(&["Carl Sagan".to_string(), "Ann Druyan".to_string()]),
            "Carl Sagan, Ann Druyan"
        );
        assert_eq!(reader_byline(&[]), "");
    }

    #[test]
    fn a_narrow_window_shrinks_the_column_to_keep_the_gutter_inside_the_padding() {
        let narrow = reading_area(430.0, 844.0, WindowLayout::Columns3, false);
        assert!(narrow.show_gutter);
        assert_eq!(narrow.gutter, 28.0);
        assert_eq!(narrow.column_left, 20.0);
        // inner 390; column = 390 - 26 gap - 28 gutter.
        assert_eq!(narrow.column_width, 336.0);
    }

    #[test]
    fn concentration_removes_both_bars_the_gutter_and_fills_the_inner_width() {
        let concentrating = reading_area(1200.0, 844.0, WindowLayout::Auto, true);
        assert_eq!(concentrating.body_height, 844.0);
        assert_eq!(concentrating.gutter, 0.0);
        assert!(!concentrating.show_gutter);
        // inner 1152 with no gutter to subtract.
        assert_eq!(concentrating.column_width, 1152.0);
        assert_eq!(concentrating.column_left, 24.0);
    }

    #[test]
    fn the_page_scroller_is_clipped_to_the_reading_column_before_the_gutter() {
        let windowed = reading_area(634.0, 844.0, WindowLayout::Columns3, false);
        let wide = reading_area(1200.0, 844.0, WindowLayout::Auto, false);
        for area in [windowed, wide] {
            assert!(area.column_left >= 0.0);
            assert!(
                area.column_left + area.column_width <= area.gutter_left,
                "the reading column must end before the gutter starts"
            );
            // A page wider than the column stays centred and is clipped by the column, never in the
            // gutter.
            let overwide = stack_left_in_column(area.column_width, area.column_width + 120.0);
            assert_eq!(overwide, -60.0);
        }
        // A narrow page remains centred in the column.
        assert_eq!(stack_left_in_column(540.0, 400.0), 70.0);
    }

    #[test]
    fn the_gutter_sits_a_gap_beside_a_narrow_sheet_and_clamps_to_the_column() {
        let wide = reading_area(1200.0, 844.0, WindowLayout::Auto, false);
        let narrow_sheet = 600.0;
        let sheet_left = wide.column_left + stack_left_in_column(wide.column_width, narrow_sheet);
        assert_eq!(
            gutter_left_for(wide, narrow_sheet),
            sheet_left + narrow_sheet + GUTTER_GAP,
            "a sheet narrower than the column keeps the gutter beside its right edge"
        );
        assert_eq!(
            gutter_left_for(wide, wide.column_width),
            wide.gutter_left,
            "fit-width keeps the gutter at the column's edge"
        );
        assert_eq!(
            gutter_left_for(wide, wide.column_width + 120.0),
            wide.gutter_left,
            "an overwide sheet clamps the gutter to the column's edge"
        );
        let windowed = reading_area(634.0, 844.0, WindowLayout::Columns3, false);
        let tiny = 180.0;
        let tiny_left = windowed.column_left + stack_left_in_column(windowed.column_width, tiny);
        assert_eq!(
            gutter_left_for(windowed, tiny),
            tiny_left + tiny + GUTTER_GAP
        );
        assert!(gutter_left_for(windowed, tiny) < windowed.gutter_left);
    }

    #[test]
    fn the_concentration_exit_hint_is_localized_in_both_catalogues() {
        assert_eq!(
            mirk_i18n::Locale::Es.translate().get("reader.exitHint"),
            "Esc para salir"
        );
        assert_eq!(
            mirk_i18n::Locale::En.translate().get("reader.exitHint"),
            "Esc to exit"
        );
    }

    #[test]
    fn the_concentration_ring_follows_the_real_percentage() {
        let (_, total) = progress_ring_dashes(0);
        assert!((total - 2.0 * std::f64::consts::PI * 12.0).abs() < 0.001);
        assert_eq!(progress_ring_dashes(0).0, 0.0);
        assert!((progress_ring_dashes(50).0 - total / 2.0).abs() < 0.001);
        assert!((progress_ring_dashes(100).0 - total).abs() < 0.001);
        assert!((progress_ring_dashes(250).0 - total).abs() < 0.001);
        let svg = progress_ring_svg(36);
        assert!(svg.contains("stroke-dasharray"), "{svg}");
        assert!(svg.contains("#c47aa8"), "{svg}");
    }

    #[test]
    fn the_bottom_bar_page_field_reads_current_over_total() {
        assert_eq!(
            page_field_parts(63, Some(174)),
            ("63".to_string(), Some("/ 174".to_string()))
        );
        assert_eq!(page_field_text(63, Some(174)), "63 / 174");
        assert_eq!(page_field_text(7, None), "7");
        let es = mirk_i18n::Locale::Es.translate();
        assert_eq!(
            page_field_aria_label(63, Some(174), &es),
            "Ir a la página: 63 / 174"
        );
    }

    #[test]
    fn the_bottom_bar_keeps_the_page_field_zoom_and_concentration_labels() {
        let es = mirk_i18n::Locale::Es.translate();
        let en = mirk_i18n::Locale::En.translate();
        assert_eq!(es.get("reader.jump"), "Ir a la página");
        assert_eq!(es.get("reader.zoom"), "Nivel de zoom");
        assert_eq!(es.get("reader.concentration"), "Concentración");
        assert_eq!(en.get("reader.zoom"), "Zoom level");
        assert_eq!(
            zoom_control_aria_label(&zoom_label(Some(100.0), ReaderFit::Auto, &en), &en),
            "Zoom level: 100 %"
        );
        assert_eq!(parse_jump("12", Some(20)), Some(11));
        assert_eq!(zoom_options().len(), FITS.len() + LADDER.len());
    }

    #[test]
    fn the_zoom_control_states_the_localized_accessible_name() {
        let en = mirk_i18n::Locale::En.translate();
        let es = mirk_i18n::Locale::Es.translate();
        assert_eq!(
            zoom_control_aria_label("Fit page", &en),
            "Zoom level: Fit page"
        );
        assert_eq!(
            zoom_control_aria_label("100 %", &es),
            "Nivel de zoom: 100 %"
        );
        assert_eq!(
            zoom_control_aria_label(&zoom_label(None, ReaderFit::Page, &es), &es),
            "Nivel de zoom: Ajustar a la página"
        );
    }

    #[test]
    fn the_reader_option_tooltips_name_each_localized_control() {
        let es = mirk_i18n::Locale::Es.translate();
        let en = mirk_i18n::Locale::En.translate();
        assert_eq!(page_field_tooltip_label(&es).to_string(), "Ir a la página");
        assert_eq!(page_field_tooltip_label(&en).to_string(), "Go to the page");
        assert_eq!(
            concentration_tooltip_label(&es).to_string(),
            "Concentración"
        );
        assert_eq!(
            concentration_tooltip_label(&en).to_string(),
            "Concentration"
        );
        let source = include_str!("reader.rs");
        let page_field = source
            .split("fn page_field(")
            .nth(1)
            .and_then(|rest| rest.split("fn zoom_control(").next())
            .expect("page_field");
        assert_eq!(
            page_field
                .matches(".tooltip(control_tooltip(page_tooltip))")
                .count(),
            2,
            "the page field carries its tooltip in both display and asking modes"
        );
        let zoom = source
            .split("fn zoom_control(")
            .nth(1)
            .and_then(|rest| rest.split("fn concentration_control(").next())
            .expect("zoom_control");
        assert!(zoom.contains(".aria_label(zoom_tip.clone())"));
        assert!(zoom.contains(".tooltip(control_tooltip(zoom_tip))"));
        let concentrate = source
            .split("fn concentration_control(")
            .nth(1)
            .and_then(|rest| rest.split("/// The circular progress ring").next())
            .expect("concentration_control");
        assert!(concentrate.contains(".aria_label(concentrate_label.clone())"));
        assert!(concentrate.contains(".tooltip(control_tooltip(concentrate_label))"));
    }

    #[test]
    fn a_fitted_page_stays_wholly_inside_the_viewport() {
        let sizes: Vec<Option<PageSize>> = (0..4)
            .map(|_| {
                Some(PageSize {
                    width: 210.0,
                    height: 297.0,
                })
            })
            .collect();
        let width = 600.0;
        let height = 800.0;
        let scale = fit_scale(FitRule::Page, &sizes, width, height, PAGE_STACK_PADDING)
            .expect("a page fits");
        let layout = page_layout(
            &sizes,
            LayoutOptions::new(scale).with_padding(PAGE_STACK_PADDING),
        )
        .expect("the pages lay out");
        for box_ in &layout.boxes {
            let offset =
                fit_page_scroll_offset(&layout, box_.page, height).expect("the page exists");
            let top = box_.top - offset;
            let bottom = box_.top + box_.height - offset;
            assert!(top >= -0.001, "page {} starts at {top}", box_.page);
            assert!(
                bottom <= height + 0.001,
                "page {} ends at {bottom}",
                box_.page
            );
            assert!(
                offset >= 0.0 && offset <= (layout.height - height).max(0.0) + 0.001,
                "page {} offset {offset} inside the stack",
                box_.page
            );
        }
        // The first page starts at the stack's own top: zero offset is its padded placement.
        assert_eq!(fit_page_scroll_offset(&layout, 1, height), Some(0.0));
        // A middle page leaves the padding above its sheet, so the page fits without a cut.
        let middle = fit_page_scroll_offset(&layout, 2, height).expect("page 2 exists");
        let second = &layout.boxes[1];
        assert!((second.top - middle - PAGE_STACK_PADDING).abs() < 0.001);
        assert!(fit_page_scroll_offset(&layout, 99, height).is_none());
    }

    #[test]
    fn a_page_fit_never_shows_the_next_page_below_the_sheet() {
        let sizes: Vec<Option<PageSize>> = (0..2)
            .map(|_| {
                Some(PageSize {
                    width: 596.0,
                    height: 842.0,
                })
            })
            .collect();
        let height = 800.0;
        let scale =
            fit_scale(FitRule::Page, &sizes, 900.0, height, PAGE_FIT_PADDING).expect("a page fits");
        let layout = page_layout(
            &sizes,
            LayoutOptions::new(scale).with_padding(PAGE_STACK_PADDING),
        )
        .expect("the pages lay out");
        let second = &layout.boxes[1];
        assert!(
            second.top >= height - 0.001,
            "page 2 starts at {} which is above the viewport {height}",
            second.top
        );
    }

    #[test]
    fn only_the_page_fit_takes_manual_scrolling_away_from_the_container() {
        assert!(!manual_scroll_allowed(Some(FitRule::Page)));
        assert!(manual_scroll_allowed(Some(FitRule::Width)));
        assert!(manual_scroll_allowed(None));
    }

    #[test]
    fn the_fit_rules_resolve_auto_against_the_window_mode() {
        assert_eq!(
            resolved_fit_rule(ReaderFit::Auto, WindowLayout::Columns3),
            FitRule::Page
        );
        assert_eq!(
            resolved_fit_rule(ReaderFit::Auto, WindowLayout::Auto),
            FitRule::Width
        );
        assert_eq!(
            resolved_fit_rule(ReaderFit::Page, WindowLayout::Auto),
            FitRule::Page
        );
        assert_eq!(
            resolved_fit_rule(ReaderFit::Width, WindowLayout::Columns3),
            FitRule::Width
        );
    }

    #[test]
    fn the_read_percentage_rounds_like_the_screen_did() {
        assert_eq!(percent_read(0, Some(4)), Some(25));
        assert_eq!(percent_read(1, Some(3)), Some(67));
        assert_eq!(percent_read(32, Some(33)), Some(100));
        assert_eq!(percent_read(9, Some(3)), Some(100));
        assert_eq!(percent_read(2, Some(0)), None);
        assert_eq!(percent_read(2, None), None);
    }

    #[test]
    fn the_typed_page_is_one_based_and_clamped_into_the_document() {
        assert_eq!(parse_jump("3", Some(10)), Some(2));
        assert_eq!(parse_jump(" 03 ", Some(10)), Some(2));
        assert_eq!(parse_jump("0", Some(10)), Some(0));
        assert_eq!(parse_jump("-4", Some(10)), Some(0));
        assert_eq!(parse_jump("99", Some(10)), Some(9));
        assert_eq!(parse_jump("12x", Some(10)), Some(9));
        assert_eq!(parse_jump("7", None), Some(6));
        assert_eq!(parse_jump("", None), None);
        assert_eq!(parse_jump("abc", Some(10)), None);
    }

    #[test]
    fn the_page_field_takes_digits_commits_and_dismisses() {
        let mut typed = String::new();
        let mut edit = FieldState::digits();
        assert_eq!(
            apply_jump_key(&mut typed, &mut edit, &FieldKey::Insert("12a".to_string())),
            JumpKey::Changed
        );
        assert_eq!(typed, "12");
        assert_eq!(
            apply_jump_key(&mut typed, &mut edit, &FieldKey::Insert("x".to_string())),
            JumpKey::Ignored
        );
        assert_eq!(
            apply_jump_key(&mut typed, &mut edit, &FieldKey::Enter),
            JumpKey::Submit
        );
        assert_eq!(
            apply_jump_key(&mut typed, &mut edit, &FieldKey::Escape),
            JumpKey::Close
        );
        assert_eq!(
            apply_jump_key(&mut typed, &mut edit, &FieldKey::Backspace),
            JumpKey::Changed
        );
        assert_eq!(typed, "1");
        assert_eq!(
            apply_jump_key(&mut typed, &mut edit, &FieldKey::Up),
            JumpKey::Ignored
        );
        assert_eq!(
            apply_jump_key(&mut typed, &mut edit, &FieldKey::Backspace),
            JumpKey::Changed
        );
        assert_eq!(
            apply_jump_key(&mut typed, &mut edit, &FieldKey::Backspace),
            JumpKey::Ignored
        );
    }

    #[test]
    fn the_zoom_menu_lists_the_fit_rules_then_the_percentages() {
        let options = zoom_options();
        assert_eq!(
            options,
            vec![
                ZoomOption::Fit(ReaderFit::Page),
                ZoomOption::Fit(ReaderFit::Width),
                ZoomOption::Fit(ReaderFit::Auto),
                ZoomOption::Percent(50.0),
                ZoomOption::Percent(70.0),
                ZoomOption::Percent(85.0),
                ZoomOption::Percent(100.0),
                ZoomOption::Percent(125.0),
                ZoomOption::Percent(150.0),
                ZoomOption::Percent(175.0),
                ZoomOption::Percent(200.0),
                ZoomOption::Percent(300.0),
                ZoomOption::Percent(400.0),
            ]
        );
        // The divider above the percentages takes one row of the menu's box.
        assert_eq!(zoom_row(0), 0);
        assert_eq!(zoom_row(2), 2);
        assert_eq!(zoom_row(3), 4);
        assert_eq!(zoom_row(12), 13);
    }

    #[test]
    fn the_zoom_button_names_the_rule_or_the_percentage() {
        let t = mirk_i18n::Locale::En.translate();
        assert_eq!(zoom_label(None, ReaderFit::Page, &t), "Fit page");
        assert_eq!(zoom_label(None, ReaderFit::Width, &t), "Fit width");
        assert_eq!(zoom_label(None, ReaderFit::Auto, &t), "Automatic");
        assert_eq!(zoom_label(Some(150.0), ReaderFit::Auto, &t), "150 %");
        assert_eq!(zoom_label(Some(85.5), ReaderFit::Auto, &t), "85.5 %");
        let es = mirk_i18n::Locale::Es.translate();
        assert_eq!(
            zoom_label(None, ReaderFit::Page, &es),
            "Ajustar a la página"
        );
    }

    #[test]
    fn the_position_line_names_the_visible_pages() {
        assert_eq!(position_label(&[4], 10), "Page 4 of 10");
        assert_eq!(position_label(&[4, 5], 10), "Pages 4–5 of 10");
        assert_eq!(position_label(&[], 10), "No pages");
    }

    #[test]
    fn a_page_states_failure_before_drawing_or_waiting() {
        let snapshot = PageRenderSnapshot {
            scale: 1.0,
            window: vec![1, 2, 3, 4],
            drawn: vec![1],
            drawing: vec![2],
            failed: vec![mirk_ui_model::reader_pages::FailedPage {
                page: 3,
                reason: "broken".to_string(),
            }],
        };
        assert_eq!(page_condition(&snapshot, 1), PageCondition::Drawn);
        assert_eq!(page_condition(&snapshot, 2), PageCondition::Drawing);
        assert_eq!(
            page_condition(&snapshot, 3),
            PageCondition::Failed("broken")
        );
        assert_eq!(page_condition(&snapshot, 4), PageCondition::Waiting);
    }

    #[test]
    fn reads_the_keys_the_reader_answers_and_ignores_chords() {
        assert_eq!(
            reader_key(&pressed("escape", None)),
            Some(ReaderKey::Escape)
        );
        assert_eq!(
            reader_key(&pressed("pagedown", None)),
            Some(ReaderKey::PageDown)
        );
        assert_eq!(
            reader_key(&pressed("pageup", None)),
            Some(ReaderKey::PageUp)
        );
        assert_eq!(
            reader_key(&pressed("down", None)),
            Some(ReaderKey::ArrowDown)
        );
        assert_eq!(reader_key(&pressed("up", None)), Some(ReaderKey::ArrowUp));
        assert_eq!(reader_key(&pressed("home", None)), Some(ReaderKey::Home));
        assert_eq!(reader_key(&pressed("end", None)), Some(ReaderKey::End));
        assert_eq!(
            reader_key(&pressed("f11", None)),
            Some(ReaderKey::ToggleConcentration)
        );
        let mut function = pressed("f11", None);
        function.keystroke.modifiers.function = true;
        assert_eq!(reader_key(&function), Some(ReaderKey::ToggleConcentration));
        assert_eq!(reader_key(&pressed("a", Some("a"))), None);
        let mut chord = pressed("down", None);
        chord.keystroke.modifiers.platform = true;
        assert_eq!(reader_key(&chord), None);
        let mut f11_chord = pressed("f11", None);
        f11_chord.keystroke.modifiers.control = true;
        assert_eq!(reader_key(&f11_chord), None);
    }

    #[test]
    fn a_page_turn_stays_inside_the_document() {
        assert_eq!(page_turn_target(1, 1, 3), Some(2));
        assert_eq!(page_turn_target(3, 1, 3), Some(3));
        assert_eq!(page_turn_target(1, -1, 3), Some(1));
        assert_eq!(page_turn_target(2, -1, 3), Some(1));
        assert_eq!(page_turn_target(1, 1, 0), None);
    }

    #[test]
    fn a_page_bitmap_becomes_a_bgra_texture_without_an_encode_round_trip() {
        let pixels = texture_from_pixels(PagePixels {
            width: 2,
            height: 1,
            bgra: vec![1, 2, 3, 255, 4, 5, 6, 255],
        })
        .expect("a 2x1 buffer is an image");
        assert_eq!(
            pixels.size(0),
            gpui::size(gpui::DevicePixels(2), gpui::DevicePixels(1))
        );
        assert_eq!(
            pixels.as_bytes(0),
            Some([1u8, 2, 3, 255, 4, 5, 6, 255].as_slice())
        );
        assert!(texture_from_pixels(PagePixels {
            width: 0,
            height: 1,
            bgra: Vec::new(),
        })
        .is_none());
        assert!(texture_from_pixels(PagePixels {
            width: 2,
            height: 2,
            bgra: vec![0; 8],
        })
        .is_none());
    }

    /// A scratch directory under the system temp that removes itself, so the test leaves nothing behind.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "mirk-ui-{name}-{}-{}",
                std::process::id(),
                NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).expect("create the scratch directory");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A two-page PDF whose first page is 300×400 points and solid blue, built here so the test needs no
    /// committed fixture.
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
        assemble_pdf(&objects)
    }

    /// A flat PDF of `page_count` identical 300 × 400 pages, so a test can exercise a long work
    /// without a committed fixture.
    fn page_count_pdf(page_count: u32) -> Vec<u8> {
        let content: &[u8] = b"q Q";
        let content_id = 3 + page_count;
        let kids = (0..page_count)
            .map(|index| format!("{} 0 R", 3 + index))
            .collect::<Vec<_>>()
            .join(" ");
        let mut objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes(),
        ];
        for _ in 0..page_count {
            objects.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents {content_id} 0 R >>"
                )
                .into_bytes(),
            );
        }
        objects.push(
            [
                format!("<< /Length {} >>\nstream\n", content.len()).as_bytes(),
                content,
                b"\nendstream",
            ]
            .concat(),
        );
        assemble_pdf(&objects)
    }

    /// The one writer for the minimal PDFs tests build: objects, their xref and the trailer.
    fn assemble_pdf(objects: &[Vec<u8>]) -> Vec<u8> {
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
        for offset in offsets {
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

    #[test]
    fn reads_geometry_and_renders_a_page_of_a_real_pdf_through_pdfium() {
        let scratch = Scratch::new("pdfium");
        let document = scratch.0.join("two-pages.pdf");
        std::fs::write(&document, two_page_pdf()).expect("write the fixture");

        let geometry = geometry_on_worker(&document).expect("the fixture's geometry");
        assert_eq!(geometry.pages.len(), 2);
        assert!((geometry.pages[0].width - 300.0).abs() < 0.5);
        assert!((geometry.pages[0].height - 400.0).abs() < 0.5);
        assert!((geometry.pages[1].width - 500.0).abs() < 0.5);
        assert!((geometry.pages[1].height - 200.0).abs() < 0.5);

        let pixels = render_page_on_worker(&document, 1, 150).expect("page one renders");
        // A Width target keeps the page's aspect ratio: 150 px wide, 200 tall.
        assert_eq!(pixels.width, 150);
        assert!(
            pixels.height == 200 || pixels.height == 199,
            "height {}",
            pixels.height
        );
        assert_eq!(
            pixels.bgra.len(),
            pixels.width as usize * pixels.height as usize * 4
        );
        // Page one is solid blue (0 0 1 rg): BGRA has blue first, then green and red at zero.
        let index =
            (pixels.height as usize / 2 * pixels.width as usize + pixels.width as usize / 2) * 4;
        assert!(
            pixels.bgra[index] > 200,
            "blue channel {}",
            pixels.bgra[index]
        );
        assert_eq!(pixels.bgra[index + 1], 0);
        assert_eq!(pixels.bgra[index + 2], 0);
        assert_eq!(pixels.bgra[index + 3], 255);

        let texture = texture_from_pixels(pixels).expect("the render becomes a texture");
        assert_eq!(
            texture.size(0),
            gpui::size(
                gpui::DevicePixels(150),
                gpui::DevicePixels(texture.size(0).height.0)
            )
        );
    }

    #[test]
    fn reading_time_on_worker_falls_back_to_the_floor_for_a_page_without_text() {
        let scratch = Scratch::new("reading-time");
        let document = scratch.0.join("two-pages.pdf");
        std::fs::write(&document, two_page_pdf()).expect("write the fixture");

        assert_eq!(
            reading_time_on_worker(&document, 0),
            mirk_scan::MIN_PAGE_READING_MS
        );
        let missing = scratch.0.join("missing.pdf");
        assert_eq!(
            reading_time_on_worker(&missing, 0),
            mirk_scan::MIN_PAGE_READING_MS,
            "a missing document never drops the visit's floor"
        );
    }

    #[test]
    fn a_saved_resume_page_beyond_the_document_is_clamped_to_the_last_page() {
        assert_eq!(clamped_resume_page(40, 3), 2);
        assert_eq!(clamped_resume_page(2, 3), 2);
        assert_eq!(clamped_resume_page(0, 3), 0);
        assert_eq!(
            clamped_resume_page(9, 0),
            0,
            "zero-page geometry clamps safely instead of underflowing"
        );
    }

    /// A document wired to the real model session and the GPUI host, with no window in the way.
    fn test_document(sizes: Vec<(f64, f64)>, scale: f64, ratio: f64) -> Document {
        let generation = 41;
        let model_sizes: Vec<PageSize> = sizes
            .iter()
            .map(|&(width, height)| PageSize { width, height })
            .collect();
        let host = Rc::new(RefCell::new(HostState::new(
            generation,
            sizes.len() as u32,
            model_sizes.clone(),
        )));
        let session = PageSession::new(
            GpuiHost {
                shared: host.clone(),
            },
            Rc::new(PageOwnership::new()),
            PageSessionOptions::new(generation, ratio),
        )
        .expect("a test session");
        Document {
            host,
            session,
            sizes: model_sizes.into_iter().map(Some).collect(),
            scale,
            fit_rule: None,
            fitted_for: None,
            snapshot: PageRenderSnapshot {
                scale,
                window: Vec::new(),
                drawn: Vec::new(),
                drawing: Vec::new(),
                failed: Vec::new(),
            },
            layout: None,
            plan: None,
            boxes: Vec::new(),
            scroller: ScrollHandle::new(),
            scroll_top: 0.0,
            viewport_width: 600.0,
            viewport_height: 800.0,
            resumed: true,
            last_turn: None,
            reported: None,
            sizes_dirty: false,
        }
    }

    fn one_pixel() -> Result<PagePixels, String> {
        Ok(PagePixels {
            width: 1,
            height: 1,
            bgra: vec![0, 0, 0, 255],
        })
    }

    #[test]
    fn a_page_draw_runs_through_the_model_and_evicts_its_texture_when_it_leaves_the_window() {
        let mut doc = test_document(vec![(300.0, 400.0), (300.0, 400.0)], 1.0, 1.0);
        doc.host.borrow_mut().ensure_canvases(&[1]);
        doc.session.set_view(&[1], 1.0).expect("apply the window");
        let mut requests = doc.drain();
        assert_eq!(
            requests.len(),
            1,
            "one page in the window, one draw requested"
        );
        let request = requests.remove(0);
        assert_eq!(request.page, 1);
        // Either acquisition answers the page's own size or the draw waits; the answer is already
        // queued, so the drain produced the render with the canvas buffer's width.
        assert_eq!(request.width, 300);
        assert!(!doc.host.borrow().is_cancelled(request.render_id));

        let more = doc.settle_render(request.render_id, request.canvas, one_pixel());
        assert!(more.is_empty());
        assert!(
            doc.snapshot.drawn.contains(&1),
            "the model marks the page drawn"
        );
        assert!(
            doc.image(1).is_some(),
            "the canvas holds the page's texture"
        );

        // The window moves on: the model releases the drawn canvas, which clears its texture, and the
        // slot leaves with the page.
        doc.host.borrow_mut().ensure_canvases(&[2]);
        doc.session.set_view(&[2], 1.0).expect("move the window");
        let requests = doc.drain();
        doc.snapshot = doc.session.snapshot();
        doc.host.borrow_mut().retain_pages(&[2]);
        assert_eq!(
            requests.len(),
            1,
            "the newly visible page asks for its draw"
        );
        assert_eq!(requests[0].page, 2);
        assert!(doc.image(1).is_none(), "eviction frees the page's texture");
        assert!(!doc.host.borrow().canvases.contains_key(&1));
    }

    #[test]
    fn a_render_cancelled_before_it_finishes_settles_without_keeping_a_texture() {
        let mut doc = test_document(vec![(300.0, 400.0), (300.0, 400.0)], 1.0, 1.0);
        doc.host.borrow_mut().ensure_canvases(&[1, 2]);
        doc.session.set_view(&[1], 1.0).expect("apply the window");
        let requests = doc.drain();
        assert_eq!(requests.len(), 1);
        let first = requests[0];

        // The window changes while the first render is still running: the model cancels it.
        doc.session.set_view(&[2], 1.0).expect("move the window");
        let next = doc.drain();
        assert!(
            next.iter().any(|request| request.page == 2),
            "the new window starts its own draw"
        );
        assert!(doc.host.borrow().is_cancelled(first.render_id));

        // The cancelled worker's answer arrives late: it is reported as cancelled, no texture is kept
        // and the model releases the draw.
        doc.settle_render(first.render_id, first.canvas, one_pixel());
        assert!(doc.image(1).is_none());
        assert!(!doc.snapshot.drawn.contains(&1));
    }

    #[test]
    fn a_missing_document_is_a_catalogue_failure_not_a_panic() {
        let scratch = Scratch::new("missing");
        let missing = scratch.0.join("absent.pdf");
        let failure = geometry_on_worker(&missing).expect_err("a missing document has no geometry");
        assert!(!failure.reason.is_empty());
        assert_eq!(failure.reason_code, mirk_scan::reason::DOCUMENT_MISSING);
    }

    /// A recorder clock the test moves by hand; the bookkeeping keeps the production deadline shape.
    struct FakeClockCore {
        now_ms: u64,
        next_handle: u64,
        pending: Option<(u64, u64)>,
    }

    #[derive(Clone)]
    struct FakeClock {
        base: Instant,
        state: Rc<RefCell<FakeClockCore>>,
    }

    impl FakeClock {
        fn new() -> Self {
            Self {
                base: Instant::now(),
                state: Rc::new(RefCell::new(FakeClockCore {
                    now_ms: 0,
                    next_handle: 0,
                    pending: None,
                })),
            }
        }

        fn advance(&self, ms: u64) {
            self.state.borrow_mut().now_ms += ms;
        }
    }

    impl RecorderClock for FakeClock {
        fn set_timeout(&mut self, ms: u64) -> u64 {
            let mut state = self.state.borrow_mut();
            state.next_handle += 1;
            let handle = state.next_handle;
            state.pending = Some((handle, state.now_ms + ms));
            handle
        }

        fn clear_timeout(&mut self, handle: u64) {
            let mut state = self.state.borrow_mut();
            if state.pending.is_some_and(|(h, _)| h == handle) {
                state.pending = None;
            }
        }
    }

    impl BookkeepingClock for FakeClock {
        fn next_deadline(&self) -> Option<Instant> {
            let state = self.state.borrow();
            state
                .pending
                .map(|(_, at)| self.base + Duration::from_millis(at))
        }

        fn take_due(&mut self) -> bool {
            let mut state = self.state.borrow_mut();
            let due = state.pending.is_some_and(|(_, at)| at <= state.now_ms);
            if due {
                state.pending = None;
            }
            due
        }
    }

    /// A bookkeeping over the fake recorder clock and a movable Unix-millisecond clock.
    fn test_bookkeeping() -> (Bookkeeping, FakeClock, Rc<std::cell::Cell<i64>>) {
        let clock = FakeClock::new();
        let now = Rc::new(std::cell::Cell::new(1_700_000_000_000i64));
        let read = {
            let now = Rc::clone(&now);
            Rc::new(move || now.get()) as Rc<dyn Fn() -> i64>
        };
        let bookkeeping = Bookkeeping::with_clock_and_now(Box::new(clock.clone()), read);
        (bookkeeping, clock, now)
    }

    #[test]
    fn a_reported_page_is_written_only_after_the_quiet_period() {
        let (mut book, clock, _now) = test_bookkeeping();
        book.opened(7, 0);
        book.set_active(true);

        book.page_reported(7, 1);
        assert!(book.take_writes().is_empty());

        clock.advance(1199);
        book.timeout_elapsed();
        assert!(book.take_writes().is_empty());

        clock.advance(1);
        book.timeout_elapsed();
        assert_eq!(
            book.take_writes(),
            vec![BookkeepingWrite::Page { id: 7, page: 1 }]
        );
        assert!(book.next_deadline().is_none());
    }

    #[test]
    fn closing_flushes_the_pending_page_and_writes_the_session_once() {
        let (mut book, clock, now) = test_bookkeeping();
        let start = now.get();
        book.opened(7, 0);
        book.set_active(true);
        now.set(start + 2000);

        book.page_reported(7, 1);
        clock.advance(1000);
        book.closed(
            7,
            1,
            ReaderZoom::Fit {
                rule: ReaderFit::Page,
            },
        );

        let writes = book.take_writes();
        assert_eq!(
            writes.first(),
            Some(&BookkeepingWrite::Page { id: 7, page: 1 })
        );
        let facts = match writes.get(1) {
            Some(BookkeepingWrite::Session { id, facts }) => {
                assert_eq!(*id, 7);
                facts.clone()
            }
            other => panic!("expected a session write second, got {other:?}"),
        };
        assert_eq!(facts.started_at, start / 1000);
        assert_eq!(facts.ended_at, (start + 2000) / 1000);
        assert_eq!(facts.active_ms, 2000);
        assert_eq!(
            facts
                .visits
                .iter()
                .map(|visit| visit.page)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert!(book.take_writes().is_empty());
    }

    #[test]
    fn reporting_the_page_already_on_screen_writes_nothing() {
        let (mut book, clock, _now) = test_bookkeeping();
        book.opened(7, 4);
        book.set_active(true);

        book.page_reported(7, 4);
        assert!(book.next_deadline().is_none());
        clock.advance(5000);
        book.timeout_elapsed();
        assert!(book.take_writes().is_empty());

        book.page_reported(7, 5);
        clock.advance(1200);
        book.timeout_elapsed();
        assert_eq!(
            book.take_writes(),
            vec![BookkeepingWrite::Page { id: 7, page: 5 }]
        );

        book.page_reported(7, 5);
        clock.advance(1200);
        book.timeout_elapsed();
        assert!(book.take_writes().is_empty());
    }

    #[test]
    fn a_current_page_requests_its_required_time_once_and_attaches_only_to_its_own_visit() {
        let (mut book, _clock, now) = test_bookkeeping();
        let start = now.get();
        book.opened(7, 0);
        book.set_active(true);
        assert_eq!(book.take_required_requests(), vec![0]);
        assert!(
            book.take_required_requests().is_empty(),
            "a page is requested once, not on every frame"
        );

        now.set(start + 2_000);
        book.page_reported(7, 1);
        assert_eq!(book.take_required_requests(), vec![1]);

        // The answer for page 0 arrives after the reader left it: its visit keeps `None`, while the
        // answer is cached for a later visit to page 0.
        book.set_required_ms(0, 4_200);
        book.set_required_ms(1, 6_000);
        now.set(start + 4_000);
        book.page_reported(7, 0);
        assert!(
            book.take_required_requests().is_empty(),
            "a cached page needs no second worker request"
        );
        now.set(start + 6_000);
        book.closed(
            7,
            0,
            ReaderZoom::Fit {
                rule: ReaderFit::Page,
            },
        );

        let facts = book
            .take_writes()
            .into_iter()
            .find_map(|write| match write {
                BookkeepingWrite::Session { facts, .. } => Some(facts),
                _ => None,
            })
            .expect("the session facts");
        assert_eq!(
            facts
                .visits
                .iter()
                .map(|visit| visit.required_ms)
                .collect::<Vec<_>>(),
            vec![None, Some(6_000), Some(4_200)]
        );
    }

    #[test]
    fn the_session_counts_only_while_the_window_is_visible_and_focused() {
        let (mut book, _clock, now) = test_bookkeeping();
        let start = now.get();
        book.opened(7, 0);
        book.set_active(true);
        now.set(start + 10_000);

        book.set_active(false);
        now.set(start + 70_000);
        book.set_active(true);
        now.set(start + 75_000);
        book.closed(
            7,
            0,
            ReaderZoom::Fit {
                rule: ReaderFit::Page,
            },
        );

        let facts = book
            .take_writes()
            .into_iter()
            .find_map(|write| match write {
                BookkeepingWrite::Session { facts, .. } => Some(facts),
                _ => None,
            })
            .expect("the session facts");
        assert_eq!(facts.active_ms, 15_000);
        assert_eq!(facts.visits[0].visible_ms, 15_000);
    }

    #[test]
    fn a_chosen_zoom_is_written_when_chosen_and_again_on_close() {
        let (mut book, _clock, _now) = test_bookkeeping();
        book.opened(7, 2);
        book.set_active(true);
        let chosen = ReaderZoom::Percent { value: 150.0 };

        book.zoom_chosen(7, 2, chosen);
        assert_eq!(
            book.take_writes(),
            vec![BookkeepingWrite::Zoom {
                id: 7,
                page: 2,
                zoom: chosen,
            }]
        );

        book.closed(7, 3, chosen);
        let writes = book.take_writes();
        assert_eq!(
            writes.first(),
            Some(&BookkeepingWrite::Zoom {
                id: 7,
                page: 3,
                zoom: chosen,
            })
        );

        let (mut untouched, _clock, _now) = test_bookkeeping();
        untouched.opened(7, 2);
        untouched.closed(7, 2, ReaderZoom::Percent { value: 100.0 });
        assert!(
            untouched
                .take_writes()
                .iter()
                .all(|write| !matches!(write, BookkeepingWrite::Zoom { .. })),
            "an untouched zoom is not written back"
        );
    }

    #[test]
    fn the_readers_writes_keep_their_provenance_and_refresh_the_library_rows() {
        let scratch = Scratch::new("bookkeeping-store");
        let pdf = scratch.0.join("book.pdf");
        std::fs::write(&pdf, two_page_pdf()).expect("write the fixture");
        let store = Store::open_in_memory().expect("in-memory store");
        let identity = mirk_platform::backends().file_identity;
        commands::scan_path(&store, identity.as_ref(), &scratch.0).expect("scan the folder");
        let id = commands::library_entries(&store)
            .expect("entries")
            .into_iter()
            .next()
            .expect("the scanned document")
            .id;

        let (mut book, clock, now) = test_bookkeeping();
        book.opened(id, 0);
        book.set_active(true);
        now.set(now.get() + 5000);
        book.page_reported(id, 1);
        clock.advance(1200);
        book.timeout_elapsed();
        book.zoom_chosen(id, 1, ReaderZoom::Percent { value: 150.0 });
        book.closed(id, 1, ReaderZoom::Percent { value: 150.0 });
        for write in book.take_writes() {
            apply_bookkeeping_write(&store, write);
        }
        assert_eq!(
            commands::reader_zoom(&store, id).expect("read the zoom"),
            Some("percent:150".to_string())
        );

        let entry = commands::library_entries(&store)
            .expect("entries")
            .into_iter()
            .find(|entry| entry.id == id)
            .expect("the document row");
        let progress = entry.progress.expect("progress recorded");
        assert_eq!(progress.page, 1);
        assert_eq!(progress.source, "native");
        assert_eq!(progress.confidence, "exact");
        assert!(progress.read_at.is_some());

        let mut state = crate::state::AppState::new();
        state.refresh_library(&store);
        let row = state
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .expect("the refreshed row");
        let progress = row.progress.as_ref().expect("progress on the row");
        assert_eq!(progress.page, 1);
        assert_eq!(progress.source, "native");
        assert_eq!(progress.confidence, "exact");

        let sessions = store
            .reading_sessions_for_document(id)
            .expect("read the sessions");
        assert_eq!(sessions.len(), 1);
    }

    #[test]
    fn finishing_a_33_page_work_records_the_last_page_and_its_card_reads_100_percent() {
        let scratch = Scratch::new("finished-33");
        let pdf = scratch.0.join("33-pages.pdf");
        std::fs::write(&pdf, page_count_pdf(33)).expect("write the fixture");
        let store = Store::open_in_memory().expect("in-memory store");
        let identity = mirk_platform::backends().file_identity;
        commands::scan_path(&store, identity.as_ref(), &scratch.0).expect("scan the folder");
        let id = commands::library_entries(&store)
            .expect("entries")
            .into_iter()
            .next()
            .expect("the scanned document")
            .id;

        let (mut book, clock, now) = test_bookkeeping();
        book.opened(id, 0);
        book.set_active(true);
        now.set(now.get() + 5000);
        // Zero-based page 32 is page 33 of 33: what the reader reports when it reaches the end.
        book.page_reported(id, 32);
        clock.advance(1200);
        book.timeout_elapsed();
        book.closed(
            id,
            32,
            ReaderZoom::Fit {
                rule: ReaderFit::Auto,
            },
        );
        for write in book.take_writes() {
            apply_bookkeeping_write(&store, write);
        }

        let mut state = crate::state::AppState::new();
        state.refresh_library(&store);
        let row = state
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .expect("the refreshed row");
        assert_eq!(row.progress.as_ref().expect("progress recorded").page, 32);
        let card = mirk_library_model::library::describe_progress_view(
            row,
            &mirk_i18n::Locale::Es.translate(),
        );
        assert_eq!(card.fraction, 1.0);
        assert!(card.complete);
        assert_eq!(card.marker, "100 %");
    }
}
