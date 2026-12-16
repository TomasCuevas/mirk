#!/usr/bin/env bash
#
# Builds the GPUI binary and packages it as the three Linux bundles the release promises:
# `.deb`, `.rpm` and `.AppImage` (T13, S3 of `odd/tasks/ci-and-release.md`).
#
# The packaging contract is the user-visible shape the previous Tauri bundles carried:
#   * binary at `/usr/bin/mirk-ui`, desktop entry `mirk.desktop` with the same name, comment,
#     category and icon identity;
#   * the pdfium native library at `/usr/lib/Mirk/pdfium/` — the path `crates/mirk-ui`'s packaging
#     resolver finds from the executable's own location, and the same resource directory the Tauri
#     bundles used (`usr/lib/Mirk/pdfium/libpdfium.so`, L6 of `odd/tasks/ci-and-release.md`);
#   * artifacts named `Mirk_<version>_amd64.deb`, `Mirk-<version>-1.x86_64.rpm` and
#     `Mirk_<version>_amd64.AppImage`, the names the updater manifest keys follow.
#
# The AppImage is built with `appimagetool` (run with `APPIMAGE_EXTRACT_AND_RUN=1` so a runner
# without FUSE can still execute it). Its official runtime exports `$APPIMAGE` to `AppRun`, which
# this script's `AppRun` preserves into the executable; the shell's updater refuses to replace an
# AppImage whose path it cannot learn, so that export is part of the install contract.
#
# Usage:
#   scripts/package-linux.sh --out <directory> [--version <x.y.z>]
#
# Environment:
#   APPIMAGETOOL   path or name of appimagetool (default: appimagetool on PATH)
#   CARGO_TARGET_DIR  respected like cargo does
#
# Requires cargo, dpkg-deb, dpkg-shlibdeps, rpmbuild, appimagetool and squashfs-tools (through
# appimagetool). Every missing tool and missing input fails loudly.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out_dir=""
version=""

die() {
    printf 'package-linux: %s\n' "$*" >&2
    exit 1
}

usage() {
    printf 'usage: scripts/package-linux.sh --out <directory> [--version <x.y.z>]\n' >&2
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --out)
            [ "$#" -ge 2 ] || { usage; die "--out needs a directory"; }
            out_dir="$2"
            shift 2
            ;;
        --version)
            [ "$#" -ge 2 ] || { usage; die "--version needs a value"; }
            version="$2"
            shift 2
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            usage
            die "unknown argument '$1'"
            ;;
    esac
done

[ -n "${out_dir}" ] || { usage; die "--out is required"; }

