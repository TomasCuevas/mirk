# Reading history polish — per-page reading time, clear and backups

Status: implementing on `feat/reading-history-polish`. Supersedes the fixed 1 s page rule of
`odd/tasks/reading-history.md` S2/S5 and adds the first write paths to the history feature.

## Specs

- **S1** — A page counts as read only after enough time for that page, not after a fixed 1 s. Owner:
  *"no tiene sentido que una persona pueda leer 1 pagina en 1s. Debe haber algun tipo de calculo
  del tiempo minimo para marcar una pagina como leida y sumarla al historial"* and *"Se debe
  calcular un tiempo minimo de lectura dependiendo la pagina en si"*. For every visit to page `p`,
  `mirk-scan` extracts the page text with pdfium and counts words (whitespace-separated tokens with
  at least one alphanumeric character). `required_ms = max(2000, ceil(words * 60_000 / 600))`:
  600 words per minute (scanning speed), 2 s floor. Empty text, an extraction failure or an unavailable pdfium
  library falls back to the 2 s floor; a visit is never dropped because extraction failed. The
  required time is stored with the visit (`page_visits.required_ms`) so the history read layer does
  not reopen PDFs; legacy rows with `NULL` use the floor. A page counts for `(document, local day)`
  when the sum of `visible_ms` over its visits that day is at least the `required_ms` of the latest
  visit (latest `observed_at`, then row id), so recalibrating the formula applies on the next read;
  it counts once per day. A day's time is the sum of `visible_ms` over visits whose page counted
  that day: visits to uncounted pages contribute neither a page nor time.
- **S2** — The reader computes the page's required time lazily on its existing background PDF
  worker when a page becomes current, never by opening every page upfront on the UI thread. The
  value reaches the current visit; when the page has already been left or the worker has not
  answered, the floor applies. The saved resume page is clamped to `0..page_count-1` before it is
  reported as the opening visit, so an out-of-range position cannot create a bogus visit.
- **S3** — The History screen can clear the history or keep/manage backup copies. Owner: *"Se
  tendria que poder limpiar el historial y comenzar de 0, o por lo menos, limpiar pero a la vez
  guarda la copia de seguridad, permitiendo varias copias"* and selected "Copia automática + gestor
  en Historial (recomendado)". Clearing always creates a timestamped JSON backup first; if the
  backup fails, nothing is cleared. Multiple backups are kept in `<data_dir>/history-backups/` with
  unique names, written atomically (temp file + rename). Clearing is one transaction that removes
  native reading sessions (visits cascade) and external reading history; reading positions, zoom,
  library, folders and settings are untouched. Restore validates the backup before mutating
  anything, then **merges** the backup into the current history in one transaction: it never deletes
  or overwrites current sessions, visits or external readings. Missing backup sessions/visits and
  external readings are inserted and identical entries already present are reused/skipped, so a
  repeated restore is idempotent; documents are matched by stable identity (file id or content
  hash), missing documents are skipped and reported. Restoring never creates an automatic backup
  (merge cannot lose history); only clearing creates one. Deleting a backup removes only that
  backup file after confirmation. Backup JSON is versioned and self-contained; restoring a corrupt
  or unsupported backup leaves both history and backups intact. Owner: *"Al restaurar lo borrado,
  se quito lo que habia leido despues de lo que habia borrado. Hay que \"mergear\" los dos
  correctamente. Siempre hay que garantizar que no se borre en ningun caso los elementos del
  historial, a menos que el usuario de en limpiar historial."*
- **S4** — External readings are stored in their own `external_readings` table (document, source,
  confidence, `read_at`, cascading when a document is forgotten). V16 backfills it from existing
  non-native `progress` rows with `read_at`, and `record_progress` mirrors new external readings
  into it, so clearing or restoring history never alters `progress` positions or their ordering.
  History reads external entries from this table. The native-wins rule is unchanged: a document
  with at least one counted native page on a day keeps the native entry and omits the external one;
  a document with only uncounted native visits can still show its external entry.
- **S5** — The History screen gets header actions for clearing and for the backup manager, with
  confirmation modals that default to cancel on Escape; the manager lists backups newest first with
  date and counts, and offers restore (merge) and delete per backup plus an empty state. After
  clear, restore or delete the screen refreshes its snapshot and backup list; errors are shown
  inline and never claim success. All new copy lives in the en/es i18n catalog. Existing empty
  states stay honest; below-threshold visits no longer create a zero-page day with time.
