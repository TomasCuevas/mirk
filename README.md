# mirk

A cross-platform desktop app that tracks your PDF reading progress and keeps your library within
reach — without making you dig through your folder tree again.

> **Status: pre-alpha.** The application is one native Rust binary and every screen is in it. There is
> nothing installable yet, and the interfaces below may still change.

## The problem

If you read PDFs you have probably hit this: a folder tree full of documents, a few started, and no
idea which ones or how far into them you got. Nothing on your system records reading position in a
queryable way, so your reading state dies every time a viewer window closes.

On the machine this was first designed against: **192 PDFs, and 27 of them already held real
reading progress that nothing could show.** Recovering it on first launch is the project's demo,
and it is real, not hypothetical.

## How mirk approaches it

**A first-party reader is the core.** mirk renders PDFs itself through `pdfium`, so progress is exact,
live, and identical on every platform. Reading is not delegated to somebody else's viewer.

**External viewers are a compatibility layer, not the foundation.** mirk can also read progress back
from viewers you already use — Evince on Linux, SumatraPDF on Windows, and others — through a
published, versioned *provider* interface that anyone can implement. These adapters are
best-effort by contract: they must degrade to "no data" rather than guess, and the UI says which
source a number came from rather than pretending all progress is equally trustworthy.

**Progress carries its provenance.** A page read at Evince's close, a page typed in by hand, and a
page from the built-in reader are not the same kind of fact, and mirk stores them as different
kinds of fact.

**Your folders are the source of truth.** mirk reads the folders you nominate, and a PDF outside
them never joins your library silently.

## Architecture

```
crates/
  mirk-core/            domain model, progress provenance, provider traits — no platform code
  mirk-platform/        OS-specific implementations, selected at compile time
  mirk-store/           SQLite persistence, migrations, portable file identity
  mirk-scan/            folder scanning, watching, page counting and page rendering through pdfium
  mirk-app/             commands, window layout and shell actions shared by the interface
  mirk-i18n/            the English and Spanish catalogues (229 keys each)
  mirk-library-model/   library search, sort, pagination, home categories
  mirk-ui-model/        screens, window keys, reader page stack, updater states
  mirk-ui/              the desktop application: the GPUI window, every screen, the reader, the tray
```

`mirk-ui` is the only binary. The GPUI shell owns the window (634×844 undecorated, with its own top
bar), every screen, the reader, the settings, the tray icon, the native file pickers and the signed
updater. The visual system lives in `crates/mirk-ui/src/theme.rs` — the design tokens the HTML boards
in [`design/`](design/) describe. Two typefaces ship inside the binary, both under the SIL Open Font
License: **Inter** for the interface and **Instrument Serif** for screen titles. Their static TTFs are
in `crates/mirk-ui/assets/fonts/` and their licence texts in `scripts/licenses/`.

Two axes are abstracted per platform, each behind a trait:

| Axis | Linux | Windows | macOS |
| --- | --- | --- | --- |
| Live open-file detection | `/proc/<pid>/fd` | handle enumeration | `libproc` |
| Launch / resume | `xdg-open`, viewer CLI | `ShellExecute` | Launch Services |

File identity is abstracted too: `(dev, inode)` on POSIX, `(volume serial, file index)` on Windows,
with content hashing as the fallback when neither is available.

## Building and running

Requires Rust **1.100** or newer (`rust-version` in `Cargo.toml`) and nothing else: there is no
frontend toolchain, no bundler and no JS runtime in this repository.

On Linux the GPUI shell needs the Wayland and xkbcommon development files to compile:

```bash
sudo apt-get install -y pkg-config build-essential libxkbcommon-dev libwayland-dev
```

`build-essential` is there because `rusqlite`'s `bundled` feature compiles SQLite from source, and
`pkg-config` is how `xkbcommon-sys` finds its library.

```bash
scripts/fetch-pdfium.sh          # once per clone; ~8 MB, gitignored
cargo run -p mirk-ui
```

`scripts/fetch-pdfium.sh` downloads the `pdfium` library the reader and page counting load at
runtime (see [`spike/parser/FINDINGS.md`](spike/parser/FINDINGS.md) for the measurement that chose it
over `lopdf`). The application looks for it at `$MIRK_PDFIUM_LIB`, then in a packaged location, then
in `vendor/pdfium/lib`, then in the system library path — a development build without it starts, but
cannot count pages or render a document.

