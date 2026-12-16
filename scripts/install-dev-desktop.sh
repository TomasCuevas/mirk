#!/usr/bin/env bash
#
# Installs the development build's desktop entry and icon for the current user (T21, S2).
#
# Why this exists: GNOME resolves a window's dock and alt-tab icon through the desktop entry whose
# file name matches the window's app id (`mirk.desktop` with `Icon=mirk`) and then through the
# hicolor icon theme. A packaged build ships both under `/usr/share`, but a development run
# (`target/debug/mirk-ui`) has no installed desktop entry: the app id and name resolve, the icon
# does not. This writes the same entry and the five icon sizes into the user's own XDG data
# directory (`~/.local/share` by default), with `Exec` pointing at the built binary, and refreshes
# the icon cache so a running desktop picks them up.
#
# Usage:
#   scripts/install-dev-desktop.sh [--binary <path>]
#
#   --binary   the executable the entry launches (default: <CARGO_TARGET_DIR or repo>/target/debug/mirk-ui)
#
# Environment:
#   CARGO_TARGET_DIR   respected like cargo does
#   XDG_DATA_HOME      where the entry and icons are written (default: ~/.local/share)
#
# Uninstall:
#   rm -f "${XDG_DATA_HOME:-$HOME/.local/share}/applications/mirk.desktop"
#   rm -f "${XDG_DATA_HOME:-$HOME/.local/share}"/icons/hicolor/{32x32,64x64,128x128,256x256,512x512}/apps/mirk.png
#   gtk-update-icon-cache -f -t -q "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"   # if installed
#   update-desktop-database -q "${XDG_DATA_HOME:-$HOME/.local/share}/applications"        # if installed

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"

die() {
    printf 'install-dev-desktop: %s\n' "$*" >&2
    exit 1
}

usage() {
    printf 'usage: scripts/install-dev-desktop.sh [--binary <path>]\n' >&2
}

cargo_target_dir="${CARGO_TARGET_DIR:-target}"
case "${cargo_target_dir}" in
    /*) ;;
    *) cargo_target_dir="${root}/${cargo_target_dir}" ;;
esac
binary="${cargo_target_dir}/debug/mirk-ui"

while [ "$#" -gt 0 ]; do
    case "$1" in
        --binary)
            [ "$#" -ge 2 ] || { usage; die "--binary needs a path"; }
            binary="$2"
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

need() {
    command -v "$1" > /dev/null 2>&1 || die "required tool '$1' is not installed"
}

need install
[ -x "${binary}" ] || die "the development binary ${binary} is not built; run \`CARGO_BUILD_JOBS=2 cargo build -p mirk-ui\` first"
binary="$(cd "$(dirname "${binary}")" && pwd)/$(basename "${binary}")"

applications="${data_home}/applications"
icons="${data_home}/icons/hicolor"
icons_root="${root}/crates/mirk-ui/assets/app-icons"

for size in 32x32.png 64x64.png 128x128.png 128x128@2x.png icon.png; do
    [ -f "${icons_root}/${size}" ] || die "the app icon ${icons_root}/${size} is missing"
done

# A desktop entry's Exec argument is quoted when it holds a reserved character; quoting always is
# valid, and the double quote, backtick, dollar sign, percent and backslash inside it are escaped as
# the Desktop Entry specification requires (a literal `%` would otherwise start a field code).
escaped_exec="$(printf '%s' "${binary}" | sed 's/[\\"`$%]/\\&/g')"

mkdir -p "${applications}"
cat > "${applications}/mirk.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Mirk
Comment=Track how far you have read in every PDF you own.
Exec="${escaped_exec}"
Icon=mirk
StartupWMClass=mirk
Terminal=false
Categories=Office;
DESKTOP
chmod 0644 "${applications}/mirk.desktop"

# The same five sizes the packaged entry carries (`scripts/package-linux.sh`), so a dev run and an
# installed one show the same icon at every scale.
install -Dm644 "${icons_root}/32x32.png" "${icons}/32x32/apps/mirk.png"
install -Dm644 "${icons_root}/64x64.png" "${icons}/64x64/apps/mirk.png"
install -Dm644 "${icons_root}/128x128.png" "${icons}/128x128/apps/mirk.png"
install -Dm644 "${icons_root}/128x128@2x.png" "${icons}/256x256/apps/mirk.png"
install -Dm644 "${icons_root}/icon.png" "${icons}/512x512/apps/mirk.png"

# The caches are derived from those two folders; without the refresh an existing session keeps
# resolving `Icon=mirk` against the cache it built at login. Both tools are optional, so a machine
# that lacks them still gets the files and picks them up at the next session.
if command -v gtk-update-icon-cache > /dev/null 2>&1; then
    gtk-update-icon-cache -f -t -q "${icons}"
fi
if command -v update-desktop-database > /dev/null 2>&1; then
    update-desktop-database -q "${applications}"
fi

printf 'install-dev-desktop: installed\n'
printf '  %s\n' "${applications}/mirk.desktop"
printf '  %s\n' "${icons}/32x32/apps/mirk.png" \
    "${icons}/64x64/apps/mirk.png" \
    "${icons}/128x128/apps/mirk.png" \
    "${icons}/256x256/apps/mirk.png" \
    "${icons}/512x512/apps/mirk.png"
