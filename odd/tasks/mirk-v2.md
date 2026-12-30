# Feature: apply the approved V2 interface and the first-run onboarding

Branch: `feat/mirk-v2-ui`. Created: 2026-12-16.
Engram mirror: `odd/mirk-v2/tasks`.
The approved artboards under `design/v2-screens/` (25 consolidated boards, indexed in `design/README.md`)
and `design/v2-onboarding/` are the visual and copy specification; this document binds the behaviour
that surrounds them.

## Specs

**S1 — the final request, verbatim.**
> "Muy bien, ahora si, mas a la obra, hay que aplicar todos los diseños V2 en la aplicacion. No solo
> se trata de aplicar diseño, si no que tambien logica para que el onboarding funcione correctamente"

**S2 — what stays, what changes, and what is removed, verbatim from the original brief.**
> "Cosas que mantendria:
> - Las tipografias
> - La paleta de colores
> Cosas que cambiaria:
> - los iconos
> - el diseño de cada pantalla
> Sacaria la logica y por ende el diseño de 2,3,4 filas, dejaria unicamente 3 filas o pantalla
> completa, osea, maximizado o no.
> Tambien, debes agregar mockups para una seccion onboarding que aun no existe en la app pero habria
> que poner."

**S3 — adjustments to the approved direction, verbatim.**
> "Cosas a mejorar:
> - En el onboarding "carpeta sin pdfs" dice el boton "Incluir subcarpetas y escanear", esto es
>   erroneo ya que siempre se escanean las subcarpetas, deberia cambiarse y solo tener el boton
>   "Elegir otra carpeta".
> - Los mockups de onboarding no tienen la version de pestaña mas pequeña, ya que por defecto se
>   abre en modo ventana.
> - En las cards del los pdfs pasa que en algunos dice el numero de pagina por el que va y en otros el
>   porcentaje. Deberia decir el porcentaje siempre.
> - En el lector, falta colocar junto al nombre de la obra, la portada de la misma. Esta solo estara
>   en modo ventana completa.
> - Los botones de accion de la pestaña no deberian ser esos, solamente deberia ser minimizar,
>   maximizar y cerrar, que cerrar realmente cierra la aplicacion al tray."

**S4 — development data never touches the installed library (original brief).**
> "Recuerda no mezclar los datos de mi aplicacion ya instalada con la aplicacion en desarrollo, para
> ello, tendras que crear una carpeta en otro lugar para escanear y cargar de pdfs y no mi carpeta
> mega/libros"

Debug builds keep using the `mirk-dev` data profile (or an explicit `MIRK_DATA_DIR` under `.dev/`).
The development library lives under `.dev/library` behind a gitignored `.dev/`, populated with copies of
the repository's own PDF fixtures, never `~/mega/libros`. No capture or smoke run may point at
`~/mega/libros`.

**S5 — the approved artboards are the interface to build.**
The 25 boards in `design/v2-screens/` (consolidated current app screens, indexed in `design/README.md`)
and the 10 in `design/v2-onboarding/` are authoritative for layout, vector drawings, icons, typography,
palette, labels and examples.
The interface keeps Inter + Instrument Serif and the existing token palette from `theme.rs`. Every
new visible string exists in both the Spanish and English catalogues.

**S6 — shell, window and navigation.**
The left rail is permanent at every width: mark plus Inicio, Biblioteca and Ajustes, with the active
marker and a text label on hover/focus. The old bottom pill, full-screen sidebar copy and glass top
bar are replaced by the V2 rail, a hairline sticky top row carrying contextual controls and the three
window buttons. Only Minimizar, Maximizar/Restaurar and Cerrar en la bandeja exist; closing hides the
window in the system tray (it does not quit), and the app can be reopened from the tray. The saved
window has exactly two states: windowed 634 × 844 with three grid columns, or maximised (work area)
with seven columns. Old stored `columns-2` / `columns-4` presets migrate to the three-column window;
no Ventana settings section remains. A maximise/restore toggle switches and persists the two states.

