# UI 0.3.0 — the approved boards, in the application

Approved designs live in `design/`: `settings/` (the index), `settings-library/`, `settings-window/`,
`settings-app/` (the sub-screens), `inicio/`, `library/`, `pdf-reader-responsive/`, `estados/`. This
document is the contract for turning them into code, slice by slice.

## Specs

- **S1** — Ajustes is an index of three cards, each with an icon, a title and one line, and each card opens its sub-screen. Owner: *"Tienes que volver a mostrar tarjetas que naveguen hacia la subpantalla de ajustes de esa seccion. Cada card debe tener un icono, un titulo y una breve descripcion"*.
- **S2** — The **Lectura** section does not exist. Owner: *"siento que no es necesario el apartado 'Lectura' en los ajustes. No tiene sentido que este eso, no aporta nada al usuario y lo pierde"*. Its component, its route, its keys and its tests go with it; the providers keep running in the backend, the interface simply stops listing them.
- **S3** — The application speaks in **neutral impersonal** Spanish: it names the thing, not the reader. Decided against voseo and usted after counting 448 catalogue strings (445 impersonal). No new string conjugates at the reader.
- **S4** — Biblioteca sub-screen: the back control, the title, a card of watched folders (a row per folder: path, document count, scope, remove) and a card to scan, side by side once there is room, with ONE line of reach at the bottom. Board: `design/settings-library/`.
- **S5** — Ventana sub-screen: four options, each drawn with the window it produces (2/3/4 per row and full screen with its rail); the current one carries the fill, a check and "En uso". Board: `design/settings-window/`.
- **S6** — Aplicación sub-screen: one card with three rows — language as a segmented control, installed version as a value, updates as state plus its action. Board: `design/settings-app/`.
- **S7** — The update mark stays on the Aplicación card of the index, announced with `settings.update.dot`: the notice opens once per version, so the mark is the only trace left after a refusal.
- **S8** — Error copy comes from `odd/tasks/error-phrases.md`; no screen invents a sentence for a failure (that is slice C, but the rule binds from here).

## Specs (continued)

- **S9** — Biblioteca opens with the work in progress: the document last read, its page and its percentage, with one way to continue, and a short row of recently opened works above the grid. Board: `design/library/01-library-2.html`. Owner: *"Falto agregarle la seccion continuar viendo y las obras recientes"*.
- **S10** — The reader keeps ONE bar carrying the work (back, cover, title, page chip, window controls) and holds the view controls in the footer (zoom, full screen, progress); the vertical page gutter appears only at four per row and full screen. Boards: `design/pdf-reader-responsive/01..04`. Owner: *"el lector falta pulir y aplicar los nuevos diseños que hay en los mockups"*.
- **S11** — The zoom's three fit rules do what they name. `page` shows the whole page with no scrolling; `width` fills the reading column's width and scrolls vertically; `auto` picks the rule the window mode implies and re-evaluates when the window or the layout changes. Changing the rule never moves the reading position, a named percentage pins the scale, and returning to a fit rule clears the pin. Owner: *"el apartado del ajuste del zoom en el lector, no esta bien refinado, tanto el ajuste a la pagina, como al ancho y el automatico"*.

## Tasks

| ID | Task | Specs | Route |
| --- | --- | --- | --- |
| T1 | Index: three sections, card idiom of the board, Lectura retired with route/keys/tests, every new i18n key added | S1–S3, S7 | inline |
| T2 | `SettingsWindowScreen`: four drawn options, "En uso", note line | S5 | delegated |
| T3 | `SettingsAppScreen`: one card, three rows, segmented language | S6 | delegated |
| T4 | `SettingsLibraryScreen`: folders card + scan card + one reach line | S4 | delegated |
| T5 | Tests and typecheck: index shows three cards and no Lectura, update mark announced, `bun run test`, `bun run typecheck` | S1–S7 | inline |
| T6 | Commit the slice as one work unit | — | inline |
| T8 | Biblioteca: "Continuar leyendo" with the work in progress, and "Recientes", above the grid | S9 | delegated |
| T9 | Reader chrome per `design/pdf-reader-responsive/`: one bar carrying the work, a footer with zoom and full screen, the page chip, the gutter only at four per row and full screen | S10 | delegated |
| T10 | Zoom fits: `page`, `width` and `auto` each do what they name, and keep the reading position | S11 | delegated |

