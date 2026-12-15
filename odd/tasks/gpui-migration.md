# GPUI migration — Mirk's whole interface, native in Rust

Objective: replace the Tauri + Svelte desktop shell with a native GPUI (0.3.0, Apache-2.0) application
that keeps every screen, the reader, settings, suggestions, the updater, dialogs, tray and packaging,
fully polished. Branch `feat/gpui-migration`, delivery strategy `ask-on-risk`, test runner
`cargo test --workspace` (single worker) and `bun run test -- --runInBand` until `web/` is removed.

## Specs

- **S1** — Migrate the whole application to GPUI. Owner: *"migra absolutamente toda la aplicacion a GPUI"*.
  Every screen, the reader, settings, suggestions, the updater, dialogs, tray and packaging move to GPUI.
  Tauri, Svelte and TypeScript leave the build when the port is done.
- **S2** — The result is polished, not a port skeleton. Owner: *"Quiero una aplicacion totalmente pulida
  en todo sentido"*. Every screen keeps its current behaviour, Spanish wording, layout and design tokens.
- **S3** — Breaking changes are acceptable; losing behaviour is not. Owner: *"como aun no estamos en
  produccion no importa mucho que se rompe o no por el momento"*.
- **S4** — No cost or time ceiling. Owner: *"no importa lo que te demores o lo que gastes. Ve con todo"*.
- **S5** — The reader keeps **exactly what pdf.js gives today, and nothing more**: PDF load through a
  range/byte transport, page count (`numPages`), page geometry (`getPage`/`getViewport`), rasterization of
  a page into a buffer, and page-resource release. Verified by reading `web/src/lib/reader-source.ts`,
  `reader-transport.ts`, `reader-pages.ts` and `ReaderPages.svelte`: there is **no** text layer, selection,
  search, link, annotation, outline or metadata use anywhere in the interface today. Selection, search and
  links are therefore new features, not parity, and are OUT of this migration's scope. The continuous
  virtualized stack, canvas budget, render queue, zoom/fit math, scroll anchoring, page recorder with a
  1200 ms quiet period, session clock, and zoom persistence stay in scope.
- **S6** — Every existing pure-logic module keeps its behaviour with a Rust test that fails first:
  `screens.ts`, `library.ts`, `suggestions.ts`, `settings.ts`, `i18n.ts`, `window.ts`, `update.ts`,
  `reader-pages.ts`, `reader-progress.ts`, `reader-session.ts`. `i18n` keeps both catalogues key-for-key
  (en/es, ~254 keys each).
- **S7** — The Rust side grows the one capability today's reader is missing: an arbitrary-size page render
  in `mirk-scan` (today only a fixed 400 px cover render exists at `crates/mirk-scan/src/cover.rs:87-126`,
  behind a process-wide `RENDER_LOCK`). Page count and metadata already exist
  (`crates/mirk-scan/src/lib.rs:795-820`).

Forecast: ~18k authored changed lines (11k new Rust, 8k removed Svelte/TS/Cargo glue). Delivery strategy
`ask-on-risk`; slice boundary recorded at the first work-unit commit past ~400 authored lines.

## Tasks