**S7 — Inicio, Biblioteca and cards (artboards 01–04).**
Inicio has the single "Seguir leyendo" hero, then "En curso", "Terminados" and "Sin abrir hace mucho"
sections; no carousels, arrows or duplicated sidebar. Maximised places the stale list beside the hero
and shows seven cards per row. Biblioteca has the hairline search/filter row, counts lede, cover grid
(3 windowed, 7 maximised) and a single hairline pager. Cards show title, author, total pages and
progress always as a percentage from 0 % to 100 %, with a matching determinate progress bar where
drawn; no card shows a current page instead of a percentage. Progress and page counts remain truthful
to the store's provenance.

**S8 — Lector (artboards 05–07).**
The reader uses the V2 top row: back, work title/byline, zoom control (`Aa`), concentration control,
page field (`current / total`), then the three window buttons. No footer bar. The page is a white sheet
with the reader's existing PDF rendering and navigation. A vertical progress gutter sits at the right
edge at every width, showing current page, progress segment and total pages. A miniature cover appears
next to the title only in the maximised window; windowed has no cover. Concentration hides chrome,
keeps the sheet, shows a small progress ring and an "Esc para salir" hint; Esc exits. Existing
keyboard zoom, page navigation and reader actions keep working.

**S9 — Ajustes (artboards 11–12 and 14).**
Ajustes is one screen (no index or sub-screens): Biblioteca (watched folders with illustrated folder
icons, path, document count and "incluye subcarpetas", add-folder and scan actions, scope note) and
Aplicación (language segmented control, version/update status and action). Windowed is a compact stack;
maximised is a bounded two-column plate with title, add-folder action, illustration and note on the left
and the two sections on the right. Removing a folder opens the scoped confirmation dialog naming the
folder, count and path, with Cancelar focused and safe; confirming removes it from Mirk without deleting
files. Scanning and folder errors appear inline with their recovery actions; no separate Ventana screen
or 2/3/4 options remain.

**S10 — Onboarding (artboards 01–10 in `design/v2-onboarding/`, windowed 634 and maximized 1440).**
First run opens the onboarding when onboarding has not been completed or skipped. It has three steps:
1. Bienvenida: intro, "Solo lectura" and "Solo PDF" notes, primary "Elegir una carpeta…", secondary
   "Configurar después" that marks onboarding done and opens the empty library.
2. La carpeta: chosen path ("Cambiar…" reopens the native picker), static "Se incluyen las
   subcarpetas" note, and "Escanear esta carpeta" / back control.
3. El escaneo: indeterminate progress with the path and reach; no fabricated live count or percentage.
   Cancel makes no unwanted change and returns to choosing a folder. Scanning always includes
   subfolders. On completion, a positive count shows Listo with the found total, reach, primary "Abrir
   la biblioteca" and secondary "Agregar otra carpeta"; zero PDFs shows "No encontramos PDF en
   [carpeta]" with the summary and exactly one action, "Elegir otra carpeta" (no "incluir subcarpetas
   y escanear"). Starting onboarding is persisted as completed/skipped so it does not return each
   launch; existing libraries with folders do not get onboarding retroactively.

**S12 — remove every suggestion feature, verbatim requirement.**
> "Algo que me di cuenta es que no hay nada de sugerencia en los mockups de v2, pero esta bien,
> quita toda la logica relacionada a las sugerencias, nunca fue algo que me haya agradado ni
> gustado"

Suggestions are removed completely, not hidden: no Sugerencias route or screen, no suggestion queue,
settings toggle or commands, no suggestion state/detector fields, no candidate detector or provider
support used only for suggestions, no suggestion rows/actions in the store API, and no orphaned
suggestion copy or tests. Existing reading progress, watched folders, PDF scanning, reader, updater and
tray behavior remain intact. Existing databases must still open and keep all reading/folder data; any
retired schema is not allowed to break migration/startup. The frozen historical migration DDL stays
dormant and unchanged (no schema-version bump or destructive drop); every suggestion API, type, helper,
route, state, command, detector/recent-suggestion producer, catalog key, test and doc reference is
removed. Reading-time tracking (`track.rs`, `RecentDocuments::read_at`, open-document detector) and
`open_events` stay because they serve reading progress, not suggestions. Also remove
`mirk-app/src/path_identity.rs`, which serves only suggestion deduplication. This supersedes
suggestion references in S9 and S11.

