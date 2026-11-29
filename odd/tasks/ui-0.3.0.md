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

- **S12** — The work in progress and the recent works show the document's real cover, asked for through the same command a grid card uses, with the reserved space holding the text still while it arrives and when there is none. Owner: *"no muestran las portadas la obra a seguir leyendo y las recientes"*.
- **S13** — Inicio draws each category in the section container the board draws — one bordered panel per section, its heading, its "Lista completa" control and its tile size per width — instead of a bare list on the page. Owner: *"En la pantalla inicio falta colocar bien el contenedor de cada seccion y la UI correcta"*.
- **S14** — At each of the four widths the reader measures what its board measures: bar height and paddings, title size, the page chip, the footer's height and furniture, the gutter's presence and width. Owner: *"Analiza bien los mockups del lector y aplica el diseño para cada viewport, actualmente hay algunos errores"*.

- **S15** — Inicio's "Lista completa" is a control a reader recognises as one, and the section's head row is clearly separated from its tiles. Owner: *"Tienes que mejorar el boton 'Lista completa ->'"* and *"Agrega mas separacion entre los elementos del carrusel y la parte superior"*.
- **S16** — The work in progress and the three recent works beside it end on the same line: one height for the band's two columns. Owner: *"El elemento de continuar viendo debe tener la misma altura que los 3 elementos de recientes juntos"*.
- **S17** — The reader: at desktop widths the zoom and concentration controls sit in the bar (the boards' own placement; the boards were corrected back); under the page fit the arrow keys turn pages instead of scrolling; concentration draws the page again; the reader opens at 100 %; Escape leaves the reader for the screen that opened it, and from concentration the first Escape only leaves concentration. Owner, verbatim: *"Los botones de moto concentracion y ajustar el zoom, en viewport desktop deben estar arriba"*, *"Cuando se esta en modo 'Ajustar a la pagina', al desplazarse con las flechas, se debe pasar entre paginas"*, *"El modo concentracion esta ROTO. No renderiza nada"*, *"La opcion de zoom por defecto debe ser 100% no automatico"*, *"Al hacer escape, se debe volver a la pagina Biblioteca o INicio, dependiendo de donde se haya abierto el lector"*.
- **S18** — The zoom a reader chose for a work is that work's zoom the next time it opens. Owner: *"Se debe recordar la opcion previamente seleccionada en el zoom... debe recordar el ajuste de cada obra"*.

- **S19** — Opening a document leaves the reader ready to be paged with the keyboard; the reading surface draws no ring around itself, and the wheel scrolls anywhere in the reading area, margins included. Owner, verbatim steps: *"Abro el lector · Inmediatamente quiero navegar por las paginas utilizando las flechas del teclado pero nada. · Tengo que hacer click sobre la pagina en si y ahi si me deja navegar con las flechas. · Pero al navegar se dibuja un borde alrededor de la pagina renderizada, un poco mas ancho inclusive de esta pagina... ahi me doy cuenta que es ancho maximo permitido para la renderizacion. · Tambien... si tengo el cursor por fuera de este recuadro y quiero hacer scroll, el scroll no funciona."* Cause: the scroller that listens for keys and the wheel neither takes the focus on open nor fills the reading area, and it draws a focus ring on a surface that is not a control.

- **S20** — What the window says matches what it is. Opening the application must never show the maximize control pressed on a window that is a preset's size, and the interface that belongs to the full screen (the side navigation, the wide reader) must follow the real window, not the remembered layout. A maximized window on a small display is still a narrow layout. Owner, verbatim: *"La aplicacion se abre y esta en modo maximizado, osea, el boton de arriba esta como cliqueado. Pero realmente el tamaño del viewport es de 2 filas. Encima como supuestamente esta maximizado aparece el sidebar lateral. Arregla esto y todo problema relacionado con el tamaño de la pestaña."*

- **S21** — Three faults the owner photographed. **One**: outside "Ajustar al ancho" the page marker stands a quarter of the window away from the sheet (his capture: the marker at the far left, the sheet starting past x=280) — the marker belongs to the sheet, at every fit, not to the frame's edge. **Two**: choosing "Ajustar a la página" changes the scale but not the scroll, so the reader has to scroll to make it snap; the page being read must stay where it was. **Three**: clicking the page selector opens it without focusing its field, so the reader clicks twice to type a page number. Verbatim: *"Cuando no se esta con la opcion "Ajustar al ancho", el marcado de la pagina laderal quera muy lejos de la hoja"*, *"deberia ajustarse el scroll automaticamente"*, *"cuando hago click en el selector de pagina no se coloca el foco automaticamente"*.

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
| T11 | The library's two new sections show real covers, asked for the way a card asks | S12 | delegated |
| T12 | Inicio takes the boards' section container and controls at each width | S13 | delegated |
| T14 | Inicio: a "Lista completa" control that reads as a button, and air between the head row and its tiles | S15 | delegated |
| T15 | Biblioteca: the work in progress stands as tall as the three recent works beside it | S16 | delegated |
| T16 | The reader's five behaviours: view controls up on desktop, arrows turn pages under page fit, concentration renders again, 100 % default, Escape returns where it came from | S17 | delegated |
| T22 | Reader: the page marker sits beside the sheet at every fit, a fit change keeps the reading position, and the page selector takes the focus | S21 | delegated |
| T20 | The catalogue: Rust labels every failure with a `reason_code` and the interface translates it, the raw text going to stderr | error-phrases.md S1-S5 | delegated |
| T21 | The update notice is dismissed once per version, remembered as a key in `settings` — no migration | error-phrases.md, note | pending |
| T19 | The window's state tells the truth: the maximize control and the full-screen interface follow the real window, never a stored preference | S20 | delegated |
| T18 | The reading area owns its focus and its wheel: arrows answer on open, no ring is drawn, and the margins scroll | S19 | delegated |
| T17 | The zoom chosen for a work is that work's zoom when it opens again | S18 | delegated |
| T13 | The reader matches each of its four boards viewport by viewport | S14 | delegated |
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

L6 — The second pass the owner asked for, and what it proved.

Covers: the two sections reserved the rectangle and never asked for the image. They now ask
`document_cover` once per entry, keyed by id, and the answer lands in the same rectangle (same class,
same width, same 9/11, `object-fit: cover`). A `null` or a rejection leaves the stand-in and says
nothing: a missing cover is not an error the reader should read.

Inicio: each category is the board's panel — surface, hairline, radius, measured padding — with the
heading and the "Lista completa" pill in the panel's own row, and one `--tile` per width (7.75 / 8.5 /
8.75 rem) that both the strip and the empty slot read. `<HomeScreen>` was the one screen the shell did
not hand a layout to; it does now.