T1–T5 are done. Two things the boards ask for were **not** built, because the data or the decision
behind them does not exist yet:

- **Document counts per watched folder** (the board's "2 carpetas · 26 documentos"): `WatchedFolder`
  carries no count, the store has no query for it, and `settings.folders.total` needs a rule for nested
  watches. The card ships without numbers — a row that omits a number is honest, `0` would not be.
- **Release notes in the update row**: the old panel printed them, the approved board does not draw
  them, so they are gone until the owner decides.

Slices B (reader chrome) and C (error codes + update popup) come after this table is all checked.

## Log

L1 — Owner: *"Si, procede"*, authorizing slice A after the design pass was closed. The index already exists in the application as a four-row list, so this slice is a redesign of working screens rather than new navigation: `screen: "settings"` is the index and `settings.section` already routes to the sub-screens.

L3 — Slice A committed in two work units: `a1945ad` (boards, catalogue and this document) and
`7088aab` (the implementation: index, three sub-screens, the retirement of Lectura, and the version
injected into the frontend). Both verified with `bun run test` (684 tests, 34 files) and
`bun run typecheck` (0 errors, 0 warnings) before committing.

L2 — Slice A built. The index now renders three cards; Lectura was retired end to end (component, hash
route, provider state, invoke, keys, tests) with a test pinning that the stale hash falls back to the
index. Ventana draws its four layouts, deriving the bar count from the same function that decides the
grid, so a picture cannot promise a row the application would not draw. Aplicación became one card of
three rows, and answering it exposed a real gap: nothing in `web/` knew the installed version, so Vite
now injects `__APP_VERSION__` from the root `package.json` — the file `scripts/version-sync.sh` already
keeps equal to `tauri.conf.json`. Biblioteca ships the two cards without the document counts the board
draws, and keeps the watcher's enabled/disabled state on the scope line: a paused watch is why a folder
stops bringing documents in, so it is not decoration.

L4 — Launching the branch locally has one trap, and it cost a blank window with "Could not connect to
localhost: Connection refused". `cargo build --release` does **not** enable Tauri's `custom-protocol`
feature, so the binary keeps the `dev` cfg and loads `devUrl` (`http://localhost:1420`) instead of the
embedded `frontendDist`. Only `tauri build` turns that feature on — the CI comment in
`.github/workflows/ci.yml` says so in as many words. To run the application from a hand-built binary:

    bun run build                                                        # web/dist
    cargo build --release --bin mirk-desktop --features tauri/custom-protocol
    ./target/release/mirk-desktop

The same binary without the feature is a dev shell with no server behind it.

L5 — The two things the owner named after seeing slice A, plus the defect he reported.

The **library** now opens with the work in progress and a row of recent works (T8). Both rules are pure
functions in `lib/library.ts` with their own tests, because a screen that decides by sorting inline is a
rule nobody can test: the work in progress is the most recently read document whose fraction is not 1,
and "recent" requires a `readAt` — a record no source timed cannot be placed in a row about when things
were opened.

The **reader** matches the boards (T9) and the zoom works (T10). Three lines caused all of it:
`fitScale`'s predecessor divided by a scroller whose width was itself set by the fit it produced (so a
resize returned the scale already in force), "page" measured one page and ignored the stack's 20 px of
padding (so the fitted sheet still scrolled), and every rule change wrote the scale directly instead of
through `applyScale` (so choosing a rule moved the reader). `auto` is no longer a hybrid with a 0.6
floor: it resolves through `autoFitRule(windowLayout)` — narrow modes favour the whole page, four per row
and full screen favour the width — and re-fits when the window changes.

Boards 03 and 04 still drew the zoom and the full-screen control in the bar; they were reconciled to the
footer, so the rule is one: the bar carries the work, the footer carries the view.