- T1 — Scaffold `crates/mirk-ui` on gpui 0.3.0: toolchain requirement, the 634×844 undecorated window with stored layout/preset, theme tokens + Inter/Instrument Serif fonts, custom window bar with drag and the three controls. S1, S2. **Done (wayland-only)** — worker verified the window maps: Wayland via `WAYLAND_DEBUG=client` (toplevel configured 634×844), X11 via `xwininfo` (`Map State: IsViewable`) behind a temporary linker shim. Open point recorded in L12.
- T2 — `mirk-i18n`: port both catalogues (en/es) key-for-key, `{param}` interpolation, `errorSentence` code lookup, with tests. S6. Inline. **Done** — `crates/mirk-i18n` (generated `catalog.rs`, 254 keys), `CARGO_BUILD_JOBS=2 cargo test -p mirk-i18n`: 7 passed, 0 failed.
- T3 — `mirk-ui-model`: port `screens.ts`, `window.ts` (layout keys, grid, nav mode, fit/zoom encode+parse), `reader-progress.ts`, `reader-session.ts`, `update.ts` with tests. S6. **Done** — `ee56d32`; 109 ported tests green (10 Tauri-wrapper tests deferred to T12); `CARGO_BUILD_JOBS=2 cargo test -p mirk-i18n -p mirk-ui-model` → 7 + 109 passed.
- T4 — `mirk-library-model`: port `library.ts` (search folding, sort, paginate, home categories, continue/recent, provenance wording, OKLab progress ramp, cover fetch) and `suggestions.ts` with tests. S6. **Done** — `03498bc`; 159 + 38 ported tests green, `HomeCategory` re-exported by `mirk-ui-model`; 5 Tauri-bound cases (cover fetch, refresh timers) deferred to T12.
- T5A — `mirk-app`: move `crates/mirk-desktop/src/commands.rs` (3740 lines, 75 tests, no Tauri types), `shell.rs` and `layout.rs` into a library crate so both shells (Tauri until T14, GPUI from T5) call the same functions. S1. **Done** — 99 tests green in `mirk-app`; the three files are byte-identical; `cargo tree -p mirk-app` has no tauri. Unverified: `cargo check -p mirk-desktop` fails on this host in `glib-sys` (no `glib-2.0.pc`) — pre-existing host gap, not the move.
- T5 — Shell: routing/view model, Navbar, Modal, app state and event loop (library/suggestions/folders loading, layout reconcile, tray-driven `open-screen`). S2. Depends on T5A. **Done** — 9 shell tests green; window still maps 634×844 under Wayland. Tray `open-screen`, layout reconcile and the updater stay in T12.
- T6 — Inicio: HomeScreen three carousels + CategoryScreen + BookCard. S2. **Done** — `f231bfd`; 25 shell tests green (16 new). Editor pencil is an affordance until T7; on-demand cover materialization stays with T12.
- T7 — Biblioteca: LibraryScreen (continue/recent/search/sort/paginate) + BookGrid + document editor modal (title/authors/cover page/image). S2. **Done** — 49 shell tests green (24 new). Deviations: image-cover picker hidden until T12; selectors are pointer-only popovers; text fields append/backspace only (no caret, selection, clipboard, IME) — see T15; covers resolve from disk only until T12.
- T8 — Sugerencias screen + SuggestionCover. S2. **Done** — 57 shell tests green (8 new). Covers come from `commands::suggestion_cover` on a background thread, cached per path; the pdfium path itself was not exercised on this host.
- T9 — Ajustes: index + Aplicación (language, version, update row) + Ventana (four layouts) + Biblioteca (folders, scan, removal confirm). S2. **Done** — 71 shell tests green (14 new). Update control drawn disabled until T12; folder picker hidden until T12; scan runs synchronously because Store is not Sync.
- T10A — `mirk-scan`: arbitrary-size page render API (page N at a requested pixel width/height → RGBA buffer), exposed for the GPUI shell with tests. S7. **Done** — `document_geometry`/`render_page`/`PageTarget`/`PageBitmap`; 56 tests in `mirk-scan` green against the vendored pdfium, cover path unchanged. Lock rule for the shell: bind pdfium for a batch, never for the session; `render_page` holds RENDER_LOCK one page at a time.
- T10B — `mirk-ui-model::reader_pages`: port `web/src/lib/reader-pages.ts` (1418 lines + its tests) to pure Rust parameterized over a page-renderer trait: page stack layout, windowing, the canvas budget, the render queue/cancellation state machine, zoom/fit math, scroll anchoring, page measurement. S5, S6. **Done** — `405b7ce`; 203 tests in `mirk-ui-model` green (94 new); 3 JS/pdf.js-runtime cases of 115 not ported (runtime-shim restore x2, real pdf.js fixture cache; behaviour covered via fake host).
- T10C — Reader in GPUI: ReaderScreen + ReaderPages on T10B and T10A — textures on a background render thread, scroll, zoom/fit controls, keyboard/wheel, fullscreen concentration, window bar reader chip. S5. **Done** — 89 shell tests green (18 new, incl. a real pdfium render). Deviations: no measurement pass (geometry arrives in one load), gutter labels horizontal, pure-arithmetic reading area, pointer-only zoom menu, reader status lines still English literals from the Svelte source (catalogue has no keys).
- T11 — Reader bookkeeping: quiet-period page recorder, session clock, zoom persistence, reading-progress provenance end to end. S5. Inline.
- T12 — Platform services: tray with localized menu, signed updater + relaunch, native dialogs, open externally, window layout reconcile. S1. Inline.
- T13 — Packaging and CI: GPUI binary bundles for deb/rpm/appimage and msi/dmg, pdfium resource, signing, release workflow; declare `libxkbcommon-x11-dev` as a build dependency and re-enable `features = ["wayland", "x11"]` in `crates/mirk-ui/Cargo.toml`. S1. Inline.
- T14 — Remove Tauri, Svelte, TypeScript and the pdf.js stack; rewrite CONTRIBUTING/README build docs; keep the decision record. S1. Inline.
- T15 — Text input quality: caret, selection, clipboard (copy/cut/paste), IME, click-to-place, and keyboard navigation for the selector/combobox popovers. S2. Needed because GPUI 0.3 ships no text-field widget and T7's fields append/backspace only.

