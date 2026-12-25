//! Historial: the year heatmap calendar, the selected day's week strip and its day log (S1–S9).
//!
//! The screen is a projection of `mirk_ui_model::history`: it reads the current local year's facts
//! when the screen opens, paints the Monday-first year grid, and lets a click select a day whose
//! week and entries fill the panel below (windowed) or beside it (maximized). Nothing here writes to
//! the store; re-entering the screen takes a fresh snapshot.

use gpui::{div, img, prelude::*, px, svg, AnyElement, ObjectFit, SharedString};
use mirk_app::commands;
use mirk_i18n::Translate;
use mirk_library_model::library::{display_title, LibraryEntry};
use mirk_store::Store;
use mirk_ui_model::history::{
    build_history, fetch_window_secs, format_day_stat, format_day_tooltip, format_empty_day_line,
    format_entry_meta, format_week_aria, format_week_heading, format_weekday_date, month_columns,
    month_short, week_dates, weekday_short, DayCell, DayEntry, DayEntryKind, History, LocalDate,
    LocalZone, SystemZone,
};
use mirk_ui_model::window::{screen_padding, WindowLayout};

use crate::actions::ValueAction;
use crate::covers::CoverCache;
use crate::theme;

const THUMB_CUT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9" width="9" height="9"><path d="M0 0H9V9Z" fill="currentColor"/></svg>"##;

/// The year's snapshot taken when the screen opened, plus the reader's selected day.
pub struct HistoryState {
    pub snapshot: Option<HistorySnapshot>,
    pub selected: LocalDate,
    pub error: Option<String>,
}

/// What one opening of Historial read: the local "today" and the aggregated year.
pub struct HistorySnapshot {
    pub today: LocalDate,
    pub history: History,
}

impl HistoryState {
    pub fn new() -> Self {
        Self {
            snapshot: None,
            selected: LocalDate {
                year: 1970,
                month: 1,
                day: 1,
            },
            error: None,
        }
    }

    /// Takes a fresh snapshot of the current local year (S7) and selects today.
    pub fn open(&mut self, store: Option<&Store>, now_secs: i64) {
        let zone = SystemZone;
        let today = zone.local_date(now_secs);
        let year = today.year;
        let (from_secs, to_secs) = fetch_window_secs(year);
        let (visits, reads, error) = match store {
            Some(store) => match commands::page_visits_between(store, from_secs, to_secs) {
                Ok(visits) => match commands::external_reads_between(store, from_secs, to_secs) {
                    Ok(reads) => (visits, reads, None),
                    Err(error) => {
                        eprintln!("the external readings could not be read: {error}");
                        (Vec::new(), Vec::new(), Some(error.to_string()))
                    }
                },
                Err(error) => {
                    eprintln!("the page visits could not be read: {error}");
                    (Vec::new(), Vec::new(), Some(error.to_string()))
                }
            },
            None => (
                Vec::new(),
                Vec::new(),
                Some("the store is not open".to_string()),
            ),
        };
        let history = build_history(year, today, &visits, &reads, &zone);
        self.snapshot = Some(HistorySnapshot { today, history });
        self.selected = today;
        self.error = error;
    }

    /// Selects one day for the week strip and day log.
    pub fn select(&mut self, date: LocalDate) {
        self.selected = date;
    }
}

impl Default for HistoryState {
    fn default() -> Self {
        Self::new()
    }
}

/// What Historial's controls do in the shell.
pub struct HistoryActions {
    pub select_day: ValueAction<LocalDate>,
}

/// The shell state Historial draws from for a frame.
pub struct HistoryView<'a> {
    pub state: &'a HistoryState,
    pub entries: &'a [LibraryEntry],
    pub layout: WindowLayout,
    pub window_width: Option<f64>,
    pub t: Translate,
    pub covers: &'a CoverCache,
    pub actions: &'a HistoryActions,
}

/// Share of the content width the reading-week / day-log column takes when maximized.
const DAY_PANEL_SHARE: f32 = 0.28;
const DAY_PANEL_MIN: f32 = 380.0;
const DAY_PANEL_MAX: f32 = 560.0;
/// Space the layout keeps between the year calendar and the day column (S4 fills the rest).
const HISTORY_COLUMN_GAP: f32 = 40.0;