- **S6** — Edge cases: midnight remains attributed to the local day of `observed_at` (not split);
  DST and timezone changes keep using the existing local-date helper; future days stay hidden;
  external-only days remain marked; a missing library document is skipped by the screen as before;
  a clear/restore never changes reading positions or zoom; SQLite schema V16 migration is
  idempotent and preserves the exact-shape reading-table guard. Tests cover the word formula
  (floor, boundary, longer pages, empty text/fallback), jumps/rapid scroll not counting, day time
  only for counted pages, visible_ms/required_ms exact boundary, legacy NULL required rows, V15 to
  V16 migration and fresh V16, backup round-trip after clear, multiple backups, restore replacing
  history, corrupt backup leaving state untouched, missing-document restore, and positions
  preserved.
- **S7** — Mockups before UI implementation. Owner: *"Recuerda SIEMPRE hacer primeros los mockups de los diseños, cuando te doy el ok recien ahi implementa en la aplicacion"*. New History UI surfaces (header actions, clear confirmation, backup manager, restore/delete confirmations) are first designed as artboards under `design/v2-screens/` (history boards 16–21), linked here and opened on the canvas; no UI implementation is kept in the app until the owner approves the mockup. Backend work (S1–S4, S6 store/reader/model) is independent and may proceed meanwhile.

## Tasks

| ID | Task | Specs | Route | Commit |
| --- | --- | --- | --- | --- |
| T0 | Design mockups in `design/v2-screens/` (history boards 16–21: options menu, backup manager and confirmations) and owner approval before T6. | S3, S5, S7 | design | final docs slice |
| T1 | Store V16: nullable `page_visits.required_ms`, `external_readings` table + backfill + mirror on `record_progress`, reads updated, exact-shape guard and migration tests. | S1, S4, S6 | inline | `000bc39` |
| T2 | `mirk-scan` page reading time: pdfium text extraction, word count, formula constants, floor/fallback and tests. | S1, S2 | inline | `56ebc44`, `6daf773` |
| T3 | Reader/session/commands pipeline: lazy per-page time on background worker, attach to current visit, legacy/None fallback, clamp resume page; tests. | S2, S6 | inline | `16d9fb8`, `0584aaf` |
| T4 | History model: per-visit required_ms aggregation, no time from uncounted pages, external table read, tests updated and added. | S1, S4, S6 | inline | `16d9fb8`, `edaa5b0` |
| T5 | Backup/clear store operations: JSON version 1, atomic multi-backup folder, clear transaction, restore merge/validation, list/delete; tests. | S3, S4, S6 | inline | `371e778`, `0101143` |
| T6 | History UI: `⋯` options menu, backup manager modal, confirmations, refresh/errors, i18n and shell wiring; tests. | S3, S5, S6, S7 | design → inline | `9be3377`, `90af186`, `edaa5b0` |
| T7 | Docs/evidence: README, feature log, full checks and work-unit commits. | S1–S7 | inline | final docs slice |

## Log

- **L1** — *"Ahora hay que pulir aun mas el historial, hay edge cases que hay que pulir y mejorar:

  - Si una persona estaba leyendo un pdf sin mirk y luego abre el pdf en mirk, pero en mirk (por alguna extraña razon que no concierne aqui) no se abre en la pagina que la persona estaba, no tiene sentido que se cuenten como leidas todas las paginas que el usuario se desplaza hasta llegar a la pagina donde estaba. Me explico? Osea, no tiene sentido que una persona pueda leer 1 pagina en 1s. Debe haber algun tipo de calculo del tiempo minimo para marcar una pagina como leida y sumarla al historial.
  - Se tendria que poder limpiar el historial y comenzar de 0, o por lo menos, limpiar pero a la vez guarda la copia de seguridad, permitiendo varias copias.
  - Analiza otros tipos de edge cases que podrian faltar"*
