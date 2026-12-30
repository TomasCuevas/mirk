# Contributing to mirk

Thanks for looking. This is a small, opinionated project, and the fastest way to get a change accepted
is to match the conventions below — they are what the repository's own history looks like.

## What mirk is, in one paragraph

A desktop application that tracks reading progress in PDFs. The plan, every locked decision and the
reasoning behind them live in [`odd/tasks/pdf-progress-tracker.md`](odd/tasks/pdf-progress-tracker.md);
that document is the project's memory and is expected to be read before a non-trivial change. The
whole application is one Rust binary (`mirk-ui`, drawn with GPUI): there is no JavaScript, no Svelte, no
web build and no Bun in this repository.

## Before you write code

1. **Read the feature record.** Larger changes live in `odd/tasks/<feature>.md`, with numbered specs
   (`S1`, `S2`…), a task table and a log of decisions in the reader's own words. If your change
   contradicts a spec, say so in the issue instead of silently diverging — the project records
   corrections, and several specs in there carry a `*(Corrected during …)*` note.
2. **Open an issue** for anything larger than a bug fix. Small fixes with a test are welcome as a PR
   without ceremony.

## Building and testing

```bash
scripts/fetch-pdfium.sh          # once per clone; ~8 MB, gitignored
cargo run -p mirk-ui
cargo test --workspace
```

Requires Rust 1.100 or newer and, on Linux, the Wayland/xkbcommon development files
(`libxkbcommon-dev`, `libwayland-dev`, `pkg-config`, `build-essential`). The X11 backend is the
opt-in `x11` cargo feature and needs `libxkbcommon-x11-dev`, `libx11-dev`, `libxcb1-dev` and
`libxcb-xkb-dev` in addition:

```bash
cargo build -p mirk-ui --features x11
```

The page-counting and reader tests load the native `pdfium` at runtime, so they **fail** without it
rather than skipping — that is deliberate. `scripts/fetch-pdfium.sh` is the reproducible way to get it,
and `MIRK_PDFIUM_LIB` points a test run at a specific file or directory.

There is no browser capture harness. The interface is a GPUI window; on a Wayland session
`WAYLAND_DEBUG=client cargo run -p mirk-ui` shows the toplevel it maps, and the HTML boards in
[`design/`](design/) remain the visual record of what the screens should look like.

## What a good change looks like

- **A test that fails first.** For a behaviour change, write the test, watch it fail for the reason you
  think you are fixing, then fix it. Quote the red in the pull request; a test that never failed proves
  nothing about the defect.
- **Tests that assert observable behaviour**, not internal state: given this input, this is what a
  person sees, and this is what the store holds. A test coupled to private fields breaks on every
  refactor and catches nothing.
- **No invented facts.** "I could not read the file" and "the file is empty" are different answers
  throughout this codebase, and the types say so. Prefer an honest error over a plausible zero.
- **The interface's words live in the catalogue** (`crates/mirk-i18n`), in English and Spanish. No
  string literals in the screens under `crates/mirk-ui/src`.

