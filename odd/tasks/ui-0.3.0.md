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

## Tasks

| ID | Task | Specs | Route |
| --- | --- | --- | --- |
| T1 | Index: three sections, card idiom of the board, Lectura retired with route/keys/tests, every new i18n key added | S1–S3, S7 | inline |
| T2 | `SettingsWindowScreen`: four drawn options, "En uso", note line | S5 | delegated |
| T3 | `SettingsAppScreen`: one card, three rows, segmented language | S6 | delegated |
| T4 | `SettingsLibraryScreen`: folders card + scan card + one reach line | S4 | delegated |
| T5 | Tests and typecheck: index shows three cards and no Lectura, update mark announced, `bun run test`, `bun run typecheck` | S1–S7 | inline |
| T6 | Commit the slice as one work unit | — | inline |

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
