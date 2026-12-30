# Reading history — the Historial screen, its day log and the year calendar

Status: **implemented on `feat/reading-history`**, not merged or delivered. Owner decisions taken in the app form «Historial de lectura — decisiones»
(see L4). The built-in reader already records `reading_sessions` and `page_visits` (schema V12; current
V15), and `progress.read_at` records when an external viewer observed reading. This feature is a read
layer plus one screen: no migration, no new writes, nothing stored.

## Specs

- **S1** — A new top-level screen «Historial» lives in the rail. Owner: *"Pantalla propia «Historial» en el rail"*.
  It plugs into `Screen`/`SCREENS` and its hashes, the rail icon and label, the render arm, and the i18n
  `nav.*` keys; the other three screens and their routes are unchanged. The landing's card titles it
  "Historial de lectura" and promises "Volvé a lo que leíste cada día."; that is marketing copy in
  voseo and is not pasted into the app (see S10).
- **S2** — A page counts as read for a day when it was visible at least ~1 s that day. Owner:
  *"Página visible al menos ~1 s"*. Rule: for a local day D and a document, page p counts when the sum of
  `page_visits.visible_ms` over the rows of that (document, page) whose `observed_at` falls inside D is
  ≥ 1000 ms. Pages counted for (document, D) are the distinct pages meeting that rule; revisits add to
  the page's time and do not count twice. Only built-in-reader visits exist in `page_visits`; they are
  written when the reading session finishes (reader closed, window hidden to tray, app quit). Sessions
  and visits recorded before this feature, or after it ships, all count — no backfill is invented.
- **S3** — A day's log lists one entry per document with pages counted that day: cover, title, and
  "N páginas" in the landing's shape *"10 de abril · 16 páginas"*. The selected day is shown as a week
  strip of seven day buttons, Monday to Sunday, with the landing's weekday labels
  "Lun Mar Mié Jue Vie Sáb Dom" and the day numeral, headed like "Tu semana de lectura · Abril" in
  app Spanish. Entries are ordered by the day's most recent visit first. The strip opens on today and
  selecting a heatmap cell selects that day, showing its week in the strip.
- **S4** — The screen carries a calendar like GitHub's commit history. Owner: *"un calendario similar al
  historial de commits de GitHub"* and *"Año calendario actual (enero–diciembre)"*. One cell per day,
  columns are weeks Monday–Sunday, covering the current calendar year (Jan 1 – Dec 31, local time),
  month names above the grid; every day of the year stays present, so a common year spans 53 week
  columns (and most leap years too), and a leap year that begins on Sunday spans 54 (e.g. 2012 or
  2040); future days and days with nothing read are empty cells; a day cell selects that day (S3).
- **S5** — Heatmap intensity is pages counted under S2, in four fixed levels — 1–9, 10–24, 25–49, 50+ —
  never scaled relative to the year's maximum. Tooltip of a day shows its local date, pages read, and
  reading time. Owner: *"Páginas para el color y tiempo en el tooltip"*. Time of a day = sum of
  `visible_ms` over visits whose `observed_at` falls in that day, shown in minutes/hours; a visit that
  spans local midnight attributes to the day of its `observed_at`, and `reading_sessions.active_ms` is
  not split by day.
- **S6** — External readings are included without page counts. Owner: *"Sumar read_at como «leído en
  otro lector», sin cantidad de páginas"*. A `progress` row whose source is not native and whose
  `read_at` is non-null appears, on the local day of `read_at`, as an entry for that document labelled
  "Leído en otro lector"; it carries no page count and no time and contributes 0 to its day's intensity
  and time (the day cell may mark it as an external-only day, drawn apart from the four levels). When a
  document has a native reading that same day, the native entry stands and the external one is
  omitted, so each document appears at most once per day. Native progress rows are covered by
  `page_visits` and are never listed through `read_at`; manual rows carry no `read_at`.
- **S7** — Days are local-time days and the year is the local calendar year. Local-date conversion is
  one helper; the workspace has no date crate and an external one is not added for this (libc is
  already a dependency). A visit or read exactly on a local day's first millisecond belongs to that
  day; the screen takes a snapshot when opened and re-reads on the next opening — live refresh is not
  required.
- **S8** — Layering stays one-way and the change is read-only. `mirk-store` gains range reads in the
  schema's stored epoch unit — Unix seconds, half-open `[from_secs, to_secs)` — for page visits over
  a time range and non-native progress rows with `read_at` over a time range; durations
  (`visible_ms`, `active_ms`) stay milliseconds. Per-document methods stay as they are. Local-day grouping, thresholds, counts, levels and the
  external/native merge live in `mirk-ui-model`; the screen is a projection of that model. No schema
  migration, no new table, no stored section state. Existing screens and contracts are untouched.