/// Renders Historial for the current snapshot.
pub fn render(view: HistoryView<'_>) -> AnyElement {
    let HistoryView {
        state,
        entries,
        layout,
        window_width,
        t,
        covers,
        actions,
    } = view;
    let root = div()
        .flex()
        .flex_col()
        .w_full()
        .child(heading(t.get("history.heading")));

    if let Some(error) = state.error.as_ref() {
        let message = t.with("history.error", &[("message", error)]);
        return root
            .child(
                div()
                    .mt(px(16.0))
                    .text_size(theme::text_sm())
                    .text_color(theme::danger())
                    .child(SharedString::from(message)),
            )
            .into_any_element();
    }

    let Some(snapshot) = state.snapshot.as_ref() else {
        return root.into_any_element();
    };

    let wide = layout == WindowLayout::Auto;
    let available = calendar_available_width(layout, window_width);
    let panel_width = day_panel_width(history_content_width(layout, window_width));
    let calendar = calendar_section(
        &snapshot.history,
        state.selected,
        wide,
        available,
        &t,
        actions,
    );
    let panel = day_panel(
        &snapshot.history,
        snapshot.today,
        state.selected,
        entries,
        wide,
        covers,
        &t,
        actions,
    );

    if wide {
        root.child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(HISTORY_COLUMN_GAP))
                .mt(px(22.0))
                .w_full()
                .min_w(px(0.0))
                .child(div().flex_1().min_w(px(0.0)).child(calendar))
                .child(
                    div()
                        .flex_none()
                        .w(px(panel_width))
                        .min_w(px(0.0))
                        .child(panel),
                ),
        )
        .into_any_element()
    } else {
        root.child(div().mt(px(16.0)).child(calendar))
            .child(div().mt(px(22.0)).child(panel))
            .into_any_element()
    }
}

fn heading(label: String) -> impl IntoElement {
    div()
        .font_family(theme::FONT_DISPLAY)
        .font_weight(theme::weight_regular())
        .text_size(theme::display())
        .line_height(px(33.0))
        .text_color(theme::fg())
        .child(SharedString::from(label))
}

fn history_content_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let wide = layout == WindowLayout::Auto;
    let base = window_width
        .unwrap_or(if wide { 1440.0 } else { 634.0 })
        .max(0.0) as f32;
    let padding = screen_padding(layout) as f32;
    (base - theme::RAIL_WIDTH - 2.0 * padding).max(0.0)
}

fn day_panel_width(content: f32) -> f32 {
    (content * DAY_PANEL_SHARE).clamp(DAY_PANEL_MIN, DAY_PANEL_MAX)
}

fn calendar_available_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let content = history_content_width(layout, window_width);
    if layout == WindowLayout::Auto {
        (content - day_panel_width(content) - HISTORY_COLUMN_GAP).max(0.0)
    } else {
        content
    }
}

struct CalendarMetrics {
    cell: f32,
    gap: f32,
    label_w: f32,
    col_gap: f32,
    month_font: f32,
    weekday_font: f32,
    month_row_h: f32,
    row_gap: f32,
}

fn calendar_metrics(wide: bool, weeks: usize, available: f32) -> CalendarMetrics {
    // Whole logical pixels on purpose: GPUI rounds a fractional column gap down (1.5 renders as
    // 1 px, which left the 53-column grid 26 px short of its column). Keep cell + gap pitch.
    let gap = if wide { 3.0 } else { 2.0 };
    let label_w = if wide { 26.0 } else { 18.0 };
    let col_gap = 6.0;
    let count = weeks.max(1) as f32;
    let spare = (available - label_w - col_gap - (count - 1.0) * gap).max(0.0);
    // The grid grows to occupy the whole column at every width: maximized beside the day panel,
    // and the narrow layout too (S4 fills the space; only the 3 px floor stops a collapse).
    let cell = (spare / count).max(3.0);
    CalendarMetrics {
        cell,
        gap,
        label_w,
        col_gap,
        month_font: if wide { 11.0 } else { 10.0 },
        weekday_font: if wide { 10.0 } else { 9.0 },
        month_row_h: if wide { 14.0 } else { 12.0 },
        row_gap: if wide { 5.0 } else { 4.0 },
    }
}

