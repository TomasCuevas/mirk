# Third-party notices

mirk itself is licensed **GPL-3.0** — see [`LICENSE`](LICENSE). This file lists the third-party
components that are shipped inside a released package, plus the system libraries a package depends on
without shipping. GPL-3.0 requires the first group to be documented; the second is documented because a
user is entitled to know what has to be present for the application to work.

Generated on 2026-12-15 from the dependency graph of `0.3.0`. Regenerate with the commands in
[“How this list is produced”](#how-this-list-is-produced) rather than editing it by hand.

## Shipped inside the package

| Component | Version | Licence | Where it lands |
| --- | --- | --- | --- |
| **pdfium** (native PDF parser) | build supplied, from [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) | **BSD-3-Clause** | `/usr/lib/Mirk/pdfium/libpdfium.so`, bundled by `scripts/package-linux.sh` |
| **SQLite** (compiled in by `libsqlite3-sys` with the `bundled` feature) | bundled by `libsqlite3-sys` 0.30.1 | **Public domain** | Compiled into the binary; the Rust wrapper is MIT |
| **Inter** (interface typeface) | 400 / 500 / 600, static TTFs | **SIL OFL 1.1** | `crates/mirk-ui/assets/fonts/Inter-*.ttf`, compiled into the binary |
| **Instrument Serif** (screen titles) | Regular, static TTF | **SIL OFL 1.1** | `crates/mirk-ui/assets/fonts/InstrumentSerif-Regular.ttf`, compiled into the binary |

Both typefaces are embedded in the executable (`include_bytes!` in `crates/mirk-ui/src/theme.rs`), so
their licence texts travel in the package at `/usr/share/doc/mirk/`. The licence texts live in the
repository and are installed by `scripts/package-linux.sh`: `scripts/licenses/OFL-Inter.txt` and
`scripts/licenses/OFL-InstrumentSerif.txt`. The pdfium licence text comes with the download
`scripts/fetch-pdfium.sh` performs (`vendor/pdfium/LICENSE`, gitignored) and is installed as
`/usr/share/doc/mirk/pdfium-LICENSE`.

The reader renders PDFs through pdfium inside the process — there is no JavaScript PDF engine in the
application since T14 removed the web shell, so no pdf.js licence applies.

## System libraries: required, not shipped

None of these are bundled. The package's `Depends` come from `dpkg-shlibdeps` over the executable;
what is *loaded at runtime* is named here because a link-time dependency list does not show it.

| Component | Licence | Platform | Note |
| --- | --- | --- | --- |
| **libxkbcommon** | MIT | Linux | Keyboard keymap and state. Linked directly (`libxkbcommon.so.0`). |
| **libxkbcommon-x11** | MIT | Linux | Only in the build carrying the X11 backend (`--features x11`); linked directly. |
| **libwayland-client**, **libwayland-egl** | MIT | Linux | Wayland protocol and EGL surface; loaded at runtime (`libwayland-*.so`). |
| **Vulkan loader and driver** | Apache-2.0 (loader); the driver is the distribution's, commonly Mesa | Linux | Rendering goes through Vulkan; loaded at runtime (`libvulkan.so.1`). A machine without a Vulkan driver gets no window. |
| **libdbus-1** | AFL-2.1 or GPL-2.0-or-later (dual) | Linux | Session bus client; loaded at runtime. Carries the tray (`StatusNotifierItem`) and the native file pickers. |
| **xdg-desktop-portal** | LGPL-2.1-or-later | Linux | The desktop service the folder and image pickers ask (through the portal over the session bus). It is a running service, not a library the binary loads. |
| **A StatusNotifierItem host** | — | Linux | The tray needs something to show it. A stock GNOME 46 desktop has none until an AppIndicator/KStatusNotifierItem extension is installed — a documented limitation of the platform, not of the package. |

There is no WebKitGTK, GTK 3, libappindicator or WebView2 requirement any more: the interface is drawn
by GPUI, the tray uses the pure-Rust `ksni` backend and the file pickers use the desktop portal.

## Rust dependencies

701 packages in the resolution, including this workspace's own nine GPL-3.0 crates. Almost all of them
are permissive, and the list below is by licence family rather than by package, because that is the
fact a notice has to convey. The count covers every target the graph resolves for (the GPUI platform
crates carry Windows, macOS and iOS dependencies), so it is larger than the set compiled into the
Linux binary.

| Licences | Packages |
| --- | --- |
| MIT OR Apache-2.0 (both spellings included) | 418 |
| MIT alone | 141 |
| MIT OR Apache-2.0 OR Zlib (any of the three) | 26 |
| Apache-2.0 alone | 24 |
| Unicode-3.0 | 22 |
| Unlicense OR MIT | 13 |
| GPL-3.0 (this workspace) | 9 |
| BSD-3-Clause | 8 |
| ISC | 5 |
| MIT OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | 5 |
| BSD-2-Clause | 4 |
| **MPL-2.0** | **3** — `cbindgen`, `dwrote`, `option-ext` |
| Zlib alone | 3 |
| MIT OR Apache-2.0 OR BSD-2-Clause | 3 |
| Apache-2.0 OR BSD-3-Clause | 2 |
| MIT OR Apache-2.0 OR LGPL-2.1-or-later | 2 — `r-efi`, which offers a permissive option |
| Apache-2.0 AND MIT | 1 — `dpi` |
| Apache-2.0 AND ISC | 1 — `ring` (the updater's TLS) |
| MIT OR Apache-2.0 OR ISC | 1 — `rustls` |
| Zero-clause BSD OR MIT OR Apache-2.0 | 1 — `adler2` |
| MIT OR Apache-2.0 OR CC0-1.0 OR MIT-0 | 1 |
| Apache-2.0 OR CC0-1.0 | 1 |
| (Apache-2.0 OR MIT) AND BSD-3-Clause | 1 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 — `unicode-ident` |
| (MIT OR Apache-2.0) AND NCSA | 1 — `libfuzzer-sys`, in the resolution only (a dev-dependency of a dependency, never compiled into the binary) |
| Apache-2.0 OR BSL-1.0 | 1 — `ryu`, which offers a permissive option |
| Apache-2.0 OR GPL-2.0-only | 1 — `self_cell`, which offers a permissive option |
| Unlicense alone | 1 — `ksni`, the tray's StatusNotifierItem backend |
| CDLA-Permissive-2.0 | 1 — `webpki-roots`, the root certificates the updater's TLS trusts |

**Total: 701 packages.** The counts are computed, not estimated — they come from the command at the
bottom of this file, and they are meant to be re-run rather than trusted.

Notes on the families worth naming, because they are the ones a reader will stop at:

- **MPL-2.0** is file-level copyleft: it is compatible with GPL-3.0, and its obligation — publish
  modifications to *those files* — is satisfied by mirk being GPL-3.0 and public. mirk does not patch
  them. `cbindgen` is a build tool of the macOS/iOS platform crate, `dwrote` is a Windows font
  fallback, `option-ext` is a path helper behind the font kit.
- **ISC** is a permissive licence that is not MIT (an earlier draft of the project plan assumed MIT and
  was corrected). `inotify` is what watches the reader's folders on Linux, `ring` and `rustls-webpki`
  are the updater's TLS, `libloading` is what loads Vulkan and the Wayland libraries at runtime, and
  `untrusted` is a parser `rustls-webpki` uses.
- **CDLA-Permissive-2.0** covers data, not code: `webpki-roots` is the certificate bundle the updater's
  HTTPS client trusts.
- The three dual-licensed crates with a copyleft option (`r-efi`, `self_cell`, `ryu`) are used under
  their permissive option.

Notable direct dependencies, all permissive: `gpui` and `gpui_platform` (**Apache-2.0**),
`rfd` (MIT — the native file pickers), `tray-icon` (MIT OR Apache-2.0) with `ksni` (Unlicense),
`minisign-verify` (MIT — the update signature check), `base64` (MIT OR Apache-2.0), `ureq` (MIT OR
Apache-2.0 — the updater's HTTP client), `image` (MIT OR Apache-2.0) and `png` (MIT OR Apache-2.0 —
the reader's page textures and the tray icon), `wgpu` / `resvg` / `cosmic-text` (MIT OR Apache-2.0,
through GPUI), `rusqlite` and `libsqlite3-sys` (MIT), `pdfium-render` (MIT OR Apache-2.0), `lopdf` (MIT — reads and
rewrites the PDF's own metadata when the reader opts in), `libc` (MIT OR Apache-2.0 — file flags and
extended attributes of the rewritten PDF), `serde`, `serde_json`, `sha2` and `thiserror`
(MIT OR Apache-2.0), `inotify` (ISC).

## How this list is produced

```bash
# Rust: every package in the resolution, its version and its declared licence
cargo metadata --format-version 1 | python3 -c '
import json,sys,collections
packages = json.load(sys.stdin)["packages"]
for licence, count in collections.Counter(p.get("license") or "(none)" for p in packages).most_common():
    print(f"{count:4d}  {licence}")
'

# The native library and the fonts are not in that graph: they are listed by hand above, and the
# pdfium licence text comes with the download scripts/fetch-pdfium.sh performs. The two font licence
# texts are committed under scripts/licenses/.
```

If a release ever ships a dependency this file does not mention, the release is wrong, not this list.