- **S9** — Empty states are honest: a year with no recorded reading draws the grid with every cell
  empty and one line saying there is nothing yet; a selected day with no entries says so plainly and
  shows no zero-page entry.
- **S10** — Every new string lives in the i18n catalog for en and es. App Spanish follows the neutral
  impersonal style fixed by `odd/tasks/ui-0.3.0.md` S3; the landing's voseo lines are advertising copy.

## Tasks

| ID | Task | Specs | Route | Commit |
| --- | --- | --- | --- | --- |
| T0 | Mockup in `design/v2-screens/` (history boards 16–21): windowed, maximized and states boards reviewed before implementation. | S1–S9 | design | 0a03a62 |
| T1 | Store range reads: page visits between two instants; non-native progress rows with `read_at` between two instants. Tests: inclusive start, exclusive end, native/manual rows filtered out, empty range. | S6, S8 | inline | 788f884 |
| T2 | Aggregation in `mirk-ui-model`: local-day helper, per-day per-document page counts (S2 threshold), day time, four levels, external entries with native-wins merge, year grid buckets. | S2, S5, S6, S7 | inline | 64c1991 |
| T3 | Screen wiring: `Screen::History` and its hash, rail icon and label, render arm, nav keys, empty states. | S1, S9, S10 | inline | a90defa |
| T4 | History screen with the heatmap calendar (columns, month labels, levels, tooltip, click-selects-day), the Mon–Sun strip and the day's entry list with external "Leído en otro lector" rows. | S3, S4, S5, S9 | inline | a90defa |
| T5 | Tests: 999/1000 ms boundary, revisits sum and do not double count, visit crossing midnight, several documents in one day, external-only day and native-wins merge, year boundary (Jan 1 / Dec 31), DST day lengths, week strip alignment, empty year; screen model tests. | S2–S9 | inline | 788f884, 64c1991, a90defa |
| T6 | README: "What you get" mentions the reading history with the heatmap; no other docs change. | S1 | inline | a90defa |

## Open follow-ups (not in this feature)

- Ship-time cleanup of the landing's future card "Historial de lectura" and its demo, and the FAQ copy
  that says the features are not available yet.
- Recordatorios remains the next landing feature; it depends on this history existing.

## Log

- **L1** — *"Cual de las futuras features que promete la landing page seria recomendable comenzar a desarrollar?"*
- **L2** — *"Levanta el canvas, quiero analizarlo. Luego, tenemos que planificar como sera el historial a desarrollar"*
- **L3** — *"Tambien quisiera que en el historial haya un calendario similar al historial de commits de GitHub, me entiendes?"*
- **L4** — App form «Historial de lectura — decisiones» (submitted): «¿Dónde vive el historial?» = «Pantalla propia «Historial» en el rail (recomendado)»; «¿Qué cuenta como página leída?» = «Página visible al menos ~1 s (recomendado)»; «¿Qué hacemos con la lectura anterior al lector integrado?» = «Sumar read_at como «leído en otro lector», sin cantidad de páginas»; «En el calendario tipo GitHub, ¿qué mide la intensidad del día?» = «Páginas para el color y tiempo en el tooltip»; «¿Qué rango muestra el calendario?» = «Año calendario actual (enero–diciembre)».
- **L5** — Evidence (explorer reports, measured in this tree): `reading_sessions` and `page_visits` at
  `crates/mirk-store/src/lib.rs:586-718`, written only by the built-in reader via
  `crates/mirk-app/src/commands.rs:465-511` from `crates/mirk-ui/src/reader.rs:1070-1146`; no per-day
  aggregation exists; `progress` is append-only (`lib.rs:2180-2198`), sources `native`, `manual`,
  provider ids, and external `read_at` comes from the launch sweep and live tracking in
  `crates/mirk-app/src/track.rs:414-486`. `Screen` has three entries
  (`crates/mirk-ui-model/src/screens.rs:12-19`); rail icons at `crates/mirk-ui/src/navbar.rs:24-30`.
  Theme tokens at `crates/mirk-ui/src/theme.rs` (no heatmap palette yet); no date crate in
  `Cargo.toml`; i18n catalogue at `crates/mirk-i18n/src/catalog.rs`.