if [ -z "${version}" ]; then
    version="$(awk '
        /^[[:space:]]*\[/ {
            section = $0
            sub(/^[[:space:]]*\[/, "", section)
            sub(/\][[:space:]]*(#.*)?$/, "", section)
            next
        }
        section == "workspace.package" && /^[[:space:]]*version[[:space:]]*=/ {
            line = $0
            sub(/^[[:space:]]*version[[:space:]]*=[[:space:]]*"/, "", line)
            sub(/".*$/, "", line)
            print line
            exit
        }
    ' "${root}/Cargo.toml")"
fi
[ -n "${version}" ] || die "could not read the workspace version from ${root}/Cargo.toml"

case "$(uname -m)" in
    x86_64)
        deb_arch="amd64"
        rpm_arch="x86_64"
        appimage_arch="x86_64"
        ;;
    *)
        die "only x86_64 Linux packages are defined (this host is $(uname -m)); extend the artifact names and the updater manifest together before adding another architecture"
        ;;
esac

need() {
    command -v "$1" > /dev/null 2>&1 || die "required tool '$1' is not installed"
}

need cargo
need dpkg-deb
need dpkg-shlibdeps
need rpmbuild
need install
need find
need cp
need du
need sha256sum

appimagetool="${APPIMAGETOOL:-appimagetool}"
if [ -x "${appimagetool}" ]; then
    :
elif command -v "${appimagetool}" > /dev/null 2>&1; then
    appimagetool="$(command -v "${appimagetool}")"
else
    die "appimagetool is not installed; set APPIMAGETOOL or put appimagetool on PATH"
fi

pdfium_dir="${root}/vendor/pdfium/lib"
[ -s "${pdfium_dir}/libpdfium.so" ] || die "vendor/pdfium/lib/libpdfium.so is missing or empty; run scripts/fetch-pdfium.sh first"

cargo_target_dir="${CARGO_TARGET_DIR:-target}"
case "${cargo_target_dir}" in
    /*) ;;
    *) cargo_target_dir="${root}/${cargo_target_dir}" ;;
esac

# The package must carry the X11 backend as well as Wayland: a stock Ubuntu desktop can be either
# session, and an X11 session has no Wayland socket. `libxkbcommon-x11-dev` is declared in the
# workflows that run this script.
(
    cd "${root}"
    CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" cargo build --release -p mirk-ui --features x11
)

binary="${cargo_target_dir}/release/mirk-ui"
[ -x "${binary}" ] || die "the release binary ${binary} was not produced"

mkdir -p "${out_dir}"
out_dir="$(cd "${out_dir}" && pwd)"

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT

tree="${work}/tree"
mkdir -p "${tree}"

# --- the files every package carries -----------------------------------------------------------

install -Dm755 "${binary}" "${tree}/usr/bin/mirk-ui"

mkdir -p "${tree}/usr/share/applications"
cat > "${tree}/usr/share/applications/mirk.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Mirk
Comment=Track how far you have read in every PDF you own.
Exec=mirk-ui
Icon=mirk
StartupWMClass=mirk
Terminal=false
Categories=Office;
DESKTOP
chmod 0644 "${tree}/usr/share/applications/mirk.desktop"

install -Dm644 "${root}/crates/mirk-ui/assets/app-icons/32x32.png" \
    "${tree}/usr/share/icons/hicolor/32x32/apps/mirk.png"
install -Dm644 "${root}/crates/mirk-ui/assets/app-icons/64x64.png" \
    "${tree}/usr/share/icons/hicolor/64x64/apps/mirk.png"
install -Dm644 "${root}/crates/mirk-ui/assets/app-icons/128x128.png" \
    "${tree}/usr/share/icons/hicolor/128x128/apps/mirk.png"
install -Dm644 "${root}/crates/mirk-ui/assets/app-icons/128x128@2x.png" \
    "${tree}/usr/share/icons/hicolor/256x256/apps/mirk.png"
install -Dm644 "${root}/crates/mirk-ui/assets/app-icons/icon.png" \
    "${tree}/usr/share/icons/hicolor/512x512/apps/mirk.png"

# The same directory the Tauri bundle resources copied to (`<resources>/pdfium/`), and the one
# `crates/mirk-ui/src/packaging.rs` resolves from `/usr/bin/mirk-ui` in a package or AppImage.
mkdir -p "${tree}/usr/lib/Mirk/pdfium"
cp -a "${pdfium_dir}/." "${tree}/usr/lib/Mirk/pdfium/"
if [ -f "${root}/vendor/pdfium/LICENSE" ]; then
    install -Dm644 "${root}/vendor/pdfium/LICENSE" \
        "${tree}/usr/share/doc/mirk/pdfium-LICENSE"
fi

# The two typefaces are compiled into the binary (`include_bytes!` in `crates/mirk-ui/src/theme.rs`),
# so their licence travels in the package beside the pdfium one: SIL OFL 1.1 requires the licence
# text to accompany the font software, and an installed copy carries the fonts with no other file
# naming them. The texts live in `scripts/licenses/` because the fonts are copied from the old web
# shell into `crates/mirk-ui/assets/fonts/` and the licence has to travel with the package.
for licence in OFL-Inter.txt OFL-InstrumentSerif.txt; do
    install -Dm644 "${root}/scripts/licenses/${licence}" \
        "${tree}/usr/share/doc/mirk/${licence}"
done

# --- .deb --------------------------------------------------------------------------------------

deb_root="${work}/deb"
mkdir -p "${deb_root}/DEBIAN"
cp -a "${tree}/." "${deb_root}/"

shlibs_dir="${work}/shlibs"
mkdir -p "${shlibs_dir}/debian"
cat > "${shlibs_dir}/debian/control" <<'CONTROL'
Source: mirk
Section: utils
Priority: optional
Maintainer: Tomás Cuevas
Standards-Version: 4.6.0

Package: mirk
Architecture: any
Depends: ${misc:Depends}
Description: Track how far you have read in every PDF you own.
CONTROL

if ! shlibs="$(cd "${shlibs_dir}" && dpkg-shlibdeps -O "${tree}/usr/bin/mirk-ui" 2>&1)"; then
    die "dpkg-shlibdeps could not compute the package dependencies: ${shlibs}"
fi
depends="$(printf '%s\n' "${shlibs}" | sed -n 's/^shlibs:Depends=//p' | tail -n 1)"
[ -n "${depends}" ] || die "dpkg-shlibdeps produced no shlibs:Depends for mirk-ui: ${shlibs}"

installed_kb="$(du -sk "${tree}" | cut -f1)"
cat > "${deb_root}/DEBIAN/control" <<CONTROL
Package: mirk
Version: ${version}
Section: utils
Priority: optional
Architecture: ${deb_arch}
Maintainer: Tomás Cuevas
Depends: ${depends}
Installed-Size: ${installed_kb}
Description: Track how far you have read in every PDF you own.
 mirk keeps a library of the PDFs you read and remembers how far into each one you got, so reading
 progress stops dying with the window you closed it in. It recovers progress your other viewers
 already recorded, renders covers, and keeps folders you nominate in sync.
CONTROL
chmod 0755 "${deb_root}/DEBIAN"
chmod 0644 "${deb_root}/DEBIAN/control"

deb_output="${out_dir}/Mirk_${version}_${deb_arch}.deb"
dpkg-deb --build --root-owner-group "${deb_root}" "${deb_output}"

# --- .rpm --------------------------------------------------------------------------------------

rpm_top="${work}/rpmbuild"
mkdir -p "${rpm_top}/BUILD" "${rpm_top}/RPMS" "${rpm_top}/SOURCES" "${rpm_top}/SPECS" "${rpm_top}/SRPMS"

rpm_tree="${work}/rpm-tree"
cp -a "${tree}" "${rpm_tree}"

spec="${work}/mirk.spec"
cat > "${spec}" <<SPEC
%global debug_package %{nil}
Name: Mirk
Version: ${version}
Release: 1
Summary: Track how far you have read in every PDF you own.
License: GPL-3.0
URL: https://github.com/TomasCuevas/mirk
AutoReqProv: yes

%description
mirk keeps a library of the PDFs you read and remembers how far into each one you got, so reading
progress stops dying with the window you closed it in. It recovers progress your other viewers
already recorded, renders covers, and keeps folders you nominate in sync.

%prep
%build

%install
mkdir -p %{buildroot}
cp -a ${rpm_tree}/. %{buildroot}/

%files
%defattr(-,root,root,-)
/usr/bin/mirk-ui
/usr/lib/Mirk/pdfium
/usr/share/applications/mirk.desktop
/usr/share/icons/hicolor
/usr/share/doc/mirk
SPEC

# `%files` carries `/usr/share/doc/mirk` only when a licence text was copied there.
if [ ! -e "${rpm_tree}/usr/share/doc/mirk" ]; then
    sed -i '/^\/usr\/share\/doc\/mirk$/d' "${spec}"
fi

rpmbuild -bb --define "_topdir ${rpm_top}" "${spec}"
rpm_output="${out_dir}/Mirk-${version}-1.${rpm_arch}.rpm"
rpm_built="$(find "${rpm_top}/RPMS" -maxdepth 2 -type f -name "Mirk-${version}-1.${rpm_arch}.rpm" | head -n 1)"
[ -n "${rpm_built}" ] || die "rpmbuild produced no Mirk-${version}-1.${rpm_arch}.rpm in ${rpm_top}/RPMS"
cp "${rpm_built}" "${rpm_output}"

# --- .AppImage ---------------------------------------------------------------------------------

appdir="${work}/Mirk.AppDir"
mkdir -p "${appdir}"
cp -a "${tree}/." "${appdir}/"
install -Dm644 "${root}/crates/mirk-ui/assets/app-icons/128x128@2x.png" "${appdir}/mirk.png"
install -Dm644 "${tree}/usr/share/applications/mirk.desktop" "${appdir}/mirk.desktop"

cat > "${appdir}/AppRun" <<'APPRUN'
#!/bin/sh
# The AppImage runtime exports APPIMAGE (the absolute path of the running file) to AppRun, and the
# shell's updater needs it to verify and atomically replace this AppImage in place. `exec` keeps it.
set -eu
here="$(dirname "$(readlink -f "$0")")"
export PATH="${here}/usr/bin:${PATH:-/usr/bin:/bin}"
exec "${here}/usr/bin/mirk-ui" "$@"
APPRUN
chmod 0755 "${appdir}/AppRun"

appimage_output="${out_dir}/Mirk_${version}_${deb_arch}.AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="${appimage_arch}" "${appimagetool}" --no-appstream \
    "${appdir}" "${appimage_output}"

for artifact in "${deb_output}" "${rpm_output}" "${appimage_output}"; do
    [ -s "${artifact}" ] || die "expected artifact ${artifact} was not produced"
done

printf 'package-linux: built\n'
ls -l "${deb_output}" "${rpm_output}" "${appimage_output}"
