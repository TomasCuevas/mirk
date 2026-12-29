//! Reading history aggregation (S2, S3, S4, S5, S6, S7).
//!
//! Turns stored page visits and external readings into the local-day facts the Historial screen
//! projects: counted pages per document and day, day time, four fixed intensity levels, the native
//! wins external merge, the day log and the Monday-first calendar-year grid.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use mirk_i18n::Translate;
use mirk_store::{StoredExternalReading, StoredPageVisit};

/// Minimum visible milliseconds for a visit with no stored requirement (legacy rows); matches
/// `mirk_scan::MIN_PAGE_READING_MS` (S1).
pub const PAGE_REQUIRED_FALLBACK_MS: i64 = 2_000;

/// A local civil date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalDate {
    pub year: i32,
    /// 1..=12.
    pub month: u32,
    /// 1..=31.
    pub day: u32,
}

/// Maps a Unix-seconds instant to the local civil date it falls on (S7).
pub trait LocalZone {
    fn local_date(&self, unix_secs: i64) -> LocalDate;
}

/// The host's local timezone (S7).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemZone;

impl LocalZone for SystemZone {
    fn local_date(&self, unix_secs: i64) -> LocalDate {
        match local_civil(unix_secs) {
            Some((year, month, day)) if (1..=12).contains(&month) && (1..=31).contains(&day) => {
                LocalDate { year, month, day }
            }
            _ => utc_date(unix_secs),
        }
    }
}

/// Reads the host local timezone through the C runtime (S7).
#[cfg(unix)]
fn local_civil(unix_secs: i64) -> Option<(i32, u32, u32)> {
    let time = libc::time_t::try_from(unix_secs).ok()?;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::localtime_r(&time, &mut tm) };
    if result.is_null() {
        return None;
    }
    let year = tm.tm_year.checked_add(1900)?;
    let month = u32::try_from(tm.tm_mon + 1).ok()?;
    let day = u32::try_from(tm.tm_mday).ok()?;
    Some((year, month, day))
}

/// Reads the host local timezone through the C runtime (S7).
#[cfg(windows)]
fn local_civil(unix_secs: i64) -> Option<(i32, u32, u32)> {
    let time = libc::time_t::try_from(unix_secs).ok()?;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::localtime_s(&mut tm, &time) };
    if result != 0 {
        return None;
    }
    let year = tm.tm_year.checked_add(1900)?;
    let month = u32::try_from(tm.tm_mon + 1).ok()?;
    let day = u32::try_from(tm.tm_mday).ok()?;
    Some((year, month, day))
}

#[cfg(not(any(unix, windows)))]
fn local_civil(_unix_secs: i64) -> Option<(i32, u32, u32)> {
    None
}

fn utc_date(unix_secs: i64) -> LocalDate {
    civil_from_days(unix_secs.div_euclid(86_400))
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's proleptic Gregorian algorithm).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = i64::from(year);
    let month = i64::from(month);
    let day = i64::from(day);
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date for days since 1970-01-01.
fn civil_from_days(days: i64) -> LocalDate {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    LocalDate {
        year: year as i32,
        month: month as u32,
        day: day as u32,
    }
}

fn is_leap_year(year: i32) -> bool {
    let year = i64::from(year);
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_year(year: i32) -> usize {
    if is_leap_year(year) {
        366
    } else {
        365
    }
}

/// Monday = 0 through Sunday = 6.
fn weekday_monday_zero(days_since_epoch: i64) -> usize {
    (days_since_epoch + 3).rem_euclid(7) as usize
}

/// The conservative UTC-seconds window for fetching one local calendar year (S4, S7).
///
/// Local midnight can be as much as fourteen hours ahead of or twelve hours behind UTC, and a DST
/// transition can shift it once more, so the window starts two days before Jan 1 00:00 UTC and ends
/// two days after Jan 1 of the next year 00:00 UTC. The model still filters every row to the
/// requested local year, so the extra margin never leaks into the grid.
pub fn fetch_window_secs(year: i32) -> (i64, i64) {
    let start = days_from_civil(year, 1, 1) * 86_400;
    let end = days_from_civil(year + 1, 1, 1) * 86_400;
    (start - 2 * 86_400, end + 2 * 86_400)
}

/// The four fixed heat levels of S5: 0, 1–9, 10–24, 25–49, 50+.
pub fn level_for_pages(pages: u32) -> u8 {
    match pages {
        0 => 0,
        1..=9 => 1,
        10..=24 => 2,
        25..=49 => 3,
        _ => 4,
    }
}

/// One day in the year calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayCell {
    pub date: LocalDate,
    pub pages: u32,
    pub time_ms: i64,
    pub level: u8,
    /// True when the day has no counted pages but at least one external reading (S6).
    pub external_only: bool,
    /// True when the day is after the supplied "today" (S4).
    pub future: bool,
}

/// One Monday-to-Sunday week column; `None` marks padding outside the year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekColumn {
    pub days: [Option<DayCell>; 7],
}

/// What a day-log entry represents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DayEntryKind {
    Native {
        pages: u32,
        /// Counted pages as sorted, distinct 1-based page numbers.
        page_numbers: Vec<u32>,
    },
    External,
}

/// One document in a day's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayEntry {
    pub doc_id: i64,
    pub kind: DayEntryKind,
}

impl DayEntry {
    pub fn is_external(&self) -> bool {
        matches!(&self.kind, DayEntryKind::External)
    }

    pub fn pages(&self) -> Option<u32> {
        match &self.kind {
            DayEntryKind::Native { pages, .. } => Some(*pages),
            DayEntryKind::External => None,
        }
    }

    /// Counted pages for a native entry, sorted and distinct (1-based); empty for external ones.
    pub fn page_numbers(&self) -> &[u32] {
        match &self.kind {
            DayEntryKind::Native { page_numbers, .. } => page_numbers,
            DayEntryKind::External => &[],
        }
    }
}