## Log

- **L1** — *"bueno, migra toda esta aplicacion a GPUI, como aun no estamos en produccion no importa mucho que se rompe o no por el momento. Que ventajas traeria cambiarse a GPUI?"*
- **L2** — Chosen option: *"Migración completa ahora — Arranco el rewrite total: crates.mirk-ui en GPUI, rehago las 17 pantallas, porto la lógica TS a Rust y reemplazo pdf.js por pdfium. Acepto que lleva semanas y que selección de texto, búsqueda y accesibilidad quedan para después."*
- **L3** — *"Mandale con todo, migra absolutamente toda la aplicacion a GPUI. Quiero una aplicacion totalmente pulida en todo sentido, no importa lo que te demores o lo que gastes. Ve con todo"*
- **L4** — Pre-migration WIP on `feat/ui-0.3.0` (927 insertions in `web/src`) preserved in `git stash` as "wip: ui-0.3.0 reader work before GPUI migration"; branch `feat/gpui-migration` created from `e941d7a`.
- **L5** — Environment checked: rustc 1.98.1, Wayland + X11, Vulkan ICDs present (incl. lavapipe), crates.io reachable. gpui 0.3.0 compile probe launched.
- **L6** — Probe results: `gpui 0.3.0` fails to compile on rustc 1.98.1 (`gpui-macros 0.3.0` uses the still-unstable `str::trim_prefix`, upstream issue #142312 class). `gpui 0.2.2` pulls `zed-async-tar → xattr 0.2.3`, which fails against current `libc` (no `ENOATTR` on Linux). Decision: bump the toolchain to stable 1.100.1 (latest available; `gpui 0.3.0` was published after it) and pin `rust-version` accordingly.
- **L7** — Explore map received. Correction to S5 (was assuming pdf.js gave selection/search): the interface never wired pdf.js text layer, search, links or outline — `reader-pages.ts` uses only `getPage`, `getViewport`, `render`, `cleanup`, and `numPages`. So the reader port is parity of rendering + virtualization, not a viewer rewrite. Selection/search are new scope and are dropped from this migration.
- **L8** — Compute guard requested by the user: at most one cargo invocation at a time, `CARGO_BUILD_JOBS=2` for every build, no background builds without notice.
- **L9** — Toolchain updated to rustc/cargo 1.100.1 (`rust-version = "1.100"` in the workspace). `gpui 0.3.0` + `gpui_platform 0.3.0` compile. Fonts: the shipped woff2 subsets converted to static TTFs with fontTools (Inter 400/500/600 + Instrument Serif) into `crates/mirk-ui/assets/fonts/`.
- **L10** — T2 done: `crates/mirk-i18n`, catalog generated from `web/src/lib/i18n.ts` (254 keys, en/es key-for-key), 7 tests green. Port note: the TS tests are the observed reference for these ports, so RED-first is replaced by parity against the transcribed catalogue; the tests pin key parity, placeholder parity and the error-sentence fallback.
- **L11** — T1 blocked: `mirk-ui` builds and runs but no window maps (xwininfo shows nothing on X11). Delegated the diagnosis + T1 completion to a worker (surfaces `crates/mirk-ui/**`). Context backstop reached at 150k tokens: subsequent multi-step units go to workers, one at a time because of the single-cargo rule.
- **L12** — T1 cause: `gpui_platform = "0.3.0"` with default features carries no Linux display backend, so `gpui_platform_linux` compiled with neither `wayland` nor `x11` and the app ran headless and silent. Fixed with `features = ["wayland"]`. `x11` additionally needs the system package `libxkbcommon-x11-dev` (links `-lxkbcommon-x11`); this host has only the runtime `.so.0` and sudo is not passwordless, so the committed build stays wayland-only and T13 carries the packaging declaration. The X11 path was still verified once with a temporary linker shim. On GNOME/Wayland mutter draws its own titlebar above the 44 px bar because no `zxdg_toplevel_decoration_manager_v1` global is advertised; `WindowDecorations::Client` is only honoured where the compositor implements that protocol. No backdrop-filter in GPUI: the bar paints glass + border only.
- **L13** — Work-unit commits on `feat/gpui-migration`: `a15bc7f` feat(i18n) (`crates/mirk-i18n`, feature doc), `ee56d32` feat(ui-model) (`crates/mirk-ui-model`), `cc8ff01` feat(ui) (`crates/mirk-ui` + Cargo.lock). RDD `assess` over `e941d7a..HEAD`: risk medium, `reviewDue: false` (`under_budget`) — boundary stays pending, no review due.
- **L14** — Slice boundary recorded: the migration's own slices are those three commits; the branch also carries the pre-existing `feat/ui-0.3.0` history since `main`. Delivery shape is chosen only when the human asks to publish.
- **L15** — T4 committed as `03498bc`. The worker's open question (missing surfaces for the `HomeCategory` consolidation) was answered by doing that small edit inline: `mirk-ui-model` now depends on `mirk-library-model` and re-exports `HomeCategory`, `HOME_CATEGORIES`, `STALE_AFTER_DAYS`. `cargo test -p mirk-ui-model -p mirk-library-model` → 109 + 159 + 38 passed.
- **L16** — T5A committed. The Tauri binary cannot be compiled on this host at all (`libglib2.0-dev` missing), so `mirk-desktop` is verified only by construction: byte-identical files plus every referenced path resolving to a `pub` item. The migration's own build/test loop stays on the headless crates (`mirk-app`, `mirk-ui-*`, and `mirk-ui`), which compile without GTK.
- **L17** — T5 committed. Inline cleanup: `mirk-ui-model` is now a `workspace.dependencies` entry instead of a path dependency in `mirk-ui/Cargo.toml`. What T5 does NOT verify on this host: pixels, hover, keyboard focus — no screenshots available.
- **L18** — T6 committed as `f231bfd`. Known deviations from the Svelte source, all because GPUI has no CSS equivalent here: repeating hatch on the empty cover, backdrop blur/shadows on cover pills, arrow translate-on-hover, focus-within reveal.
- **L19** — T7 committed. Open polish debt recorded as T15 (text fields and popover keyboard navigation), because "totalmente pulida" (S2) is not met while a field cannot place a caret or paste.
- **L20** — T8 committed. Shared-pager refactor verified by construction: Biblioteca's two call sites keep the literal `library` id prefix and its pagination label, and its tests stay green.
- **L21** — T9 committed. Open gaps deliberately left for T12: the updater's signed check/install, the native folder picker, on-demand cover materialization; and a known design limit: `Store` is not `Sync`, so the scan runs on the UI thread.
- **L22** — T10A committed. `render_page` reloads the document per page (pdfium mmaps it); a per-document handle is the optimisation to reach for only if T10B's queue shows a cost. `mirk-ui` must drop its `Pdfium` after a batch because the value pins pdfium's process-wide mutex.
- **L23 — PAUSED BY THE USER** (*"Termina eso y para por el momento"*). State at pause: T1-T9, T10A, T10B, T15A done and committed on `feat/gpui-migration` (HEAD `405b7ce`); working tree clean; the pre-migration WIP of `feat/ui-0.3.0` still in `git stash` ("wip: ui-0.3.0 reader work before GPUI migration"). Tests green: mirk-i18n 7, mirk-ui-model 203, mirk-library-model 197, mirk-app 99, mirk-scan 56, mirk-ui 71. Next step to resume: **T10C** (reader view in GPUI on T10A's `document_geometry`/`render_page` and T10B's `PageSession` + `ReaderHost`), then T11 (reader bookkeeping), T12 (platform services: tray, signed updater, dialogs, open externally, layout reconcile, cover materialization), T13 (packaging/CI + `libxkbcommon-x11-dev` + x11 feature), T15 (text input quality), T14 (remove Tauri/Svelte/TS, rewrite docs). Known host limits for whoever resumes: no screenshots on GNOME/Wayland (verify via compile + `WAYLAND_DEBUG=client` + pure tests), `mirk-desktop` cannot compile here (no `glib-2.0.pc`), always `CARGO_BUILD_JOBS=2` and one cargo at a time.
- **L24** — T10C committed. `mirk-ui` gained `mirk-scan` and a direct `image = "0.25.1"` dependency (already in the lock via gpui) to build `RenderImage` textures without a PNG round-trip. `Bookkeeping` in `reader.rs` is the named inert hook T11 plugs into.