- **L2** — App answers: minimum time = *(custom)* "Se debe calcular un tiempo minimo de lectura dependiendo la pagina en si"; clear/backups = "Copia automática + gestor en Historial (recomendado)".
- **L3** — Exploration evidence (explorer reports, measured in this tree): current threshold is fixed `PAGE_MIN_VISIBLE_MS = 1000` in `mirk-ui-model/src/history.rs`; day time includes below-threshold visits; fit-width scrolling reports intermediate page visits; resume page is not clamped; no delete/backup API exists; native history is `reading_sessions`/`page_visits`, external entries are `progress.read_at`; V15 current schema, reading-table guard is byte-exact; `pdfium-render` 0.8.37 exposes `PdfPage::text()`/`PdfPageText` ungated with the global thread-safe lock; `mirk-scan` already owns pdfium page functions; app data dir and SQLite path live in `mirk-store`; `serde`/`serde_json` are already workspace dependencies; History has no header actions and Settings' `Modal`/removal pattern is the confirmation precedent; i18n has 342 keys pinned by tests.
- **L4** — Spec decisions owned here (not from a current user quote): formula constants 600 words/min (scanning speed) and 2 s floor; legacy `NULL` required rows use the floor; backup format v1 JSON in `<data_dir>/history-backups/`; external readings move to a dedicated V16 table so clear/restore cannot disturb `progress` order; restore matches documents by stable identity and skips missing ones.
- **L5** — Owner correction after T6 started: *"Recuerda SIEMPRE hacer primeros los mockups de los diseños, cuando te doy el ok recien ahi implementa en la aplicacion"*. T6 UI edits were reverted to keep the app untouched; T6 is blocked until the T0 mockup is approved. S7 and T0 added; backend T1–T5 remain.
- **L6** — Mockup T0 written (hoy en `design/v2-screens/`): `16-historial-windowed.html` (ventana, acciones en cabecera), `19-historial-copias.html` (gestor de copias en ventana), `20-historial-confirmaciones.html` (limpiar/restaurar/borrar, vacío, aviso y error) and `17-historial-maximizado.html` (maximizado). Manifest linked to this feature; awaiting owner approval before T6 resumes.
- **L7** — Owner feedback on T0: *"No me gusta la posicion de los botones de copias y limpiar historial. Deben estar en otro lugar, no tan principales."* Moved both actions out of the header to a discreet footer at the bottom of the History content (`history-footer` quiet actions) across 01/02/04; 03 header actions removed. Mockups refreshed on the canvas.
- **L8** — Owner feedback on T0: *"No, aun sigue sin gustarme. Siento que deberia haber un menu de opciones que al expandirse esten ahi las opciones de copia, limpiar y futuras opciones que podria haber sobre el historial"*. Replaced the footer with a quiet `⋯` options trigger in the History header; expanded popover menu holds "Copias del historial" and "Limpiar historial", with future actions extensible above the separator. Artboards renumbered to 01/02-menu-opciones/03-gestor-copias/04-confirmaciones/05-maximizado; manifest and canvas refreshed.
- **L9** — Owner approved the mockup and T6 implementation started: chosen artboard `design/v2-screens/16-historial-windowed.html`; 18-historial-menu, 19-historial-copias, 20-historial-confirmaciones and 17-historial-maximizado are the approved states of the same design, not alternatives. Handoff recorded in canvas; T6 reopened as in progress.
- **L10** — T6 implemented in the approved `⋯` menu shape: quiet trigger in the History header, popover with "Copias del historial" and divider-separated danger "Limpiar historial" (extensible entry table), backup manager newest-first with counts and Restaurar/Borrar/Cerrar, clear/restore/delete confirmations with safe Cancel focus and Escape/backdrop cancel, inline success/error notices including skipped-doc reporting, refresh after actions, i18n key count at 383. Focused tests: `mirk-i18n` 8, `mirk-ui-model` 235, `mirk-ui` 181. Canvas handoff marked implemented.
- **L11** — Full checks: `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` exit 0 (after fixing `div_ceil` and a test type alias); `cargo test --workspace` exit 0; `cargo check -p mirk-ui --features x11` exit 0; `scripts/version-sync.sh --check` clean. Work-unit commits on `feat/reading-history-polish`: `bfda9b2` T2 scan, `477331c` T1+T5 store, `89e5a38` T3/T4 reader+model, `82e83ab` i18n/screens, `4080bb8` T6 UI; final docs slice holds README, mockups and this record. Slice boundary recorded per commit prompt: 5407 authored changed lines across the five code commits (test-heavy, not ~400-line slices); delivery shape (push/PR/merge) remains the owner's decision and was not requested.
- **L12** — Owner feedback after testing the dev app: *"No me aparecen las opciones en historial para borrar, guardar y demas."* and *"Tienes que mejorar la distancia de la barra superior con el titulo/contenido de cada pantalla... pasa en las pantallas Inicio, Biblioteca y Historial. Solo esta bien en Ajustes."* Root cause of missing menu: new SVG constants in `history_screen.rs` used escaped quotes inside raw byte strings, so the `⋯` trigger rendered no icon. Fixed all five SVG constants. Spacing: non-Settings screens no longer match Ajustes; central scroller uses 12 px windowed / 24 px maximized for Inicio, Biblioteca and Historial (Ajustes keeps its own 8+inner padding). Owner then rejected the modal visual: *"El diseño del modal es horrible"*. New modal mockup (now consolidated in `design/v2-screens/` boards 19 and 20) plus updated boards: icon badge, serif title, callout for backup/unchanged info, separated footer, solid danger/primary buttons; awaiting owner approval before UI modal implementation. App rebuilt and relaunched for testing.
- **L13** — Owner approved the modal redesign. Implemented in `history_screen.rs`/`screens.rs`/catalog: shared modal chrome with tinted icon badge, eyebrow, serif title, callouts, separated footer, solid danger/primary buttons, quiet transparent danger Borrar, bordered empty-backups callout; icons regression test; 386 i18n keys. Design comments resolved: quiet Borrar visible in `03-gestor-copias.html`; empty state wrapped in callout in `04-confirmaciones.html`; duplicate `06-modal-limpieza.html` removed (04 is the single modal reference). Tests: i18n 8, ui-model 235, mirk-ui 183. App rebuilt/relaunched (PID 34993).
- **L14** — Owner correction after testing restore: *"Al restaurar lo borrado, se quito lo que habia leido despues de lo que habia borrado. Hay que \"mergear\" los dos correctamente. Siempre hay que garantizar que no se borre en ningun caso los elementos del historial, a menos que el usuario de en limpiar historial."* S3/S5 updated: restore now merges additively and idempotently, never deleting current history; only clear deletes history. Restore no longer auto-backs up (merge cannot lose data); clear still backs up first. Mockups 03/04 copy updated before implementation.
- **L15** — Owner approved recalibrating the page minimum to scanning speed after seeing pages 2/3 of Viaje al centro de la tierra: *"Si, aplica la formula esa velocidad"*. S1 now uses `required_ms = max(2000, ceil(words * 60_000 / 600))` (600 wpm, 2 s floor): 20 words floors at 2 000 ms, 21 words crosses at 2 100 ms, 600 words is 60 000 ms. Existing legacy rows keep their stored `required_ms`; aggregation uses the latest visit's requirement (by observed_at,row id) so a new visit under the new formula takes effect immediately without waiting for the next day, while time still sums all visits for the counted page.
- **L16** — Reader progress-line fix: gutter now sits 26 px beside the visible sheet when the sheet is narrower than the column, clamped to the column edge in fit-width/overwide; reader tests 37 passed, app relaunched. New owner request: *"En el historial, te dice que haz leido x paginas de un libro, pero no hay forma de saber que paginas de ese libro son"*. Mockup added at `design/v2-screens/21-historial-paginas.html`: native day-log rows get a Ver páginas toggle expanding counted page ranges ("12–21", "24–27", "30–31"); external rows have no toggle. Awaiting owner approval before implementation.
- **L17** — Owner approved `06-paginas-leidas.html` (T8). Implement modeled counted page numbers/ranges per native day entry, expandable Ver páginas toggle with range chips, en/es copy; app rebuilt/relaunched after implementation.

