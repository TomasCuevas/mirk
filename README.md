# mirk

**Seguí donde dejaste.** Mirk is a quiet home for the PDFs you read: it keeps them in one library
and remembers the page where you stopped.

Mirk is a native Rust desktop application. It watches the folders you choose, reads the PDFs that
are already there without moving or changing them, and opens every book in its own reader with
live, exact progress.

> **Status:** pre-1.0. Linux packages ship from the GitHub Releases page with a signed updater;
> Windows and macOS compile but are not packaged yet.

## What you get

- **Your folders, untouched.** Point Mirk at a folder and it includes the PDFs and every subfolder.
  Nothing is copied, renamed or modified unless you tick the document editor's checkbox to write changes into the PDF; Mirk keeps the originals and hashes in its SQLite store so you can revert them.
- **A library that shows where you are.** Search, filter and sort your shelf; see reading progress
  as a percentage; edit titles, authors and covers in the document editor.
- **Reading history.** The Historial screen maps the year like a contribution calendar: one cell per
  day, four fixed levels by the pages read, the day's date, pages and reading time in its tooltip,
  and a hollow ring for days read only in another viewer. A page counts only after the reading time
  calculated from that page's own text, so scrolling past pages does not inflate the calendar. Pick
  any day to see its reading week and the works read: native pages beside works "leído en otro
  lector", without a page count. The Historial options menu keeps timestamped copies to restore or
  delete, and clears the history only after saving an automatic backup.
- **A reader built for resuming.** Rendered with `pdfium`, with continuous scrolling, zoom and a
  distraction-free concentration view; F11 (or Fn+F11) enters and leaves it.
- **Welcome, without the homework.** First-run onboarding walks through choosing a folder,
  scanning it with a cancellable progress state, and opening the finished library — or offers one
  clear next step when a folder has no PDFs.
- **Two window states.** A 634 × 844 window shows three columns; maximize it for seven. A permanent
  navigation rail stays on the left, and closing the window keeps Mirk in the system tray.
- **Progress you can trust.** A page read in the built-in reader, typed by hand, or recovered from an
  external viewer are stored as different facts. External viewers are best-effort and never guess.
- **Vigía.** Mirk's mark is an owl whose open book ends in a bookmark: it watches your place in the
  app rail, the onboarding header, the desktop icon and the landing page.

## Download

Download the latest Linux build from the [Releases page](https://github.com/TomasCuevas/mirk/releases):

- **Ubuntu, Debian, Linux Mint** — `.deb`
- **Fedora** — `.rpm`
- **Other Linux distributions** — `.AppImage`

The landing page — with an interactive library demo, downloads and the FAQ — is at
[tomascuevas.github.io/mirk](https://tomascuevas.github.io/mirk/).

## Run from source

You need Rust **1.100** or newer. On Linux, install the Wayland and X11 build dependencies:

```bash
sudo apt-get install -y pkg-config build-essential libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libx11-dev libxcb1-dev libxcb-xkb-dev
```

Then fetch `pdfium` once (about 8 MB, gitignored) and start the app:

```bash
scripts/fetch-pdfium.sh
cargo run -p mirk-ui
```

`pdfium` powers page counting and the reader. Mirk looks for it at `$MIRK_PDFIUM_LIB`, then in a
packaged location, then `vendor/pdfium/lib`, then the system library path; without it the app still
starts, but cannot count pages or render a document.

A debug build keeps its own `mirk-dev` store. To keep both the store and the sample PDFs inside the
gitignored `.dev/` folder:

```bash
MIRK_DATA_DIR="$PWD/.dev/data" cargo run -p mirk-ui
# choose .dev/library in the first-run onboarding
```

Mirk builds for Wayland by default. On an X11 session, enable the opt-in backend with
`cargo build -p mirk-ui --features x11`.

The optional development launcher (`scripts/install-dev-desktop.sh`) registers a separate
**Mirk (dev)** entry with `mirk-dev` icons. Debug builds present the `mirk-dev` desktop id, so a
development run never shadows an installed Mirk, its icons or its updater.

## Test

```bash
scripts/fetch-pdfium.sh   # once per clone; required by the page-rendering tests
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

For a visual check of every screen without a window, the headless capture writes PNGs to
`/tmp/mirk-shots`:

```bash
MIRK_CAPTURE_DIR=/tmp/mirk-shots \
MIRK_CAPTURE_DATA_DIR="$PWD/.dev/capture-data" \
cargo test -p mirk-ui captures_every_screen_headlessly -- --nocapture --test-threads=1
```

## Landing page

The public landing is a small static [Astro](https://astro.build) site in [`site/`](site/):

```bash
cd site
npm ci
npm run dev     # local preview
npm run check   # types and Astro diagnostics
npm run build   # static output in site/dist/
```

It deploys to GitHub Pages at `/mirk/` through `.github/workflows/pages.yml` whenever `site/**`
changes on `main`, and can also be run by hand.

## Project layout

```
crates/    Rust workspace: core models, store, folder scanning, i18n,
           the shared app layer and the GPUI desktop shell
site/      Astro landing page
design/    HTML design boards and the Vigía logo source
scripts/   pdfium fetch, Linux packaging, signing, updater manifest,
           version checks and the development desktop entry
```

## Releasing

1. The version has one source: `Cargo.toml` under `[workspace.package]`. Check it with
   `scripts/version-sync.sh --check`.
2. Merge to `main`, wait for CI (format, clippy, workspace tests, Linux X11 check and the Windows
   and macOS compile checks), then push a tag such as `v0.4.0`.
3. The Release workflow builds `.deb`, `.rpm` and `.AppImage` bundles, signs them with the
   updater's minisign key, and creates a **draft** release with `latest.json`, the GPL source
   tarball, `THIRD-PARTY-NOTICES.md` and `SHA256SUMS`.
4. Review the draft, add release notes and publish it. The Release manifest workflow then refreshes
   `latest.json` and `SHA256SUMS` from the final assets.

## Status

Mirk 0.4.0 includes the V2 interface, onboarding, the reader, library and document editor,
settings, the tray, signed Linux packages and the public landing page. Windows and macOS packages
and broader external-viewer adapters are still ahead.

## Contributing and license

Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a change. Mirk is released under
[GPL-3.0](LICENSE); the licenses of everything shipped in a package, including `pdfium`, the bundled
typefaces and dependencies, are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