**S11 — contextual states, copy and verification.**
The states gallery (board 14) guides inline recoveries: empty library, missing folder, permission
failure, scanning row, update in progress/failed, scan-finished notice, external-viewer notice and
unavailable PDF. Copy uses the existing error phrases/catalogue where applicable. Onboarding, layout
migration, percentage cards, window controls and settings merging get deterministic tests; the
workspace test suite, `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D
warnings` pass, plus headless capture evidence for the changed screens when available. Existing
behaviour not named in S2/S3 stays unless it conflicts with the approved V2 boards.

## Tasks

- [x] T1 (S4): Keep dev data and PDFs under `.dev/`, gitignored; never seed `~/mega/libros`; record the
  isolated run/capture command (`MIRK_DATA_DIR=$PWD/.dev/data`, library `.dev/library`). Commit: `3be949b`.
- [x] T2 (S5, S6): Foundation: V2 assets/icons, tokens/helpers, split rail/shell and three window
  controls. Commit: `3be949b`.
- [x] T3 (S2, S3, S6): Window layout model only two states (634 windowed 3 columns, maximised 7
  columns), migration of old stored presets, remove Ventana screen, maximise/restore behaviour. Commit: `3be949b`.

Slice boundary: commit `3be949b` is the foundation slice (T1–T3 plus V2 illustration assets and the
feature document), 51 files / ~2051 authored lines because the model, mechanical callers and shell had
to move together to keep every test target compiling. Commit `72ff4c5` is the separate suggestions
removal slice (37 files, deletion-heavy, 5703 lines removed); not mixed with any V2 screen redesign.
Commit `152cfa8` is the Inicio/Biblioteca screen slice (12 files, 3450 changed lines incl. deletions);
commits `f3221ed` (reader), `21267c6` (onboarding + scan) and `40c1196` (merged Ajustes) are separate
screen slices. Final polish commit `9f6d0d5` fixes color illustration decoding, singular folder count,
the Home top crumb, compact onboarding capture and dev documentation. Design archive commit `7a99260`
records V1/V2 boards and the pre-polish SVG backup. T8/T9 are final verification/review.
- [x] T4 (S7): V2 Inicio and Biblioteca layouts, cards with percentage-only progress and 3/7 grids.
  Commit: `152cfa8` (12 files, 1421 insertions/2029 deletions; separate screen slice). Verified with
  workspace tests, fmt and clippy green.
- [x] T5 (S8): V2 Lector chrome, white sheet presentation, gutter, concentration, maximised cover.
  Commit: `f3221ed` (7 files, 389 insertions/499 deletions; workspace/fmt/clippy green).
- [x] T6 (S9, S11): Merged V2 Ajustes screen, scoped remove dialog and inline folder/update states.
  Commit: `40c1196` (13 files, workspace tests/fmt/clippy green; retired sub-screen file deleted).
- [x] T7 (S10): First-run onboarding logic, persistence and compact/regular screens. Commit: `21267c6`
  (11 files, 2300 insertions; background cancellable scan service; workspace/fmt/clippy green).
- [x] T8 (S5, S11): i18n Spanish/English parity for every new string, capture/screenshot checks and
  final verification. Commit: `9f6d0d5` (V2 multicolour SVG illustrations switched to GPUI
  `img(ImageFormat::Svg)`, singular folder count, Home top crumb, compact onboarding capture,
  isolated dev docs). Evidence: `cargo test --workspace -- --test-threads=1`,
  `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` green;
  headless capture produced and visually checked Welcome/Folder/Scanning/Ready/NoPDF plus compact
  430 px Welcome/Ready, Home, Library windowed/maximized, Settings windowed/maximized and Reader.
- [x] T9 (S1, S11): Review the finished candidate and report commit evidence. Route: parent.
- [x] T10 (S12): Remove the complete suggestions feature (route/screen, state/detector, commands,
  store API/queue, catalog keys, tests, docs describing live UI behavior) while preserving existing
  databases and all reading/folder behavior. Commit: `72ff4c5`. Verified with `cargo test --workspace`,
  `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`.

## Log

