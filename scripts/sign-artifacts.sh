#!/usr/bin/env bash
#
# Signs release artifacts with the updater's minisign private key, producing one `<artifact>.sig`
# beside each artifact (T13, S7 of `odd/tasks/ci-and-release.md`).
#
# The signer is the same Tauri CLI signer the previous release workflow used, so the key format
# (`TAURI_SIGNING_PRIVATE_KEY`, base64 of the minisign secret key file), the password variable
# (`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) and the `.sig` shape stay exactly what
# `crates/mirk-ui/src/updater.rs` verifies. It is kept behind this one script so removing the
# remaining CLI dependency does not touch the workflow.
#
# Usage:
#   scripts/sign-artifacts.sh <artifact> [artifact...]
#
# Requires `bun` and an installed `node_modules` (`bun install --frozen-lockfile`) at the root.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

die() {
    printf 'sign-artifacts: %s\n' "$*" >&2
    exit 1
}

[ "$#" -ge 1 ] || die "usage: sign-artifacts.sh <artifact> [artifact...]"
command -v bun > /dev/null 2>&1 || die "bun is not installed"
[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] || die "TAURI_SIGNING_PRIVATE_KEY is not set"

for artifact in "$@"; do
    [ -f "${artifact}" ] || die "artifact not found: ${artifact}"
    (
        cd "${root}"
        bun tauri signer sign "${artifact}"
    )
    signature="${artifact}.sig"
    [ -s "${signature}" ] || die "signer produced no signature at ${signature}"
    printf 'sign-artifacts: signed %s -> %s\n' "${artifact}" "${signature}"
done