- **L18** — Final verification after all approved follow-ups: `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` exit 0; `cargo test --workspace` exit 0; `cargo check -p mirk-ui --features x11` exit 0; `scripts/version-sync.sh --check` clean. Final local commit sequence: earlier pre-split hashes in L11/L14 are superseded by the final slices `56ebc44` scan formula, `371e778` store backups, `16d9fb8` reader/model, `9be3377` i18n copy, `90af186` history menu UI, `1132317` + `11a50ad` history design, `6daf773` 600 wpm threshold, `0101143` restore merge, `edaa5b0` history modal/page-ranges UI, `0584aaf` reader bar/title/popovers, plus final docs slice. Slice boundary recorded per commit prompt; delivery shape (push/PR/merge) remains the owner's decision and was not requested.

- **L19** — Native review of the store restore slice (`review-a7ac6f39e81d2d83`, lineage 1 escalated after validator rejected the first correction) found and fixed three issues: external confidence dedupe now canonicalizes both sides through `Confidence`; identical-metadata sessions now match by visit-content subset and preserve session associations (R1-1), with visit multiplicities retained. Final slice `553d1a8` carries the fix. Targeted validator approved the correction and acknowledgment burned approved authority (`native-approved-acknowledgement-completed`). Full accumulated branch start still exceeds native lens context budget (provider stop, no authority created); individual slices assessed as medium/under_budget had no review due, while the high-risk store slice was reviewed explicitly. Final verification after fix: fmt clean, clippy `-D warnings` exit 0, full workspace tests exit 0, x11 check exit 0, version-sync clean.