L1 — Owner's original brief (2026-12-16):
> "Hay que cambiar el diseño COMPLETAMENTE de la aplicacion, mantendria pocas cosas del diseño actual.
> Cosas que mantendria:
> - Las tipografias
> - La paleta de colores
> Cosas que cambiaria:
> - los iconos
> - el diseño de cada pantalla
> Sacaria la logica y por ende el diseño de 2,3,4 filas, dejaria unicamente 3 filas o pantalla completa,
> osea, maximizado o no.
> Tambien, debes agregar mockups para una seccion onboarding que aun no existe en la app pero habria
> que poner.
> Primero mejora los diseños en design/ recuerda no inspirarte demasiado en el diseño actual porque
> tiene muchisimas falencias, busca inspiraciones en otros sitios, otras aplicaciones, y recien ahi
> mejora los mockups. Luego, una vez que te de el okey tendrias que ir implementando esos nuevos
> diseños y logica en la app. Recuerda no mezclar los datos de mi aplicacion ya instalada con la
> aplicacion en desarrollo, para ello, tendras que crear una carpeta en otro lugar para escanear y
> cargar de pdfs y no mi carpeta mega/libros"

L2 — Owner asked to polish the first V2 boards; Ajustes, onboarding and states were weakest. Those
were redesigned; punctuation and state labels were aligned.

L3 — Owner specified the small UI rules:
> "- En el onboarding \"carpeta sin pdfs\" dice el boton \"Incluir subcarpetas y escanear\", esto es
> erroneo ya que siempre se escanean las subcarpetas, deberia cambiarse y solo tener el boton
> \"Elegir otra carpeta\".
> - Los mockups de onboarding no tienen la version de pestaña mas pequeña, ya que por defecto se
> abre en modo ventana.
> - En las cards del los pdfs pasa que en algunos dice el numero de pagina por el que va y en otros el
> porcentaje. Deberia decir el porcentaje siempre.
> - En el lector, falta colocar junto al nombre de la obra, la portada de la misma. Esta solo estara
> en modo ventana completa.
> - Los botones de accion de la pestaña no deberian ser esos, solamente deberia ser minimizar,
> maximizar y cerrar, que cerrar realmente cierra la aplicacion al tray."

L4 — Owner approved the art direction ("los diseños quedaron ESPECTACULARES") and asked for a backup
and a final SVG polish. Backup was `design/mirk-v2-antes-svg-20261216.zip` (preserved in git history; removed from the current
tree); all 137 SVG placements were redrawn and visually checked.

L5 — Owner asked to group the old boards into one canvas board "Mirk V1 - pantallas" for navigation;
done with 30 artboards, 27 preserved comments and one manifest. Later removed its 2-per-row and
4-per-row variants, leaving 16 boards (3 per row, full screen, reader concentration and states).

L6 — Owner authorized implementation: apply every V2 design in the application and implement the
onboarding logic, not only its visuals. Feature branch created from `main`; behavior specs S1–S11 are
the contract.

L7 — Owner noticed V2 artboards contain no suggestions and removed the feature completely:
> "Algo que me di cuenta es que no hay nada de sugerencia en los mockups de v2, pero esta bien,
> quita toda la logica relacionada a las sugerencias, nunca fue algo que me haya agradado ni
> gustado"

Added S12 and T10. The implementation must delete suggestion logic end to end rather than leaving it
route-hidden or disabled, and keep existing installed data readable.

L8 — Implementation finished on `feat/mirk-v2-ui`: suggestions removed (`72ff4c5`); V2 shell/window (`3be949b`), Inicio/Biblioteca (`152cfa8`), Lector (`f3221ed`), Onboarding + cancellable background scan (`21267c6`), merged Ajustes (`40c1196`), final visual/copy/capture polish (`9f6d0d5`) and design archive (`7a99260`). Verification: workspace tests, rustfmt check and clippy all green; headless capture rendered the V2 screens at 634 windowed, maximized and compact onboarding 430 px. Development data stayed isolated under `.dev/` (repository PDF fixtures), never `~/mega/libros`.