fn heat_color(level: u8) -> gpui::Rgba {
    match level {
        1 => theme::heat_1(),
        2 => theme::heat_2(),
        3 => theme::heat_3(),
        _ => theme::heat_4(),
    }
}

fn swatch(level: u8, external: bool, size: f32) -> impl IntoElement {
    let base = div().flex_none().size(px(size)).rounded(px(2.0));
    if external {
        base.bg(theme::surface_1())
            .border_1()
            .border_color(theme::brand_mid())
    } else if level == 0 {
        base.bg(theme::surface_1())
            .border_1()
            .border_color(theme::line())
    } else {
        base.bg(heat_color(level))
    }
}

fn calendar_section(
    history: &History,
    selected: LocalDate,
    wide: bool,
    available: f32,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    let metrics = calendar_metrics(wide, history.weeks.len(), available);
    let grid_width = history.weeks.len() as f32 * metrics.cell
        + (history.weeks.len().saturating_sub(1)) as f32 * metrics.gap;

    let year_text = t
        .with("history.year", &[("year", &history.year.to_string())])
        .to_uppercase();
    let legend_font = if wide { theme::text_xs() } else { px(10.0) };
    let swatch_size = if wide { 10.0 } else { 9.0 };

    let mut legend = div()
        .id("history-legend")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(if wide { 6.0 } else { 5.0 }))
        .text_size(legend_font)
        .text_color(theme::fg_muted())
        .aria_label(SharedString::from(t.get("history.legend.aria")))
        .child(SharedString::from(t.get("history.legend.less")));
    for level in 0..=4 {
        legend = legend.child(swatch(level, false, swatch_size));
    }
    legend = legend
        .child(SharedString::from(t.get("history.legend.more")))
        .child(div().flex_none().w(px(if wide { 10.0 } else { 6.0 })))
        .child(swatch(0, true, swatch_size))
        .child(SharedString::from(t.get("history.readElsewhere")));

    let head = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .mb(px(if wide { 14.0 } else { 12.0 }))
        .child(
            div()
                .text_size(theme::text_xs())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg_muted())
                .child(SharedString::from(year_text)),
        )
        .child(legend);

    let mut months = div()
        .relative()
        .flex_none()
        .w(px(grid_width))
        .h(px(metrics.month_row_h))
        .text_size(px(metrics.month_font))
        .line_height(px(metrics.month_row_h))
        .text_color(theme::fg_muted());
    for (month, column) in month_columns(history.year) {
        let left = column as f32 * (metrics.cell + metrics.gap);
        months = months.child(
            div()
                .absolute()
                .left(px(left))
                .top(px(0.0))
                .whitespace_nowrap()
                .child(SharedString::from(month_short(month, t))),
        );
    }
    let top_row = div()
        .flex()
        .flex_row()
        .items_start()
        .child(div().flex_none().w(px(metrics.label_w)))
        .child(div().ml(px(metrics.col_gap)).flex_none().child(months));

    let mut weekdays = div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(metrics.gap))
        .w(px(metrics.label_w));
    for row in 0..7 {
        let label = if row == 0 || row == 2 || row == 4 {
            weekday_short(row, t)
        } else {
            String::new()
        };
        weekdays = weekdays.child(
            div()
                .w(px(metrics.label_w))
                .h(px(metrics.cell))
                .line_height(px(metrics.cell))
                .text_right()
                .text_size(px(metrics.weekday_font))
                .text_color(theme::fg_subtle())
                .whitespace_nowrap()
                .child(SharedString::from(label)),
        );
    }

    let mut weeks_row = div()
        .id("history-calendar-days")
        .flex()
        .flex_row()
        .items_start()
        .gap(px(metrics.gap))
        .w(px(grid_width))
        .aria_label(SharedString::from(t.with(
            "history.calendar.aria",
            &[("year", &history.year.to_string())],
        )));
    for week in &history.weeks {
        // Each week column shares the row's fixed grid width instead of summing its own rounded
        // cell widths: on a 1x screen a fractional cell (e.g. 7.585 px) rounds every column up and
        // the row overflows its container.
        let mut column = div()
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .gap(px(metrics.gap));
        for slot in week.days {
            column = column.child(match slot {
                Some(day) => day_cell(day, selected, &metrics, t, actions),
                None => empty_slot(&metrics),
            });
        }
        weeks_row = weeks_row.child(column);
    }

    let body = div()
        .flex()
        .flex_row()
        .items_start()
        .child(weekdays)
        .child(div().ml(px(metrics.col_gap)).flex_none().child(weeks_row));

    let mut section = div()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .child(head)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(metrics.row_gap))
                .child(top_row)
                .child(body),
        );

    if !history.has_readings() {
        section = section.child(
            div()
                .mt(px(10.0))
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("history.emptyYear"))),
        );
    }

    section.into_any_element()
}