/// Collapses 1-based page numbers into contiguous inclusive ranges.
///
/// The result is sorted and distinct even if the input is not.
pub fn page_ranges(page_numbers: &[u32]) -> Vec<RangeInclusive<u32>> {
    let mut sorted = page_numbers.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut ranges: Vec<RangeInclusive<u32>> = Vec::new();
    for page in sorted {
        if let Some(last) = ranges.last_mut() {
            if page <= last.end().saturating_add(1) {
                if page > *last.end() {
                    *last = *last.start()..=page;
                }
                continue;
            }
        }
        ranges.push(page..=page);
    }
    ranges
}

/// One local day's log totals and ordered entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayLog {
    pub date: LocalDate,
    pub pages: u32,
    pub time_ms: i64,
    pub entries: Vec<DayEntry>,
}

/// One calendar year of aggregated reading history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    pub year: i32,
    /// Monday-to-Sunday week columns; every day of the year appears exactly once. A leap year
    /// starting on Sunday spans 54 columns because no day may be dropped to fit a 53-column cap.
    pub weeks: Vec<WeekColumn>,
    day_logs: BTreeMap<LocalDate, DayLog>,
}

impl History {
    /// The log for `date`, or an empty log when nothing was recorded that day.
    pub fn day_log(&self, date: LocalDate) -> DayLog {
        self.day_logs.get(&date).cloned().unwrap_or(DayLog {
            date,
            pages: 0,
            time_ms: 0,
            entries: Vec::new(),
        })
    }

    /// Whether any day of the year recorded a counted page or an external reading (S9).
    pub fn has_readings(&self) -> bool {
        self.weeks
            .iter()
            .flat_map(|week| week.days.iter().flatten())
            .any(|cell| cell.pages > 0 || cell.external_only)
    }
}

struct PageAggregate {
    visible_ms: i64,
    required_ms: i64,
    latest: (i64, i64),
}

#[derive(Default)]
struct DocAggregate {
    pages: BTreeMap<u32, PageAggregate>,
    latest_visit: Option<i64>,
}

#[derive(Default)]
struct DayAggregate {
    documents: BTreeMap<i64, DocAggregate>,
    external: BTreeMap<i64, i64>,
}

impl DayAggregate {
    fn into_log(self, date: LocalDate) -> DayLog {
        let mut entries: Vec<(i64, DayEntry)> = Vec::new();
        let mut native_docs: BTreeSet<i64> = BTreeSet::new();
        let mut total_pages = 0u32;
        let mut total_time_ms = 0i64;

        for (doc_id, document) in self.documents {
            let mut pages = 0u32;
            let mut page_numbers = Vec::new();
            let mut time_ms = 0i64;
            for (&page, aggregate) in &document.pages {
                if aggregate.visible_ms >= aggregate.required_ms {
                    pages += 1;
                    page_numbers.push(page + 1);
                    time_ms += aggregate.visible_ms;
                }
            }
            if pages == 0 {
                continue;
            }
            native_docs.insert(doc_id);
            total_pages += pages;
            total_time_ms += time_ms;
            entries.push((
                document.latest_visit.unwrap_or(i64::MIN),
                DayEntry {
                    doc_id,
                    kind: DayEntryKind::Native {
                        pages,
                        page_numbers,
                    },
                },
            ));
        }

        for (doc_id, latest_read) in self.external {
            if native_docs.contains(&doc_id) {
                continue;
            }
            entries.push((
                latest_read,
                DayEntry {
                    doc_id,
                    kind: DayEntryKind::External,
                },
            ));
        }

        entries.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then(left.1.doc_id.cmp(&right.1.doc_id))
        });

        DayLog {
            date,
            pages: total_pages,
            time_ms: total_time_ms,
            entries: entries.into_iter().map(|(_, entry)| entry).collect(),
        }
    }
}

/// Aggregates the year grid and day logs for local `year` (S2–S7).
///
/// Rows whose local date falls outside `year` are ignored, including any conservative fetch-window
/// margin. `today` only sets [`DayCell::future`]; recorded facts are never discarded because their
/// local date is after it.
pub fn build_history(
    year: i32,
    today: LocalDate,
    visits: &[StoredPageVisit],
    external_reads: &[StoredExternalReading],
    zone: &dyn LocalZone,
) -> History {
    let mut aggregates: BTreeMap<LocalDate, DayAggregate> = BTreeMap::new();

    for stored in visits {
        let visit = &stored.visit;
        let date = zone.local_date(visit.observed_at);
        if date.year != year {
            continue;
        }
        let day = aggregates.entry(date).or_default();
        let document = day.documents.entry(visit.doc_id).or_default();
        let required_ms = stored.required_ms.unwrap_or(PAGE_REQUIRED_FALLBACK_MS);
        let latest = (visit.observed_at, stored.id);
        let page = document.pages.entry(visit.page).or_insert(PageAggregate {
            visible_ms: 0,
            required_ms,
            latest,
        });
        page.visible_ms += visit.visible_ms;
        if latest > page.latest {
            page.latest = latest;
            page.required_ms = required_ms;
        }
        document.latest_visit = Some(
            document
                .latest_visit
                .map_or(visit.observed_at, |latest| latest.max(visit.observed_at)),
        );
    }

    for reading in external_reads {
        let date = zone.local_date(reading.read_at);
        if date.year != year {
            continue;
        }
        let day = aggregates.entry(date).or_default();
        day.external
            .entry(reading.doc_id)
            .and_modify(|latest| *latest = (*latest).max(reading.read_at))
            .or_insert(reading.read_at);
    }

    let mut cells: BTreeMap<LocalDate, DayCell> = BTreeMap::new();
    let mut day_logs: BTreeMap<LocalDate, DayLog> = BTreeMap::new();
    for (date, aggregate) in aggregates {
        let log = aggregate.into_log(date);
        let external_only = log.pages == 0 && log.entries.iter().any(|entry| entry.is_external());
        cells.insert(
            date,
            DayCell {
                date,
                pages: log.pages,
                time_ms: log.time_ms,
                level: level_for_pages(log.pages),
                external_only,
                future: date > today,
            },
        );
        day_logs.insert(date, log);
    }

    let start = days_from_civil(year, 1, 1);
    let count = days_in_year(year);
    let first_offset = weekday_monday_zero(start);
    let mut weeks: Vec<WeekColumn> = Vec::new();
    let mut current = [None; 7];

    for index in 0..count {
        let slot = (first_offset + index) % 7;
        if slot == 0 && index > 0 {
            weeks.push(WeekColumn { days: current });
            current = [None; 7];
        }
        let date = civil_from_days(start + index as i64);
        let cell = cells.get(&date).copied().unwrap_or(DayCell {
            date,
            pages: 0,
            time_ms: 0,
            level: 0,
            external_only: false,
            future: date > today,
        });
        current[slot] = Some(cell);
    }
    weeks.push(WeekColumn { days: current });

    History {
        year,
        weeks,
        day_logs,
    }
}