## Gates your PR has to pass

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p mirk-ui --features x11
scripts/version-sync.sh --check
```

CI runs the same gates, plus a compile matrix for Windows and macOS (their backends are stubs today,
so only compilation is checked there).

## Commits and pull requests

- [Conventional Commits](https://www.conventionalcommits.org/): `feat(ui): …`, `fix(parser): …`,
  `docs(record): …`. The scope is the area you touched.
- Keep a unit reviewable. Behaviour, its tests and the documentation of it land together; a PR far past
  ~400 authored lines is asked to split, and features bigger than that are chained.
- Say what you verified and what you could not. "Verified on the running application" and "not
  verified on a Windows host" are both useful sentences; neither is embarrassing.

## Releases and the update key

A release is a tag plus a human decision. Pushing `v<version>` runs `.github/workflows/release.yml`,
which builds the GPUI binary with `scripts/package-linux.sh` into `.deb`, `.rpm` and `.AppImage`,
signs each bundle with `scripts/sign-artifacts.sh` when the signing key is configured, generates
`latest.json` with `scripts/updater-manifest.sh`, creates a **draft** release with those plus the
GPL-3.0 source tarball, `THIRD-PARTY-NOTICES.md` and `SHA256SUMS`, and stops. Publishing is a click a
maintainer makes after reading the draft: a tag is cheap to push and a published release is not cheap
to un-publish.

`scripts/version-sync.sh --tag` refuses to build a release whose tag disagrees with
`[workspace.package] version` in `Cargo.toml` — that one number is the only place the version lives.

### What's new after an update

Every release must add its user-facing news to the update modal; otherwise a reader who upgrades sees
no explanation of what changed. The modal is built from two files:

- `crates/mirk-ui-model/src/whats_new.rs` — add a `Release` at the **top** of `RELEASES` with the new
  `version`, its `date_key` and the `change_keys` for that version. `parse_version`/`should_show`
  filter releases strictly after the reader's stored version up to the running version; the catalog
  must stay in strict descending semver order. A test fails if the running `CARGO_PKG_VERSION` has no
  entry.
- `crates/mirk-i18n/src/catalog.rs` — add the matching `whatsNew.vX_Y_Z.date` and
  `whatsNew.vX_Y_Z.c1`… keys to `KEYS`, `en` and `es`, using the exact same placeholders in both
  languages. Write one short sentence per change in plain language for all readers, describing what
  they see rather than implementation details (no migrations, tables, crate or file names, or protocol
  jargon). Then bump the pinned key count in `crates/mirk-i18n/src/lib.rs`.

Run `cargo test -p mirk-ui-model whats_new` and `cargo test -p mirk-i18n` before the release tag. The
approved visual reference and wording rules live in `design/v2-screens/` (Ajustes board `11` and
Novedades boards `22`–`25`, indexed in `design/README.md`) and `odd/tasks/whats-new-modal.md`; the modal's trigger and dismissal are in
`crates/mirk-ui/src/whats_new.rs` and `crates/mirk-ui/src/state.rs`.

mirk updates itself, and that needs a minisign signing key pair.

- **The public key** lives in `crates/mirk-ui/src/updater.rs` as `PUBLIC_KEY`: the base64 of the whole
  minisign `.pub` file, comment line included. It ships inside every copy that is installed, which is
  exactly why it cannot be changed later.
- **The private key** never enters this repository, an issue, or a chat. It exists as two repository
  secrets: `TAURI_SIGNING_PRIVATE_KEY` (the base64 of the minisign secret key file) and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (the password the key was generated with — mirk's key has one).
  The names are older than the GPUI shell, from when the Tauri CLI did the signing; `scripts/sign-artifacts.sh`
  now hands the same two values to `minisign` itself, so the secrets did not have to be rotated for a
  rename.

```bash
minisign -G -p ~/.minisign/mirk.pub -s ~/.minisign/mirk.key   # once; it asks for a password
base64 --wrap=0 ~/.minisign/mirk.pub                          # the value for PUBLIC_KEY
base64 --wrap=0 ~/.minisign/mirk.key | gh secret set TAURI_SIGNING_PRIVATE_KEY
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD              # interactive: `gh` reads it without echoing
```

Both secrets are needed when the key has a password — mirk's does. `gh secret set NAME` with no value prompts
for it, which keeps the password out of your shell history; `--body` would put it there. `gh secret list` shows
the names and when each was last updated, never the values.

**Back the private key up, in two places, before the first release — it is part of the product.** The
public key is baked into the copies already installed, so a lost private key means those copies cannot
verify any future release, and no later version can repair that: the only remedy is asking every reader to
download a new build by hand. A leaked private key is a rotation, and a rotation has the same consequence
for installed copies — generate a new pair, replace the public key, and say so in the release notes.

Packing and signing locally uses the same scripts the workflow does (they need `dpkg-dev`, `rpm`,
`appimagetool` and `minisign`):

```bash
scripts/package-linux.sh --out dist/
export TAURI_SIGNING_PRIVATE_KEY="$(base64 --wrap=0 ~/.minisign/mirk.key)"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="…"    # the key's own password
scripts/sign-artifacts.sh dist/Mirk_*.deb dist/Mirk-*.rpm dist/Mirk_*.AppImage
```

Without the two environment variables the workflow still builds a draft — unsigned, with no `.sig` and
no `latest.json`, and it says so in the run summary rather than failing a fork outright. The release is
deliberately **not** marked pre-release: GitHub serves `/releases/latest/download/latest.json` from the
newest release that is neither a draft nor a pre-release, so a marked one would be invisible to the
updater. `0.x` already says pre-1.0, and the release body says pre-alpha in words.

## Licensing

mirk is **GPL-3.0**. By contributing you agree your work is licensed under the same terms. New
dependencies must be GPL-3.0 compatible: permissive licences are fine (MIT, Apache-2.0, BSD, ISC,
Zlib), MPL-2.0 is fine, and anything copyleft-incompatible is not. Add what you introduce to
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