fn empty_slot(metrics: &CalendarMetrics) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .h(px(metrics.cell))
        .rounded(px(2.0))
        .into_any_element()
}

/// A day after today reads as an empty cell of the year grid: future days stay inert but draw the
/// same empty frame as a day with nothing read, so the calendar visibly spans the whole year.
fn future_cell(metrics: &CalendarMetrics) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .h(px(metrics.cell))
        .rounded(px(2.0))
        .bg(theme::surface_1())
        .border_1()
        .border_color(theme::line())
        .into_any_element()
}

fn day_cell(
    day: DayCell,
    selected: LocalDate,
    metrics: &CalendarMetrics,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    if day.future {
        return future_cell(metrics);
    }

    let tip = format_day_tooltip(&day, t);
    let aria = tip.clone();
    let id = format!(
        "history-day-{}-{}-{}",
        day.date.year, day.date.month, day.date.day
    );
    let mut cell = div()
        .id(SharedString::from(id))
        .flex_none()
        .w_full()
        .h(px(metrics.cell))
        .rounded(px(2.0))
        .cursor_pointer();

    if day.external_only {
        cell = cell
            .bg(theme::surface_1())
            .border_1()
            .border_color(theme::brand_mid());
    } else if day.level == 0 {
        cell = cell
            .bg(theme::surface_1())
            .border_1()
            .border_color(theme::line());
    } else {
        cell = cell.bg(heat_color(day.level));
    }
    if day.date == selected {
        cell = cell.border_2().border_color(theme::fg());
    }

    let select = actions.select_day.clone();
    let date = day.date;
    cell.aria_label(SharedString::from(aria))
        .aria_selected(day.date == selected)
        .tooltip(move |_window, cx| {
            cx.new(|_| DayTooltip {
                label: SharedString::from(tip.clone()),
            })
            .into()
        })
        .on_click(move |_event, window, cx| select(date, window, cx))
        .into_any_element()
}

struct DayTooltip {
    label: SharedString,
}

impl gpui::Render for DayTooltip {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        div()
            .px(px(8.0))
            .py(px(5.0))
            .rounded(theme::r_sm())
            .border_1()
            .border_color(theme::line_strong())
            .bg(theme::canvas())
            .text_size(theme::text_xs())
            .line_height(px(14.3))
            .text_color(theme::fg())
            .whitespace_nowrap()
            .child(self.label.clone())
    }
}