/// The Monday-to-Sunday dates of the week that contains `date`.
pub fn week_dates(date: LocalDate) -> [LocalDate; 7] {
    let days = days_from_civil(date.year, date.month, date.day);
    let monday = days - weekday_monday_zero(days) as i64;
    std::array::from_fn(|offset| civil_from_days(monday + offset as i64))
}

/// The Monday-based weekday of `date`: Monday = 0 through Sunday = 6.
pub fn weekday_index(date: LocalDate) -> usize {
    weekday_monday_zero(days_from_civil(date.year, date.month, date.day))
}

/// The week column where each month of `year` begins in the Monday-first year grid.
pub fn month_columns(year: i32) -> [(u32, usize); 12] {
    let first = days_from_civil(year, 1, 1);
    let first_offset = weekday_monday_zero(first);
    std::array::from_fn(|index| {
        let month = index as u32 + 1;
        let day_index = (days_from_civil(year, month, 1) - first) as usize;
        (month, (first_offset + day_index) / 7)
    })
}

const MONTH_KEYS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

const WEEKDAY_KEYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn month_key(month: u32) -> Option<&'static str> {
    month
        .checked_sub(1)
        .and_then(|index| MONTH_KEYS.get(index as usize).copied())
}

fn weekday_key(weekday: usize) -> Option<&'static str> {
    WEEKDAY_KEYS.get(weekday).copied()
}

/// A month's full name in the interface language.
pub fn month_name(month: u32, t: &Translate) -> String {
    match month_key(month) {
        Some(key) => t.get(&format!("history.month.{key}")),
        None => String::new(),
    }
}

/// A month's short name for the calendar header.
pub fn month_short(month: u32, t: &Translate) -> String {
    match month_key(month) {
        Some(key) => t.get(&format!("history.monthShort.{key}")),
        None => String::new(),
    }
}

/// A weekday's full name, Monday = 0 through Sunday = 6.
pub fn weekday_name(weekday: usize, t: &Translate) -> String {
    match weekday_key(weekday) {
        Some(key) => t.get(&format!("history.weekday.{key}")),
        None => String::new(),
    }
}

/// A weekday's short name, Monday = 0 through Sunday = 6.
pub fn weekday_short(weekday: usize, t: &Translate) -> String {
    match weekday_key(weekday) {
        Some(key) => t.get(&format!("history.weekdayShort.{key}")),
        None => String::new(),
    }
}