### Isolated development library

A debug build resolves its store to the `mirk-dev` profile, separate from the installed application's
`mirk` store. For a fully explicit local session, keep PDFs and the store under the gitignored `.dev/`
directory (`.dev/library` holds copies of the repository's PDF fixtures) and run:

```bash
MIRK_DATA_DIR="$PWD/.dev/data" cargo run -p mirk-ui
# choose .dev/library in the first-run onboarding; never the installed library.
```

The headless capture writes its PNGs to `/tmp/mirk-shots` (or `$MIRK_CAPTURE_DIR`) and seeds only
`.dev/library`:

```bash
MIRK_CAPTURE_DIR=/tmp/mirk-shots \
MIRK_CAPTURE_DATA_DIR="$PWD/.dev/capture-data" \
cargo test -p mirk-ui captures_every_screen_headlessly -- --nocapture --test-threads=1
```

### The `x11` feature

`mirk-ui` carries two Linux display backends. **Wayland is on by default**; **X11 is an opt-in cargo
feature** (`--features x11`) because the X11 keyboard path links `-lxkbcommon-x11`, and a host without
`libxkbcommon-x11-dev` should still be able to build the default. CI and the Linux packages build with
it, since a stock Ubuntu desktop may well be an X11 session:

```bash
sudo apt-get install -y libxkbcommon-x11-dev libx11-dev libxcb1-dev libxcb-xkb-dev
cargo build -p mirk-ui --features x11
```

On GNOME/Wayland the compositor draws its own title bar above the 44 px window bar: decorations are the
compositor's to grant, and mutter advertises no `zxdg_toplevel_decoration_manager_v1` global.

## Running the tests

```bash
scripts/fetch-pdfium.sh          # once per clone
cargo test --workspace
```

The tests that prove real page counting and page rendering parse actual PDFs: without the library they
**fail** with a message naming both remedies rather than passing without checking anything. Set
`MIRK_PDFIUM_LIB` to point at a specific library file or directory instead.

A single crate's suite is `cargo test -p mirk-ui`, `-p mirk-ui-model`, `-p mirk-scan` and so on. The
whole suite is what CI runs, together with `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings` and
`cargo check -p mirk-ui --features x11`.

## Looking at the running application

There is no browser harness any more: the interface is a GPUI window, so the evidence is the window
itself. On a Wayland session the launch can be inspected without a screenshot:

```bash
WAYLAND_DEBUG=client cargo run -p mirk-ui      # the toplevel's configured size is in the trace
```

The design boards in [`design/`](design/) stay as the visual record they were written as — HTML
mockups of the same screens, at the same window sizes, with the tokens that now live in
`crates/mirk-ui/src/theme.rs`.

## Status and roadmap

| Phase | Scope | State |
| --- | --- | --- |
| 0 | Validation spikes (progress sources, metadata cost, rendering) | **Done** |
| 1 | Rust core: store, scanner, watcher, provider registry | **In progress** — store, scanner, watcher and provider registry are in |
| 2 | First-party reader in the shell, over pdfium, with live progress | **Done** — continuous stack, zoom/fit, session clock and progress provenance |
| 3 | System tray, quick menu | **Done** — tray, localized menu and the `open-screen` action |
| 4 | Library UI, filters, manual override | **In progress** — library, filters, sort and the document editor are in; text fields still append and backspace only |
| 5 | Packaging, Windows/macOS backends, viewer adapters | **In progress** — Linux `.deb`/`.rpm`/`.AppImage` with a signed updater ship from CI; Windows and macOS are compiled, not packaged |

## License

GPL-3.0. See [LICENSE](LICENSE). The licences of everything shipped inside a package — pdfium, the two
bundled typefaces, the system libraries a package requires but does not ship, and the Rust dependency
graph by licence family — are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Note that GPL-3.0 makes the macOS App Store permanently unavailable for this project. macOS
distribution is planned as a notarised `.dmg`.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first: it says how to build and test, what a good change looks
like in this repository, and which gates a pull request has to pass.