fn week_strip(
    selected: LocalDate,
    today: LocalDate,
    history_year: i32,
    wide: bool,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    let week = week_dates(selected);
    let mut strip = div()
        .id("history-week-strip")
        .flex()
        .flex_row()
        .gap(px(4.0))
        .w_full()
        .mb(px(if wide { 16.0 } else { 14.0 }))
        .aria_label(SharedString::from(format_week_aria(selected, t)));

    for (index, date) in week.into_iter().enumerate() {
        let is_selected = date == selected;
        let clickable = date <= today && date.year == history_year;
        let label = format_weekday_date(date, t);
        let mut button = div()
            .id(SharedString::from(format!(
                "history-week-{}-{}-{}",
                date.year, date.month, date.day
            )))
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .items_center()
            .gap(px(2.0))
            .pt(px(if wide { 8.0 } else { 7.0 }))
            .pb(px(if wide { 7.0 } else { 6.0 }))
            .rounded(theme::r_sm())
            .border_1()
            .border_color(if is_selected {
                theme::line_strong()
            } else {
                theme::line_strong().alpha(0.0)
            })
            .bg(if is_selected {
                theme::brand_mid_soft()
            } else {
                theme::brand_mid_soft().alpha(0.0)
            })
            .aria_label(SharedString::from(label))
            .aria_selected(is_selected);

        if clickable && !is_selected {
            button = button
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()));
        }
        if clickable {
            let select = actions.select_day.clone();
            button = button.on_click(move |_event, window, cx| select(date, window, cx));
        }

        let numeral_color = theme::fg();
        strip = strip.child(
            button
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(weekday_short(index, t).to_uppercase())),
                )
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .font_weight(theme::weight_medium())
                        .text_color(numeral_color)
                        .child(SharedString::from(date.day.to_string())),
                ),
        );
    }

    strip.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn day_panel(
    history: &History,
    today: LocalDate,
    selected: LocalDate,
    entries: &[LibraryEntry],
    wide: bool,
    covers: &CoverCache,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    let log = history.day_log(selected);
    let mut panel = div().flex().flex_col().w_full().min_w(px(0.0));
    panel = if wide {
        panel
            .border_l_1()
            .border_color(theme::line())
            .pl(px(30.0))
            .pt(px(2.0))
    } else {
        panel.pt(px(18.0)).border_t_1().border_color(theme::line())
    };

    let section_head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .mb(px(12.0))
        .child(
            div()
                .text_size(theme::text_xs())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg_muted())
                .child(SharedString::from(
                    format_week_heading(selected, t).to_uppercase(),
                )),
        )
        .child(div().flex_1().h(px(1.0)).bg(theme::line()));

    panel = panel.child(section_head).child(week_strip(
        selected,
        today,
        history.year,
        wide,
        t,
        actions,
    ));

    let log_head = div()
        .flex()
        .flex_row()
        .items_baseline()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .pb(px(8.0))
        .border_b_1()
        .border_color(theme::line())
        .child(
            div()
                .text_size(theme::text_sm())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg())
                .child(SharedString::from(format_weekday_date(selected, t))),
        )
        .child(
            div()
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(format_day_stat(&log, t))),
        );
    panel = panel.child(log_head);

    if log.entries.is_empty() {
        panel = panel.child(
            div()
                .mt(px(10.0))
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(format_empty_day_line(selected, t))),
        );
    } else {
        let mut list = div().flex().flex_col().w_full();
        for (index, entry) in log.entries.iter().enumerate() {
            let Some(document) = entries
                .iter()
                .find(|candidate| candidate.id == entry.doc_id)
            else {
                continue;
            };
            list = list.child(day_entry_row(
                document, index, entry, selected, wide, covers, t,
            ));
        }
        panel = panel.child(list);
    }

    panel.into_any_element()
}