- **L6** — *"Antes de comenzar la implementacion, hay que desarrollar el mockup para esta nueva pantalla. Arranca"*
- **L7** — Mockup now consolidated in `design/v2-screens/` (history boards 16–21):
  `16-historial-windowed.html` (windowed, 634 × 844), `17-historial-maximizado.html`
  (maximized, 1440 × 900) and `20-historial-confirmaciones.html` (states and cell key, 1280 × 1040).
  Manifest `design/v2-screens/design.json`, linked to this feature. Tokens come
  from `design/system.md` plus a proposed heat ramp derived from `--brand-mid` that implementation
  must add to the theme.
- **L8** — *"Muy bien, los diseños quedaros espectacular, prosigue con la implementacion"*.
- **L9** — Technical correction from implementation evidence: the store's instants are **Unix
  seconds**, not milliseconds (`crates/mirk-ui-model/src/reader_session.rs:16-18`,
  `crates/mirk-app/src/commands.rs:430-433`, `crates/mirk-store/src/lib.rs:845,922`); only
  `visible_ms`/`active_ms` are milliseconds. S8 corrected to read bounds in stored seconds
  `[from_secs, to_secs)`; the store queries take `from_secs`/`to_secs`.
- **L10** — Slice boundary: commit `0a03a62` holds the planning document and the three design boards
  (1058 authored lines because the artboards are self-contained HTML). It is the docs/design slice;
  code work units follow on `feat/reading-history`.
- **L11** — Technical correction from implementation evidence (T2): a Monday-first year grid cannot
  be capped at 53 columns while keeping every day of the year — a leap year starting on Sunday spans
  54 week columns. S4 corrected to state the calendar truth (53 columns in a common year and most
  leap years; 54 in a leap year starting on Sunday). T1 commit `788f884`
  holds the store range reads; T2 commit adds `mirk-ui-model::history`.
- **L12** — Implementation closed on branch `feat/reading-history`: `0a03a62` design + plan, `788f884`
  T1, `64c1991` T2, `a90defa` T3/T4/T5/T6. Checks: `cargo test --workspace` all suites pass (221
  `mirk-ui-model`, 115 `mirk-store`, 41 `mirk-ui`, 7 `mirk-i18n`); `cargo clippy --workspace
  --all-targets -- -D warnings` clean after adding the project's usual
  `#[allow(clippy::too_many_arguments)]` to the day-panel helper; `cargo fmt --all --check` clean.
  Headless capture of the real screen: `/tmp/mirk-history-shots/08-historial.png` (windowed) and
  `09-historial-maximizado.png` (maximized), empty year / English locale. Deviations accepted for
  this slice: GPUI tooltips are hover/long-press (no per-cell keyboard focus or tab traversal, since
  no existing GPUI list here has per-item focus); the selected-cell ring is a 2 px inner border
  rather than an offset outline; `a90defa` is larger than 400 authored lines because route wiring,
  i18n, GPUI view, tests, capture hooks and README are one reviewable screen — publishing may split
  T3 (wiring + i18n) from T4 (screen rendering) into two PR slices. Delivery (push, PR, merge) was
  not requested and remains the owner's decision.
- **L13** — Owner asked to fix the non-blocking review findings (*"Arregla esos errores"*) after the
  five review slices were approved. Fix commit: `format_week_aria` now names each endpoint with its
  own month (and both years when the week crosses a year) via new catalog keys `history.date.longYear`
  and `history.weekAriaSpan` (339 keys), with cross-month and cross-year tests; a 54-column grid test
  covers 2012 and 2040; the windowed and maximized design boards clamp the day tooltip inside the
  viewport; S4/L11 state the 53/54-column truth (the earlier 52-column phrase was wrong — a common
  year already needs 53 Monday-first columns). The level-boundary (9/10, 24/25, 49/50) and day-log
  ordering tests already existed in `history.rs` from T2, so that design-slice note needed no code.
- **L14** — Landing updated before release: the "Historial de lectura" future card was retired; a new
  Historial section after "¿Por qué Mirk?" shows the year heatmap, week strip and day log; the dark
  liquid-glass surface stayed on the Historial board, "Lo que viene" cards and Descarga packages
  (FAQ and "Por qué Mirk" reverted to plain after owner feedback); emphasized headings use
  `--brand`; the whole landing uses the default cursor and blocks text selection; mobile download
  buttons honor the panel with `box-sizing: border-box`. Site `npm run check` and `npm run build`
  pass. Owner approved publishing the release.