Reader: the drift was measured, not guessed, and every number is pinned by a test that reads the
computed value: the bar's compact drawing switched from a 520 px media query to the window MODE, the
page chip is pinned in px so the 44 px strip stays 44 in full screen, the sheet is the boards' (r3, no
ring), and the 36 px of air above the sheet became the board's 16 px because the stage padded what the
stack already padded.

Four things the boards draw that the code cannot honour without a decision, all recorded rather than
faked: a centred 65.4 rem column at 1920 (the application has none), the strip's 12 px gap and 2 px
bottom padding (BookGrid's are shared with the library and fixed at 0.6 rem / 0.35 rem), and the 14 px
radius with 2.8 % / 9 % whites (off the token scale; the closest tokens are used).

L7 — Biblioteca's band has one height (T15/S16). The two columns were a grid with `align-items: start`,
so each took its own content and the card ended about 23 px above the third recent row. The band now
stretches both columns and each column is a stack whose last piece fills what its name line leaves
(board 03's own composition), so the height is the row's — the taller column's — and holds for one, two
or three recent works with no number in the CSS. Measured in Chrome: card and panel both 118.19 px tall
and ending on the same line at 860 px; the stacked band unchanged.

L8 — Inicio's control and its air (T14/S15). "Lista completa" was a 26 px pill that did not read as a
button; it is now 30 px minimum, 13 px at the control weight, `--line-strong` edge, three surface states
and an explicit focus ring, still achromatic and lighter than the heading. The head row's gap to the
tiles went from 8 px to 12 px at the three narrow widths and from 2.88 px to 8 px at full screen — the
board's own measure, below the 14 px between panels, so a section still groups.

L9 — The reader's five behaviours (T16/S17), each with a cause:

- **Concentration drew nothing** because `.frame` declared the gutter's track unconditionally with
  `--gutter: 0px`; without the gutter's element the stage auto-placed into that first, zero-width track
  (measured: 40 px of padding, and the pages inside it). Two and three per row had the same defect. The
  frame is now one reading column and `.frame.railed` adds the track.
- **The arrows scrolled** because the key handler took only PageDown/PageUp and left ArrowDown/ArrowUp to
  the browser, while the wheel already turned pages under the page fit. They share the gate now.
- **The view controls** lived only in the footer; they now follow the mode — `readerWideMode(layout)` is
  four per row and full screen, where the reader publishes them to the bar as one snippet, one markup and
  one set of handlers in two placements.
- **"Automático" was the opening zoom** by construction; a reader that was never given one now opens
  pinned at 100 %, and a supplied zoom wins.
- **Escape** only left concentration, and the shell closed the reader with no notion of who opened it. The
  origin is captured when a card opens a document and handed to the reader; Escape returns there, and
  from concentration the first Escape only leaves concentration.

The back control said "Volver a la biblioteca", which is a promise the origin now breaks when the reader
was opened from Inicio; the label is the plain "Volver".

L10 — Each work remembers its own zoom (T17/S18). It is not a preference: it is a fact about a
document, so it lives beside the reading position — `ALTER TABLE progress ADD COLUMN zoom TEXT`, schema
13 → 14, one immediate transaction, stamped with `PRAGMA user_version = 14`, guarded by a column check so
an interrupted upgrade can reopen. An old row keeps every value it had and reads as "no zoom recorded",
so the reader opens at 100 %; reads take the newest non-null zoom, so an external progress row cannot
erase the choice. Verified on a copy of the real library database before the commit: version 13 → 14,
45 documents and 616 progress rows intact, identical values, every `zoom` null as an old row should be.
