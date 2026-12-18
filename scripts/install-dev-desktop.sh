#!/usr/bin/env bash
#
# Registers the development build as its own desktop application: `mirk-dev.desktop` with
# `StartupWMClass=mirk-dev` and the `mirk-dev` icon family in the user's XDG data directory.
#
# Why this exists: GNOME resolves a window's dock and alt-tab icon through the desktop entry whose
# file name matches the window's app id, and then through the hicolor icon theme. A packaged build
# ships `/usr/share/applications/mirk.desktop` with `Icon=mirk`; a debug build presents
# `APP_ID = "mirk-dev"` and has no entry of its own. This script installs that separate entry and
# the five `mirk-dev` icon sizes, so the development copy sits beside the installed Mirk instead of
# shadowing it. Writing `mirk.desktop` or `apps/mirk.png` here would hijack the installed app's
# launcher and icons: opening "Mirk" would run the debug binary, and its updater would refuse to
# install an update because a development build is not a package.
#
# It also removes the old development artifacts that used the shared `mirk` names: a
# `~/.local/share/applications/mirk.desktop` whose Exec points inside this repository's `target/`
# directory, and `mirk.png` copies byte-identical to the committed development icons. A packaged
# `mirk.desktop` or any other icon stays untouched.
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
#   rm -f "${XDG_DATA_HOME:-$HOME/.local/share}/applications/mirk-dev.desktop"
#   rm -f "${XDG_DATA_HOME:-$HOME/.local/share}"/icons/hicolor/{32x32,64x64,128x128,256x256,512x512}/apps/mirk-dev.png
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
entry="${applications}/mirk-dev.desktop"

for size in 32x32.png 64x64.png 128x128.png 128x128@2x.png icon.png; do
    [ -f "${icons_root}/${size}" ] || die "the app icon ${icons_root}/${size} is missing"
done

# Remove the old development entry only when it pointed at this repository's build directory.
# A packaged system entry or a user entry pointing elsewhere is never touched.
legacy_entry="${applications}/mirk.desktop"
if [ -f "${legacy_entry}" ] && grep -q '^Exec=' "${legacy_entry}" && grep -qF "${root}/target/" "${legacy_entry}"; then
    rm -f "${legacy_entry}"
    printf 'install-dev-desktop: removed old development entry %s\n' "${legacy_entry}"
fi

# Remove old development icon copies only when they are the exact committed asset. A shortcut or
# another icon under the `mirk` name stays where it is.
remove_legacy_icon() {
    source="$1"
    target="$2"
    if [ -f "${target}" ] && cmp -s "${source}" "${target}"; then
        rm -f "${target}"
        printf 'install-dev-desktop: removed old development icon %s\n' "${target}"
    fi
}
remove_legacy_icon "${icons_root}/32x32.png" "${icons}/32x32/apps/mirk.png"
remove_legacy_icon "${icons_root}/64x64.png" "${icons}/64x64/apps/mirk.png"
remove_legacy_icon "${icons_root}/128x128.png" "${icons}/128x128/apps/mirk.png"
remove_legacy_icon "${icons_root}/128x128@2x.png" "${icons}/256x256/apps/mirk.png"
remove_legacy_icon "${icons_root}/icon.png" "${icons}/512x512/apps/mirk.png"

# A desktop entry's Exec argument is quoted when it holds a reserved character; quoting always is
# valid, and the double quote, backtick, dollar sign, percent and backslash inside it are escaped as
# the Desktop Entry specification requires (a literal `%` would otherwise start a field code).
escaped_exec="$(printf '%s' "${binary}" | sed 's/[\\"`$%]/\\&/g')"

mkdir -p "${applications}"
cat > "${entry}" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Mirk (dev)
Comment=Development build of Mirk; installs and updates never touch the packaged application.
Exec="${escaped_exec}"
Icon=mirk-dev
StartupWMClass=mirk-dev
Terminal=false
Categories=Office;
DESKTOP
chmod 0644 "${entry}"

# Five sizes under the `mirk-dev` icon name, beside the installed package's `mirk` icons.
install -Dm644 "${icons_root}/32x32.png" "${icons}/32x32/apps/mirk-dev.png"
install -Dm644 "${icons_root}/64x64.png" "${icons}/64x64/apps/mirk-dev.png"
install -Dm644 "${icons_root}/128x128.png" "${icons}/128x128/apps/mirk-dev.png"
install -Dm644 "${icons_root}/128x128@2x.png" "${icons}/256x256/apps/mirk-dev.png"
install -Dm644 "${icons_root}/icon.png" "${icons}/512x512/apps/mirk-dev.png"

# The caches are derived from those two folders; without the refresh an existing session keeps
# resolving the old names against the cache it built at login. Both tools are optional, so a
# machine that lacks them still gets the files and picks them up at the next session.
if command -v gtk-update-icon-cache > /dev/null 2>&1; then
    gtk-update-icon-cache -f -t -q "${icons}" 2>/dev/null || true
fi
if command -v update-desktop-database > /dev/null 2>&1; then
    update-desktop-database -q "${applications}" 2>/dev/null || true
fi

printf 'install-dev-desktop: installed the development entry and icons\n'
printf '  %s\n' "${entry}"
printf '  %s\n' "${icons}/32x32/apps/mirk-dev.png" \
    "${icons}/64x64/apps/mirk-dev.png" \
    "${icons}/128x128/apps/mirk-dev.png" \
    "${icons}/256x256/apps/mirk-dev.png" \
    "${icons}/512x512/apps/mirk-dev.png"
