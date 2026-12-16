#!/usr/bin/env bash
#
# The version has one source: `Cargo.toml`'s `[workspace.package] version` (S4 of
# `odd/tasks/ci-and-release.md`).
#
# Why it needs one at all: a release used to be able to update two of the three places the version
# lives and publish a binary whose `--version`, whose `.deb` metadata and whose tag disagreed. The
# user-visible consequence is an installed app that lies about what it is — and, once the updater
# exists, an update check that compares the wrong number against `latest.json`.
#
# The source of truth is Cargo.toml because the GPUI Linux packagers read it: `crates/mirk-ui`'s
# binary and the deb/rpm/AppImage metadata all come from the workspace version, so it is the one that
# cannot be wrong without the artifacts being wrong too. Since T14 removed the Tauri and web shells
# there is no second file to write into, so `--check` guards a different invariant instead: that every
# workspace member inherits the workspace version (`version.workspace = true`) rather than pinning a
# number of its own, which is how a crate drifts away from the tag it was released under.
#
# Usage:
#   scripts/version-sync.sh --check         # exit 1 when the version or a member's inheritance is wrong; write nothing
#   scripts/version-sync.sh --print         # print the canonical version and exit
#   scripts/version-sync.sh --tag v0.1.0    # exit 1 unless the tag matches the canonical version
#
# `--check` is what CI runs on every change; `--tag` is what the release runs against the pushed tag.
# Both are read-only.
#
# Requires only bash, awk, grep and coreutils. Deliberately no `jq`: this script must work on the
# smallest runner and on a laptop that never installed it.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cargo_toml="${root}/Cargo.toml"

die() {
    printf 'version-sync: %s\n' "$*" >&2
    exit 1
}

# --- reading -----------------------------------------------------------------------------------
#
# The extraction is deliberately textual and anchored rather than a Cargo parse: this is one file
# with one known shape, and a parser dependency would be a heavier promise than the job needs. The
# reader matches a leading key in the right section, so a nested `version` elsewhere in the file
# cannot be picked up by accident.

# The `version` key of Cargo.toml's `[workspace.package]` section, and only that section: the same
# file has `version = "..."` under `[workspace.dependencies]` for crates.io dependencies, and picking
# one of those up would silently pin the wrong number.
read_cargo_workspace_version() {
    awk '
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
    ' "$1"
}

# The paths `[workspace] members` lists, one per line, comments and indentation stripped.
read_workspace_members() {
    awk '
        /^[[:space:]]*members[[:space:]]*=[[:space:]]*\[/ { inside = 1 }
        inside {
            line = $0
            sub(/#.*$/, "", line)
            if (!started) {
                sub(/^[^[]*\[/, "", line)
                started = 1
            }
            if (match(line, /\]/)) {
                line = substr(line, 1, RSTART - 1)
                inside = 0
            }
            gsub(/[",[:space:]]/, "", line)
            if (line != "") print line
        }
    ' "$1"
}

# `yes` when the member's `[package]` inherits the workspace version, `no` when it pins its own.
member_inherits_workspace_version() {
    awk '
        /^[[:space:]]*\[/ {
            section = $0
            sub(/^[[:space:]]*\[/, "", section)
            sub(/\][[:space:]]*(#.*)?$/, "", section)
            next
        }
        section == "package" && /^[[:space:]]*version\.workspace[[:space:]]*=[[:space:]]*true[[:space:]]*$/ {
            inherits = 1
        }
        section == "package" && /^[[:space:]]*version[[:space:]]*=/ {
            pinned = 1
        }
        END {
            if (inherits && !pinned) print "yes"
            else print "no"
        }
    ' "$1"
}

canonical_version() {
    local version
    version="$(read_cargo_workspace_version "${cargo_toml}")"
    [ -n "${version}" ] || die "no [workspace.package] version found in ${cargo_toml}"
    printf '%s\n' "${version}"
}

# A version this script is willing to accept: SemVer `MAJOR.MINOR.PATCH`, optionally with a
# pre-release/build suffix (the reader's decision is a `v0.1.0` tag marked pre-release by the release
# itself, but a `-rc.1` in the tree must not be rejected).
assert_semver() {
    local version="$1"
    case "${version}" in
        [0-9]*.[0-9]*.[0-9]*) ;;
        *) die "'${version}' is not a MAJOR.MINOR.PATCH version" ;;
    esac
    printf '%s\n' "${version}" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$' \
        || die "'${version}' is not a valid SemVer version"
}

# --- modes -------------------------------------------------------------------------------------

mode_check() {
    local version member member_toml drifted=""

    version="$(canonical_version)"
    assert_semver "${version}"

    while IFS= read -r member; do
        [ -n "${member}" ] || continue
        member_toml="${root}/${member}/Cargo.toml"
        if [ ! -f "${member_toml}" ]; then
            drifted="${drifted}  ${member}: no Cargo.toml at ${member_toml}"$'\n'
            continue
        fi
        if [ "$(member_inherits_workspace_version "${member_toml}")" != "yes" ]; then
            drifted="${drifted}  ${member}: [package] pins its own version instead of version.workspace = true"$'\n'
        fi
    done < <(read_workspace_members "${cargo_toml}")

    if [ -n "${drifted}" ]; then
        {
            echo "version-sync: a workspace member does not inherit the workspace version"
            printf '%s' "${drifted}"
            echo
            echo "Change that crate's [package] version to \`version.workspace = true\` so the binary, the"
            echo "package metadata and the release tag all read the one number in Cargo.toml."
        } >&2
        return 1
    fi

    printf 'version-sync: %s is the one version and every workspace member inherits it\n' "${version}"
}

mode_tag() {
    local tag="${1:-}" version normalized
    [ -n "${tag}" ] || die "--tag needs a tag name, for example: --tag v0.1.0"
    version="$(canonical_version)"
    normalized="${tag#v}"

    if [ "${normalized}" = "${version}" ]; then
        printf 'version-sync: tag %s matches Cargo.toml (%s)\n' "${tag}" "${version}"
        return 0
    fi

    {
        echo "version-sync: the tag does not match the version in the tree"
        echo "  tag                                  ${tag} (compared as ${normalized})"
        echo "  Cargo.toml [workspace.package]      ${version}"
        echo
        echo "A release must not publish a binary whose --version disagrees with the tag. Either move the tag,"
        echo "or bump Cargo.toml [workspace.package], commit, and re-tag."
    } >&2
    return 1
}

main() {
    case "${1:-}" in
        --check) mode_check ;;
        --print) canonical_version ;;
        --tag) mode_tag "${2:-}" ;;
        -h | --help) usage ;;
        "")
            die "there is nothing to write any more: Cargo.toml [workspace.package] is the only place the version lives. Use --check, --print or --tag"
            ;;
        *) die "unknown argument '${1}'; try --help" ;;
    esac
}

usage() {
    cat <<'USAGE'
scripts/version-sync.sh — keep the version in one place

Source of truth: Cargo.toml [workspace.package] (the file the Linux packagers read). Every workspace
member inherits it with `version.workspace = true`; there is no second file to write into.

  --check                exit 1 when the version is not SemVer or a member pins its own; write nothing
  --print                print the canonical version
  --tag <ref>            exit 1 unless <ref> (with or without a leading "v") matches it
  -h, --help             this text

`--check` runs in CI on every change; `--tag "$GITHUB_REF_NAME"` runs in the release workflow.
USAGE
}

main "$@"