fn day_entry_row(
    document: &LibraryEntry,
    index: usize,
    entry: &DayEntry,
    date: LocalDate,
    wide: bool,
    covers: &CoverCache,
    t: &Translate,
) -> AnyElement {
    let title = display_title(document).to_string();
    let meta = match entry.kind {
        DayEntryKind::Native { pages } => div()
            .text_size(theme::text_xs())
            .text_color(theme::fg_muted())
            .child(SharedString::from(format_entry_meta(date, pages, t))),
        DayEntryKind::External => div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .text_size(theme::text_xs())
            .text_color(theme::fg_muted())
            .child(
                div()
                    .flex_none()
                    .size(px(9.0))
                    .rounded(px(2.0))
                    .border_1()
                    .border_color(theme::brand_mid()),
            )
            .child(SharedString::from(t.get("history.readElsewhere"))),
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .w_full()
        .py(px(if wide { 12.0 } else { 11.0 }))
        .border_b_1()
        .border_color(theme::line())
        .child(entry_thumb(
            document,
            index,
            entry.is_external(),
            wide,
            covers,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .font_weight(theme::weight_medium())
                        .line_height(px(16.9))
                        .text_color(theme::fg())
                        .child(SharedString::from(title)),
                )
                .child(meta),
        )
        .into_any_element()
}

fn entry_thumb(
    document: &LibraryEntry,
    index: usize,
    external: bool,
    wide: bool,
    covers: &CoverCache,
) -> AnyElement {
    let width = if wide { 30.0 } else { 28.0 };
    let height = if wide { 44.0 } else { 40.0 };
    let cut = if wide { 9.0 } else { 8.0 };
    let cover_path = covers.path(document);
    let has_cover = cover_path.is_some();
    let tone = if external { 2 } else { index % 3 };
    let (fallback_bg, fallback_fg) = match tone {
        0 => (theme::surface_2(), theme::fg()),
        1 => (theme::surface_1(), theme::fg_muted()),
        _ => (theme::surface(), theme::fg_subtle()),
    };

    let inner: AnyElement = match cover_path {
        Some(path) => img(path)
            .size_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => {
            let title = display_title(document);
            let letter = title
                .chars()
                .find(|character| !character.is_whitespace())
                .map(|character| character.to_uppercase().to_string())
                .unwrap_or_default();
            div()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .font_family(theme::FONT_DISPLAY)
                .text_size(px(if wide { 17.0 } else { 16.0 }))
                .line_height(px(if wide { 19.0 } else { 18.0 }))
                .text_color(fallback_fg)
                .child(SharedString::from(letter))
                .into_any_element()
        }
    };

    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .bg(if has_cover {
            theme::surface_1()
        } else {
            fallback_bg
        })
        .child(inner)
        .child(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .border_1()
                .border_color(theme::line()),
        )
        .child(
            div().absolute().top(px(0.0)).right(px(0.0)).child(
                svg()
                    .data(THUMB_CUT)
                    .size(px(cut))
                    .text_color(theme::canvas()),
            ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_a_store_selects_today_and_moving_selection_keeps_the_snapshot() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = HistoryState::new();
        state.open(Some(&store), 1_782_000_000);
        assert!(state.error.is_none());
        let snapshot = state.snapshot.as_ref().expect("snapshot taken");
        assert_eq!(snapshot.history.year, 2026);
        assert_eq!(state.selected, snapshot.today);
        assert!(!snapshot.history.has_readings());

        let other = LocalDate {
            year: 2026,
            month: 1,
            day: 15,
        };
        state.select(other);
        assert_eq!(state.selected, other);
        assert_eq!(
            state.snapshot.as_ref().map(|value| value.history.year),
            Some(2026)
        );
    }

    #[test]
    fn maximized_calendar_fills_its_column_beside_the_wider_day_panel() {
        let available = calendar_available_width(WindowLayout::Auto, Some(1832.0));
        let metrics = calendar_metrics(true, 53, available);
        let used = metrics.label_w + metrics.col_gap + 53.0 * metrics.cell + 52.0 * metrics.gap;
        assert!(
            (available - used).abs() < 0.01,
            "used {used} vs {available}"
        );
        assert!(
            metrics.cell > 13.0,
            "cells grow on a wide window: {}",
            metrics.cell
        );
        let content = history_content_width(WindowLayout::Auto, Some(1832.0));
        let panel = day_panel_width(content);
        assert!(
            panel > 380.0 && panel <= DAY_PANEL_MAX,
            "the day panel takes a share of a wide window: {panel}"
        );
        assert_eq!(day_panel_width(100.0), 380.0);
        assert_eq!(day_panel_width(100_000.0), 560.0);

        let small = calendar_available_width(WindowLayout::Auto, Some(1280.0));
        let small_metrics = calendar_metrics(true, 54, small);
        let small_used = small_metrics.label_w
            + small_metrics.col_gap
            + 54.0 * small_metrics.cell
            + 53.0 * small_metrics.gap;
        assert!(small_used <= small + 0.01);
    }

    #[test]
    fn windowed_calendar_fills_every_available_width() {
        for width in [634.0, 900.0] {
            let available = calendar_available_width(WindowLayout::Columns3, Some(width));
            let metrics = calendar_metrics(false, 53, available);
            let used = metrics.label_w + metrics.col_gap + 53.0 * metrics.cell + 52.0 * metrics.gap;
            assert!(
                (available - used).abs() < 0.01,
                "width {width}: used {used} vs {available}"
            );
            assert!(metrics.gap >= 2.0, "width {width}: {}", metrics.gap);
            assert!(
                metrics.cell >= 7.5,
                "width {width}: cells stay near the board size: {}",
                metrics.cell
            );
        }
    }

    #[test]
    fn opening_without_a_store_reports_the_failure_instead_of_claiming_an_empty_year() {
        let mut state = HistoryState::new();
        state.open(None, 1_782_000_000);
        assert!(state.error.is_some());
        assert!(state.snapshot.is_some());
    }
}