fn capitalize_first(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// A date in the interface's long form: `10 de abril` / `April 10`.
pub fn format_long_date(date: LocalDate, t: &Translate) -> String {
    let day = date.day.to_string();
    let month = month_name(date.month, t);
    t.with("history.date.long", &[("day", &day), ("month", &month)])
}

/// A weekday and date: `Viernes 10 de abril` / `Friday, April 10`.
pub fn format_weekday_date(date: LocalDate, t: &Translate) -> String {
    let weekday = weekday_name(weekday_index(date), t);
    let date_text = format_long_date(date, t);
    t.with(
        "history.date.weekday",
        &[("weekday", &weekday), ("date", &date_text)],
    )
}

/// The week strip heading: `Semana de lectura · Abril`.
pub fn format_week_heading(date: LocalDate, t: &Translate) -> String {
    let month = capitalize_first(&month_name(date.month, t));
    t.with("history.weekHeading", &[("month", &month)])
}

/// A date with its month (`30 de marzo` / `March 30`), adding the year when the week crosses one.
fn format_aria_endpoint(date: LocalDate, with_year: bool, t: &Translate) -> String {
    let day = date.day.to_string();
    let month = month_name(date.month, t);
    if with_year {
        let year = date.year.to_string();
        t.with(
            "history.date.longYear",
            &[("day", &day), ("month", &month), ("year", &year)],
        )
    } else {
        t.with("history.date.long", &[("day", &day), ("month", &month)])
    }
}

/// The week strip's accessible label for the week that contains `date`.
///
/// When the week spans two months or two years, each endpoint names its own month (and both carry
/// the year) so the announced range never borrows the selected day's month for the other endpoint.
pub fn format_week_aria(date: LocalDate, t: &Translate) -> String {
    let week = week_dates(date);
    let start = week[0];
    let end = week[6];
    if start.year == end.year && start.month == end.month {
        let from = start.day.to_string();
        let to = end.day.to_string();
        let month = month_name(start.month, t);
        t.with(
            "history.weekAria",
            &[("from", &from), ("to", &to), ("month", &month)],
        )
    } else {
        let with_year = start.year != end.year;
        let from = format_aria_endpoint(start, with_year, t);
        let to = format_aria_endpoint(end, with_year, t);
        t.with("history.weekAriaSpan", &[("from", &from), ("to", &to)])
    }
}

/// `1 página` / `16 páginas` in the interface language.
pub fn page_count_label(pages: u32, t: &Translate) -> String {
    if pages == 1 {
        t.get("history.pagesOne")
    } else {
        t.with("history.pagesMany", &[("count", &pages.to_string())])
    }
}

/// A duration in minutes or hours, matching the mockup's `45 min` / `1 h 5 min`.
pub fn format_duration(time_ms: i64, t: &Translate) -> String {
    let minutes = ((time_ms.max(0) as f64) / 60_000.0).round() as i64;
    if minutes < 60 {
        t.with("history.minutes", &[("minutes", &minutes.to_string())])
    } else {
        let hours = minutes / 60;
        let rest = minutes % 60;
        if rest == 0 {
            t.with("history.hours", &[("hours", &hours.to_string())])
        } else {
            t.with(
                "history.hoursMinutes",
                &[
                    ("hours", &hours.to_string()),
                    ("minutes", &rest.to_string()),
                ],
            )
        }
    }
}

/// The one meta line of a native day entry: `10 de abril · 16 páginas`.
pub fn format_entry_meta(date: LocalDate, pages: u32, t: &Translate) -> String {
    let date_text = format_long_date(date, t);
    let pages_text = page_count_label(pages, t);
    t.with(
        "history.entryMeta",
        &[("date", &date_text), ("pages", &pages_text)],
    )
}

/// The day cell's tooltip: date, pages and time, or the external reading label (S5).
pub fn format_day_tooltip(cell: &DayCell, t: &Translate) -> String {
    let date = format_long_date(cell.date, t);
    if cell.external_only {
        t.with("history.tooltipExternal", &[("date", &date)])
    } else if cell.pages > 0 {
        let pages = page_count_label(cell.pages, t);
        let time = format_duration(cell.time_ms, t);
        t.with(
            "history.tooltipRead",
            &[("date", &date), ("pages", &pages), ("time", &time)],
        )
    } else {
        t.with("history.tooltipEmpty", &[("date", &date)])
    }
}

/// The day log's right-aligned stat: pages and time, or the honest empty labels (S9).
pub fn format_day_stat(log: &DayLog, t: &Translate) -> String {
    if log.pages > 0 {
        let pages = page_count_label(log.pages, t);
        let time = format_duration(log.time_ms, t);
        t.with("history.dayStat", &[("pages", &pages), ("time", &time)])
    } else if log.entries.iter().any(DayEntry::is_external) {
        t.get("history.noPages")
    } else {
        t.get("history.noReading")
    }
}

/// The plain sentence shown for a selected day with no entries (S9).
pub fn format_empty_day_line(date: LocalDate, t: &Translate) -> String {
    let date = format_long_date(date, t);
    t.with("history.dayEmpty", &[("date", &date)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_core::{Confidence, ProgressSource};
    use mirk_store::PageVisit;

    /// Independent civil-date arithmetic so test setup does not depend on the module under test.
    fn test_days(year: i32, month: u32, day: u32) -> i64 {
        let y = year as i64 - if month <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = month as i64 + if month > 2 { -3 } else { 9 };
        let doy = (153 * mp + 2) / 5 + day as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    }

    fn test_civil(days: i64) -> (i32, u32, u32) {
        let z = days + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        let year = y + if m <= 2 { 1 } else { 0 };
        (year as i32, m as u32, d as u32)
    }

    fn utc(year: i32, month: u32, day: u32, hour: i64, minute: i64, second: i64) -> i64 {
        test_days(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second
    }

    fn date(year: i32, month: u32, day: u32) -> LocalDate {
        LocalDate { year, month, day }
    }

    struct FixedZone(i64);

    impl LocalZone for FixedZone {
        fn local_date(&self, unix_secs: i64) -> LocalDate {
            let (year, month, day) = test_civil((unix_secs + self.0).div_euclid(86_400));
            LocalDate { year, month, day }
        }
    }

    /// 2024-03-10 02:00 local springs forward: UTC-5 before 07:00 UTC, UTC-4 from then on.
    struct DstZone;

    impl LocalZone for DstZone {
        fn local_date(&self, unix_secs: i64) -> LocalDate {
            let jump = utc(2024, 3, 10, 7, 0, 0);
            let offset = if unix_secs < jump {
                -5 * 3_600
            } else {
                -4 * 3_600
            };
            let (year, month, day) = test_civil((unix_secs + offset).div_euclid(86_400));
            LocalDate { year, month, day }
        }
    }

    fn visit(
        id: i64,
        doc_id: i64,
        page: u32,
        observed_at: i64,
        visible_ms: i64,
    ) -> StoredPageVisit {
        visit_with_required(id, doc_id, page, observed_at, visible_ms, Some(1_000))
    }

    fn visit_with_required(
        id: i64,
        doc_id: i64,
        page: u32,
        observed_at: i64,
        visible_ms: i64,
        required_ms: Option<i64>,
    ) -> StoredPageVisit {
        StoredPageVisit {
            id,
            visit: PageVisit {
                doc_id,
                session_id: 1,
                page,
                observed_at,
                visible_ms,
            },
            required_ms,
        }
    }

    fn external(doc_id: i64, read_at: i64) -> StoredExternalReading {
        StoredExternalReading {
            doc_id,
            read_at,
            source: ProgressSource::External("koreader"),
            confidence: Confidence::Exact,
        }
    }

    fn cell(history: &History, date: LocalDate) -> DayCell {
        history
            .weeks
            .iter()
            .flat_map(|week| week.days.iter().flatten())
            .find(|cell| cell.date == date)
            .copied()
            .expect("day present in the year grid")
    }

    #[test]
    fn a_page_counts_at_its_exact_requirement_and_not_one_ms_below() {
        let zone = FixedZone(0);
        let day = utc(2024, 4, 10, 12, 0, 0);
        let visits = [visit(1, 1, 0, day, 999), visit(2, 2, 0, day, 1_000)];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 1);
        assert_eq!(log.time_ms, 1_000);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].doc_id, 2);
        assert_eq!(log.entries[0].pages(), Some(1));
        assert!(!log.entries[0].is_external());
    }

    #[test]
    fn revisits_sum_time_and_count_one_page_once() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit(1, 1, 2, base, 600),
            visit(2, 1, 2, base + 60, 500),
            visit(3, 1, 2, base + 120, 700),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].pages(), Some(1));
        assert_eq!(log.pages, 1);
        assert_eq!(log.time_ms, 1_800);
    }

    #[test]
    fn day_time_only_sums_visits_to_counted_pages() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit(1, 1, 0, base, 600),
            visit(2, 1, 1, base + 1, 999),
            visit(3, 2, 0, base + 2, 1_000),
            visit(4, 2, 1, base + 3, 999),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 1);
        assert_eq!(log.time_ms, 1_000);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].doc_id, 2);
        assert_eq!(cell(&history, date(2024, 4, 10)).time_ms, 1_000);
    }

    #[test]
    fn per_visit_requirement_rejects_short_visit_and_accepts_exact_requirement() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit_with_required(1, 1, 0, base, 1_000, Some(3_000)),
            visit_with_required(2, 2, 0, base + 1, 1_000, Some(1_000)),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 1);
        assert_eq!(log.time_ms, 1_000);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].doc_id, 2);
    }

    #[test]
    fn legacy_visits_use_the_two_second_floor_at_the_exact_boundary() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit_with_required(1, 1, 0, base, 1_999, None),
            visit_with_required(2, 2, 0, base + 1, 2_000, None),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 1);
        assert_eq!(log.time_ms, 2_000);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].doc_id, 2);
        assert_eq!(cell(&history, date(2024, 4, 10)).time_ms, 2_000);
    }

    #[test]
    fn revisits_use_the_latest_requirement_while_summing_time() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit_with_required(1, 1, 0, base, 800, Some(3_000)),
            visit_with_required(2, 1, 0, base + 1, 800, Some(1_000)),
            visit_with_required(3, 2, 0, base + 2, 900, Some(1_000)),
            visit_with_required(4, 2, 0, base + 3, 1_100, Some(2_000)),
            visit_with_required(5, 3, 0, base + 4, 1_500, Some(1_000)),
            visit_with_required(6, 3, 0, base + 5, 1_400, Some(3_000)),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 2);
        assert_eq!(log.time_ms, 3_600);
        let ids: Vec<i64> = log.entries.iter().map(|entry| entry.doc_id).collect();
        assert!(ids.contains(&1));
        assert!(ids.contains(&2));
        assert!(!ids.contains(&3));
    }

    #[test]
    fn a_new_visit_with_a_lower_requirement_replaces_an_older_threshold() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit_with_required(1, 1, 0, base, 40_000, Some(68_880)),
            visit_with_required(2, 1, 0, base + 1, 1_000, Some(28_700)),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 1);
        assert_eq!(log.time_ms, 41_000);
        assert_eq!(log.entries.len(), 1);
    }

    #[test]
    fn a_day_with_only_below_threshold_visits_has_no_entries_pages_or_time() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit_with_required(1, 1, 0, base, 1_999, None),
            visit_with_required(2, 2, 0, base + 1, 999, Some(1_000)),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 0);
        assert_eq!(log.time_ms, 0);
        assert!(log.entries.is_empty());
        let day_cell = cell(&history, date(2024, 4, 10));
        assert_eq!(day_cell.pages, 0);
        assert_eq!(day_cell.time_ms, 0);
        assert_eq!(day_cell.level, 0);
        assert!(!day_cell.external_only);
        assert!(!history.has_readings());
    }

    #[test]
    fn external_reading_is_shown_when_native_visits_are_below_threshold() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [visit_with_required(1, 7, 0, base, 1_000, Some(3_000))];
        let reads = [external(7, base + 60)];
        let history = build_history(2024, date(2024, 12, 31), &visits, &reads, &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 0);
        assert_eq!(log.time_ms, 0);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].doc_id, 7);
        assert!(log.entries[0].is_external());
        let day_cell = cell(&history, date(2024, 4, 10));
        assert_eq!(day_cell.pages, 0);
        assert_eq!(day_cell.time_ms, 0);
        assert!(day_cell.external_only);
        assert!(history.has_readings());
    }

    #[test]
    fn attributes_instants_to_local_days_across_midnight_and_a_fake_dst_jump() {
        let leap = FixedZone(2 * 3_600);
        let visits = [visit(1, 1, 0, utc(2024, 1, 1, 22, 30, 0), 1_000)];
        let history = build_history(2023, date(2023, 12, 31), &visits, &[], &leap);
        assert_eq!(history.day_log(date(2024, 1, 2)).pages, 0);
        let filtered = build_history(2024, date(2024, 12, 31), &visits, &[], &leap);
        let log = filtered.day_log(date(2024, 1, 2));
        assert_eq!(log.pages, 1);
        assert_eq!(log.time_ms, 1_000);

        let dst = DstZone;
        let visits = [
            visit(1, 1, 0, utc(2024, 3, 10, 6, 59, 59), 1_000),
            visit(2, 1, 1, utc(2024, 3, 10, 7, 0, 0), 1_000),
            visit(3, 2, 0, utc(2024, 3, 11, 3, 59, 59), 1_000),
            visit(4, 2, 1, utc(2024, 3, 11, 4, 0, 0), 1_000),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &dst);
        let march_10 = history.day_log(date(2024, 3, 10));
        assert_eq!(march_10.entries.len(), 2);
        let doc_1 = march_10
            .entries
            .iter()
            .find(|entry| entry.doc_id == 1)
            .unwrap();
        assert_eq!(doc_1.pages(), Some(2));
        let doc_2_march_10 = march_10
            .entries
            .iter()
            .find(|entry| entry.doc_id == 2)
            .unwrap();
        assert_eq!(doc_2_march_10.pages(), Some(1));
        let march_11 = history.day_log(date(2024, 3, 11));
        assert_eq!(march_11.entries.len(), 1);
        assert_eq!(march_11.entries[0].doc_id, 2);
        assert_eq!(march_11.entries[0].pages(), Some(1));
    }

    #[test]
    fn several_documents_on_one_day_add_their_counted_pages() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit(1, 1, 0, base, 1_000),
            visit(2, 1, 1, base + 1, 1_000),
            visit(3, 2, 0, base + 2, 1_000),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 3);
        assert_eq!(log.time_ms, 3_000);
        assert_eq!(log.entries.len(), 2);
        let day_cell = cell(&history, date(2024, 4, 10));
        assert_eq!(day_cell.pages, 3);
        assert_eq!(day_cell.level, 1);
    }

    #[test]
    fn page_ranges_keep_a_single_page_as_its_own_range() {
        assert_eq!(page_ranges(&[5]), vec![5..=5]);
    }

    #[test]
    fn page_ranges_merge_a_contiguous_run() {
        let pages: Vec<u32> = (12..=21).collect();
        assert_eq!(page_ranges(&pages), vec![12..=21]);
    }

    #[test]
    fn page_ranges_split_disjoint_runs() {
        let pages: Vec<u32> = [12..=21, 24..=27, 30..=31].into_iter().flatten().collect();
        assert_eq!(page_ranges(&pages), vec![12..=21, 24..=27, 30..=31]);
    }

    #[test]
    fn empty_and_external_entries_have_no_page_numbers_or_ranges() {
        assert!(page_ranges(&[]).is_empty());
        let entry = DayEntry {
            doc_id: 7,
            kind: DayEntryKind::External,
        };
        assert_eq!(entry.pages(), None);
        assert!(entry.page_numbers().is_empty());
        assert!(page_ranges(entry.page_numbers()).is_empty());
    }

    #[test]
    fn day_entry_page_numbers_match_count_are_sorted_and_skip_uncounted_pages() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [
            visit(1, 1, 4, base, 1_000),
            visit(2, 1, 0, base + 1, 1_000),
            visit(3, 1, 2, base + 2, 1_000),
            visit(4, 1, 1, base + 3, 999),
            visit(5, 1, 4, base + 4, 500),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.pages, 3);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].pages(), Some(3));
        assert_eq!(log.entries[0].page_numbers(), &[1, 3, 5]);
        assert_eq!(
            log.entries[0].page_numbers().len(),
            log.entries[0].pages().unwrap() as usize
        );
    }

    #[test]
    fn day_entry_page_numbers_convert_stored_zero_based_pages_to_one_based() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 10, 0, 0);
        let visits = [visit(1, 1, 0, base, 1_000), visit(2, 1, 2, base + 1, 1_000)];
        let history = build_history(2024, date(2024, 12, 31), &visits, &[], &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.entries[0].page_numbers(), &[1, 3]);
    }

    #[test]
    fn native_wins_over_external_and_an_external_only_day_is_flagged() {
        let zone = FixedZone(0);
        let native_day = utc(2024, 4, 10, 10, 0, 0);
        let external_day = utc(2024, 4, 11, 10, 0, 0);
        let mixed_day = utc(2024, 4, 12, 10, 0, 0);
        let visits = [
            visit(1, 1, 0, native_day, 1_000),
            visit(2, 3, 0, mixed_day, 1_000),
        ];
        let reads = [
            external(1, native_day + 60),
            external(2, external_day),
            external(4, mixed_day),
        ];
        let history = build_history(2024, date(2024, 12, 31), &visits, &reads, &zone);

        let native_log = history.day_log(date(2024, 4, 10));
        assert_eq!(native_log.entries.len(), 1);
        assert_eq!(native_log.entries[0].doc_id, 1);
        assert_eq!(native_log.entries[0].pages(), Some(1));
        assert_eq!(native_log.pages, 1);
        assert!(!cell(&history, date(2024, 4, 10)).external_only);

        let external_log = history.day_log(date(2024, 4, 11));
        assert_eq!(external_log.pages, 0);
        assert_eq!(external_log.time_ms, 0);
        assert_eq!(external_log.entries.len(), 1);
        assert_eq!(external_log.entries[0].doc_id, 2);
        assert!(external_log.entries[0].is_external());
        assert_eq!(external_log.entries[0].pages(), None);
        let external_cell = cell(&history, date(2024, 4, 11));
        assert_eq!(external_cell.pages, 0);
        assert_eq!(external_cell.level, 0);
        assert!(external_cell.external_only);

        let mixed_log = history.day_log(date(2024, 4, 12));
        assert_eq!(mixed_log.pages, 1);
        assert_eq!(mixed_log.entries.len(), 2);
        assert_eq!(mixed_log.entries[0].doc_id, 3);
        assert_eq!(mixed_log.entries[0].pages(), Some(1));
        assert_eq!(mixed_log.entries[1].doc_id, 4);
        assert!(mixed_log.entries[1].is_external());
        assert!(!cell(&history, date(2024, 4, 12)).external_only);
    }

    #[test]
    fn several_external_rows_for_one_document_and_day_collapse_to_the_latest_entry() {
        let zone = FixedZone(0);
        let reads = [
            external(5, utc(2024, 4, 10, 10, 0, 0)),
            external(5, utc(2024, 4, 10, 12, 0, 0)),
            external(6, utc(2024, 4, 10, 11, 0, 0)),
        ];
        let history = build_history(2024, date(2024, 12, 31), &[], &reads, &zone);
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(log.entries.len(), 2);
        assert_eq!(log.entries[0].doc_id, 5);
        assert!(log.entries[0].is_external());
        assert_eq!(log.entries[1].doc_id, 6);
    }

    #[test]
    fn levels_are_fixed_at_the_spec_boundaries() {
        assert_eq!(level_for_pages(0), 0);
        assert_eq!(level_for_pages(1), 1);
        assert_eq!(level_for_pages(9), 1);
        assert_eq!(level_for_pages(10), 2);
        assert_eq!(level_for_pages(24), 2);
        assert_eq!(level_for_pages(25), 3);
        assert_eq!(level_for_pages(49), 3);
        assert_eq!(level_for_pages(50), 4);
        assert_eq!(level_for_pages(500), 4);
    }

    #[test]
    fn entries_order_by_latest_activity_then_document_id() {
        let zone = FixedZone(0);
        let base = utc(2024, 4, 10, 9, 0, 0);
        let visits = [
            visit(1, 1, 0, base, 1_000),
            visit(2, 1, 1, base + 6 * 3_600, 500),
            visit(3, 2, 0, base + 3 * 3_600, 1_000),
            visit(4, 4, 0, base + 3 * 3_600, 1_000),
        ];
        let reads = [external(3, base + 8 * 3_600), external(5, base + 8 * 3_600)];
        let history = build_history(2024, date(2024, 12, 31), &visits, &reads, &zone);
        let log = history.day_log(date(2024, 4, 10));
        let ids: Vec<i64> = log.entries.iter().map(|entry| entry.doc_id).collect();
        assert_eq!(ids, vec![3, 5, 1, 2, 4]);
    }

    #[test]
    fn grid_starts_on_monday_has_53_weeks_and_pads_both_ends() {
        let zone = FixedZone(0);
        let history = build_history(2024, date(2024, 12, 31), &[], &[], &zone);
        assert_eq!(history.weeks.len(), 53);
        let first = history.weeks[0].days;
        assert_eq!(first[0].unwrap().date, date(2024, 1, 1));
        assert_eq!(first[6].unwrap().date, date(2024, 1, 7));
        let last = history.weeks[52].days;
        assert_eq!(last[0].unwrap().date, date(2024, 12, 30));
        assert_eq!(last[1].unwrap().date, date(2024, 12, 31));
        assert!(last[2].is_none());
        assert!(last[6].is_none());
        let days: Vec<LocalDate> = history
            .weeks
            .iter()
            .flat_map(|week| week.days.iter().flatten().map(|cell| cell.date))
            .collect();
        assert_eq!(days.len(), 366);
        assert!(days.contains(&date(2024, 2, 29)));
    }

    #[test]
    fn grid_weeks_begin_monday_and_pad_the_first_week_of_a_thursday_year() {
        let zone = FixedZone(0);
        let history = build_history(2026, date(2026, 12, 31), &[], &[], &zone);
        let first = history.weeks[0].days;
        assert!(first[0].is_none());
        assert!(first[1].is_none());
        assert!(first[2].is_none());
        assert_eq!(first[3].unwrap().date, date(2026, 1, 1));
        let last = history.weeks.last().unwrap().days;
        assert_eq!(last[3].unwrap().date, date(2026, 12, 31));
        assert!(last[4].is_none());
        assert!(last[6].is_none());
        assert_eq!(history.weeks.len(), 53);
    }

    #[test]
    fn leap_year_starting_on_sunday_spans_fifty_four_weeks() {
        let zone = FixedZone(0);
        for year in [2012, 2040] {
            let history = build_history(year, date(year, 12, 31), &[], &[], &zone);
            assert_eq!(history.weeks.len(), 54, "year {year}");
            let first = history.weeks[0].days;
            for day in &first[..6] {
                assert!(day.is_none());
            }
            assert_eq!(first[6].unwrap().date, date(year, 1, 1));
            let days = history
                .weeks
                .iter()
                .flat_map(|week| week.days.iter().flatten())
                .count();
            assert_eq!(days, 366, "year {year}");
            let last = history.weeks[53].days;
            assert_eq!(last[0].unwrap().date, date(year, 12, 31));
            assert!(last[1..].iter().all(Option::is_none));
        }
    }

    #[test]
    fn week_aria_names_each_endpoint_with_its_own_month_and_year() {
        let es = mirk_i18n::Locale::Es.translate();
        let en = mirk_i18n::Locale::En.translate();

        let cross_month = date(2026, 4, 1);
        assert_eq!(
            format_week_aria(cross_month, &es),
            "Días de la semana del 30 de marzo al 5 de abril"
        );
        assert_eq!(
            format_week_aria(cross_month, &en),
            "Days of the week from March 30 to April 5"
        );

        let cross_year = date(2025, 12, 31);
        assert_eq!(
            format_week_aria(cross_year, &es),
            "Días de la semana del 29 de diciembre de 2025 al 4 de enero de 2026"
        );
        assert_eq!(
            format_week_aria(cross_year, &en),
            "Days of the week from December 29, 2025 to January 4, 2026"
        );
    }

    #[test]
    fn flags_days_after_today_as_future() {
        let zone = FixedZone(0);
        let history = build_history(2024, date(2024, 1, 10), &[], &[], &zone);
        assert!(!cell(&history, date(2024, 1, 10)).future);
        assert!(cell(&history, date(2024, 1, 11)).future);
        assert!(!cell(&history, date(2024, 1, 1)).future);
    }

    #[test]
    fn an_empty_year_is_a_full_grid_of_level_zero_days_and_empty_logs() {
        let zone = FixedZone(0);
        let history = build_history(2024, date(2024, 12, 31), &[], &[], &zone);
        let days: Vec<DayCell> = history
            .weeks
            .iter()
            .flat_map(|week| week.days.iter().flatten().copied())
            .collect();
        assert_eq!(days.len(), 366);
        assert!(days.iter().all(|cell| {
            cell.pages == 0 && cell.time_ms == 0 && cell.level == 0 && !cell.external_only
        }));
        let log = history.day_log(date(2024, 4, 10));
        assert_eq!(
            log,
            DayLog {
                date: date(2024, 4, 10),
                pages: 0,
                time_ms: 0,
                entries: Vec::new(),
            }
        );
    }

    #[test]
    fn fetch_window_is_two_conservative_days_around_the_utc_year() {
        let (from, to) = fetch_window_secs(2024);
        assert_eq!(from, utc(2024, 1, 1, 0, 0, 0) - 2 * 86_400);
        assert_eq!(to, utc(2025, 1, 1, 0, 0, 0) + 2 * 86_400);
    }

    #[test]
    fn week_dates_walk_monday_to_sunday_across_month_and_year_boundaries() {
        assert_eq!(
            week_dates(date(2026, 4, 10)),
            [
                date(2026, 4, 6),
                date(2026, 4, 7),
                date(2026, 4, 8),
                date(2026, 4, 9),
                date(2026, 4, 10),
                date(2026, 4, 11),
                date(2026, 4, 12),
            ]
        );
        assert_eq!(weekday_index(date(2026, 4, 6)), 0);
        assert_eq!(weekday_index(date(2026, 4, 12)), 6);
        let first_week = week_dates(date(2026, 1, 1));
        assert_eq!(first_week[0], date(2025, 12, 29));
        assert_eq!(first_week[3], date(2026, 1, 1));
        assert_eq!(first_week[6], date(2026, 1, 4));
        let last_week = week_dates(date(2024, 12, 31));
        assert_eq!(last_week[0], date(2024, 12, 30));
        assert_eq!(last_week[6], date(2025, 1, 5));
    }

    #[test]
    fn month_columns_place_each_month_at_the_week_where_it_begins() {
        assert_eq!(
            month_columns(2026),
            [
                (1, 0),
                (2, 4),
                (3, 8),
                (4, 13),
                (5, 17),
                (6, 22),
                (7, 26),
                (8, 30),
                (9, 35),
                (10, 39),
                (11, 43),
                (12, 48),
            ]
        );
    }

    #[test]
    fn formats_dates_weeks_durations_and_empty_states_in_both_languages() {
        let es = mirk_i18n::Locale::Es.translate();
        let en = mirk_i18n::Locale::En.translate();
        let april_10 = date(2026, 4, 10);
        let april_8 = date(2026, 4, 8);

        assert_eq!(
            format_week_heading(april_10, &es),
            "Semana de lectura · Abril"
        );
        assert_eq!(format_week_heading(april_10, &en), "Reading week · April");
        assert_eq!(format_weekday_date(april_10, &es), "Viernes 10 de abril");
        assert_eq!(format_weekday_date(april_10, &en), "Friday, April 10");
        assert_eq!(
            format_week_aria(april_10, &es),
            "Días de la semana del 6 al 12 de abril"
        );
        assert_eq!(
            format_entry_meta(april_10, 16, &es),
            "10 de abril · 16 páginas"
        );
        assert_eq!(format_entry_meta(april_10, 1, &en), "April 10 · 1 page");
        assert_eq!(
            format_empty_day_line(april_8, &es),
            "Sin lecturas el 8 de abril."
        );
        assert_eq!(
            format_empty_day_line(april_8, &en),
            "No reading on April 8."
        );

        assert_eq!(format_duration(45 * 60_000, &es), "45 min");
        assert_eq!(format_duration(65 * 60_000, &es), "1 h 5 min");
        assert_eq!(format_duration(60 * 60_000, &es), "1 h");
        assert_eq!(format_duration(0, &es), "0 min");

        let read_cell = DayCell {
            date: april_10,
            pages: 23,
            time_ms: 45 * 60_000,
            level: 2,
            external_only: false,
            future: false,
        };
        assert_eq!(
            format_day_tooltip(&read_cell, &es),
            "10 de abril · 23 páginas · 45 min"
        );
        assert_eq!(
            format_day_tooltip(&read_cell, &en),
            "April 10 · 23 pages · 45 min"
        );
        let external_cell = DayCell {
            date: date(2026, 3, 2),
            pages: 0,
            time_ms: 0,
            level: 0,
            external_only: true,
            future: false,
        };
        assert_eq!(
            format_day_tooltip(&external_cell, &es),
            "2 de marzo · Leído en otro lector"
        );
        let empty_cell = DayCell {
            date: april_8,
            pages: 0,
            time_ms: 0,
            level: 0,
            external_only: false,
            future: false,
        };
        assert_eq!(
            format_day_tooltip(&empty_cell, &es),
            "8 de abril · Sin lecturas"
        );

        let read_log = DayLog {
            date: april_10,
            pages: 23,
            time_ms: 45 * 60_000,
            entries: vec![DayEntry {
                doc_id: 1,
                kind: DayEntryKind::Native {
                    pages: 23,
                    page_numbers: vec![12, 13],
                },
            }],
        };
        assert_eq!(format_day_stat(&read_log, &es), "23 páginas · 45 min");
        let external_log = DayLog {
            date: date(2026, 3, 2),
            pages: 0,
            time_ms: 0,
            entries: vec![DayEntry {
                doc_id: 2,
                kind: DayEntryKind::External,
            }],
        };
        assert_eq!(format_day_stat(&external_log, &es), "Sin páginas");
        assert_eq!(
            format_day_stat(&empty_cell_log(april_8), &es),
            "Sin lecturas"
        );
    }

    fn empty_cell_log(date: LocalDate) -> DayLog {
        DayLog {
            date,
            pages: 0,
            time_ms: 0,
            entries: Vec::new(),
        }
    }

    #[test]
    fn has_readings_is_false_only_when_nothing_was_read_or_recorded_externally() {
        let zone = FixedZone(0);
        let empty = build_history(2026, date(2026, 12, 31), &[], &[], &zone);
        assert!(!empty.has_readings());

        let visits = [visit(1, 1, 0, utc(2026, 4, 10, 12, 0, 0), 1_000)];
        let read = build_history(2026, date(2026, 12, 31), &visits, &[], &zone);
        assert!(read.has_readings());

        let external_only = build_history(
            2026,
            date(2026, 12, 31),
            &[],
            &[external(1, utc(2026, 3, 2, 12, 0, 0))],
            &zone,
        );
        assert!(external_only.has_readings());
    }
}