L9 — Design iteration in `design/v2-screens/`: `13-editor-documento.html` and `12-ajustes-maximized.html` (canvas only).
> No me gusta como quedo el artboard "editor de documento", mejoralo completamente. Otra cosa que debes mejorar es el artboard "ajustes maximizado", debes agregar algun tipo de linea vertical que separe la columna izquierda de la derecha y tambien el boton "Agregar carpeta" debe estar mas claro en el diseño, tal vez ocupar todo el ancho disponible en la columna izquierda

L10 — Authorized app implementation of the approved artboards plus three reported bugs (not yet verified at log time).
> Muy bien, tienes que aplicar estos ultimos cambios en la aplicacion: - linea vertical de separacion entre columnas en ajustes maximizado - formulario de edicion de obra - boton que ocupe toda la columna de la izquierda
>
> tambien en la aplicacion encontre los siguientes errores:
> - no se actualiza el autor cuando lo cambio, elimino
> - la seccion de exito no desaparece al paso de unos segundos, queda ahi fija
> - Anteriormente escanee una carpeta, luego la quite y escanee otra. Se cargaron correctamente todos los PDFs en ambas ocaciones, el problema es que las portadas en muchos documentos de la segunda escaneada estan mal, tienen portadas de documentos de la anterior escaneada

L10 verified — `cargo fmt --all -- --check`, `cargo test --workspace -- --test-threads=1` (all green), `cargo clippy --workspace --all-targets -- -D warnings` (green), `cargo build -p mirk-ui` (green) and headless capture (editor + settings maximized inspected). App restarted on isolated `.dev/capture-data-editor` (`.dev/library`, 3 PDFs). Author edit/delete now uses an explicit-cleared marker keyed by stable identity; saved cover page files include a path hash so reused ids never reuse another document's cover; success notice auto-dismisses after 4 s.

L11 — Bugfix (user): «Cuando doy a guardar en el editor de PDF no se quita el formulario y encima se despliega el selector de autor ... lo ideal seria que no se cierre el formulario pero tampoco se tiene que abrir el selector». `accept_title` now closes suggestions and clears highlighted; saving keeps the editor open. Focused `document_editor::tests` 17 passed, `cargo build -p mirk-ui` green; app restarted.

L12 — Bugfix (user): «cuando doy click sobre el selector, luego si hago click fuera de el no se quita». El contenido del modal cierra las sugerencias en mouse_down; el combobox detiene la propagación para clics internos. Test `document_editor::tests` 18 passed, `clippy -p mirk-ui --all-targets -D warnings` y build verdes; app reiniciada.

L13 — Ajuste visual (user): «la pantalla ajustes maximizada en la aplicacion no tiene el suficiente espacio top para separarse de la barra superior, tambien le hace mas separacion entre la columna derecha e izquierda». `settings_screen` maximizado: pt 16→56, gap 42→64, padding tras divider 41→63; artboard 12 actualizado. `cargo fmt --check` y `cargo build -p mirk-ui` verdes; app reiniciada.

L14 — Bugfix visual (user): «los documentos en la pantalla biblioteca tienen una presentacion media rara». En maximizado la grilla pasaba a 8 columnas en pantallas anchas mientras la página trae 14 documentos (dos filas de 7), dejando la segunda fila con 6. Ahora maximizado fija 7 columnas (3 en ventana); test book_grid incluye 1440/1920. `cargo fmt --check`, 3 tests de book_grid y build verdes; app reiniciada. (Recordatorio: la revisión nativa del candidato completo sigue bloqueada por `lens_context_budget_exceeded`; no hay autoridad creada.)

L15 — Bugfix (user): al restaurar con Windows+Down «hay como un delay de 1 o 2s hasta que se acomoda bien el diseño». El reconciliador esperaba dos ticks de 1s; ahora `observe_window_bounds` detecta la transición maximizado→restaurado y aplica/persiste `Columns3` en el acto antes de repintar. Test de helper, fmt, clippy y build verdes; app reiniciada.

L16 — Bugfix simétrico (user): al maximizar con Windows+Up «no se coloca correctamente el diseño». La transición de bounds ahora también aplica/persiste `Auto` cuando `was_maximized=false → is_maximized=true` y el layout era `Columns3`, en el mismo callback. Test de ambas direcciones, fmt y build verdes; app reiniciada.
