#!/usr/bin/env bash
#
# Signs release artifacts with the updater's minisign private key, producing one `<artifact>.sig`
# beside each artifact (T13, S7 of `odd/tasks/ci-and-release.md`; the signer itself replaced in T14).
#
# WHY MINISIGN AND NOT SOMETHING OF OUR OWN. The updater verifies with `minisign-verify`
# (`crates/mirk-ui/src/updater.rs`): a minisign Ed25519 signature over the artifact's BLAKE2b-512
# prehash, plus the global signature over the trusted comment. The Tauri CLI used to produce exactly
# that, through the same minisign crate; the tool that produces it without a bundler in the tree is
# minisign itself, so this script shells out to the real `minisign` and nothing about the signature
# format changes.
#
# THREE THINGS STAYED AS THEY WERE, on purpose:
#   * The secret's name and shape: `TAURI_SIGNING_PRIVATE_KEY` is the base64 of the minisign secret
#     key file (`tauri signer generate` wrote it that way, and the repository secret already holds
#     it; renaming it would mean rotating a secret for a cosmetic reason). It is decoded into a
#     private temporary file, which is removed when this script exits.
#   * `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, the password the key was generated with. mirk's key has
#     one; the signer cannot decrypt the secret key without it.
#   * The `.sig` file: base64 of the whole minisign signature file, because `latest.json` carries it
#     that way and the updater decodes it once before handing it to the verifier.
#
# Usage:
#   scripts/sign-artifacts.sh <artifact> [artifact...]
#
# Requires the `minisign` CLI (Debian/Ubuntu: `apt-get install minisign`) on PATH, `base64`, and
# `scripts/version-sync.sh` for the version the trusted comment names.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

die() {
    printf 'sign-artifacts: %s\n' "$*" >&2
    exit 1
}

[ "$#" -ge 1 ] || die "usage: sign-artifacts.sh <artifact> [artifact...]"
command -v minisign > /dev/null 2>&1 || die "minisign is not installed (Debian/Ubuntu: apt-get install minisign)"
command -v base64 > /dev/null 2>&1 || die "base64 is not installed"
[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] || die "TAURI_SIGNING_PRIVATE_KEY is not set"

version="$("${root}/scripts/version-sync.sh" --print)"

work="$(mktemp -d)"
trap 'rm -f "${work}/mirk.key" "${work}/signature.sig" "${work}/signer.log"; rmdir "${work}" 2>/dev/null || true' EXIT

# The repository secret holds the base64 of the minisign secret key file. Decoding it is the only
# translation needed: minisign reads the file as it is, and the file never touches the worktree.
key="${work}/mirk.key"
printf '%s' "${TAURI_SIGNING_PRIVATE_KEY}" | base64 --decode > "${key}" \
    || die "TAURI_SIGNING_PRIVATE_KEY is not valid base64"
chmod 0600 "${key}"
[ -s "${key}" ] || die "TAURI_SIGNING_PRIVATE_KEY decoded to an empty file"
head -n 1 "${key}" | grep -q '^untrusted comment:' \
    || die "TAURI_SIGNING_PRIVATE_KEY does not decode to a minisign secret key (no 'untrusted comment:' line)"

for artifact in "$@"; do
    [ -f "${artifact}" ] || die "artifact not found: ${artifact}"

    plain="${work}/signature.sig"
    log="${work}/signer.log"
    rm -f "${plain}" "${log}"

    # The same trusted comment the Tauri CLI wrote: when it was signed, what it signed, and which
    # version of mirk it is. The updater does not parse it; a reader of a `.sig` does.
    comment="timestamp:$(date +%s)	file:$(basename "${artifact}")	version:${version}"

    # `minisign -S` reads the key's password from the terminal (`/dev/tty`), and a CI runner has no
    # terminal. `script -c` piped the password too early and the runner's minisign read EOF and
    # answered "get_password()"; a small Python pty driver waits for the prompt and only then
    # types the password, which never appears in an argument list (where `ps` or the job log would
    # show it). A key without a password skips the pty and signs directly.
    if [ -n "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]; then
        if ! python3 - "${key}" "${artifact}" "${plain}" "${comment}" "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD}" > "${log}" 2>&1 <<'DRIVER'
import os, pty, select, sys

key, artifact, plain, comment, password = sys.argv[1:6]
args = ["minisign", "-S", "-s", key, "-m", artifact, "-x", plain, "-t", comment]
pid, fd = pty.fork()
if pid == 0:
    os.execvp(args[0], args)

buffer = b""
typed = False
while True:
    ready, _, _ = select.select([fd], [], [], 60)
    if not ready:
        break
    try:
        chunk = os.read(fd, 4096)
    except OSError:
        break
    if not chunk:
        break
    sys.stdout.buffer.write(chunk)
    sys.stdout.buffer.flush()
    buffer += chunk
    if not typed and b"assword" in buffer:
        os.write(fd, (password + "\n").encode())
        typed = True
_, status = os.waitpid(pid, 0)
if os.WIFEXITED(status):
    sys.exit(os.WEXITSTATUS(status))
sys.exit(1)
DRIVER
        then
            # The signer's own words, minus anything that would echo the password back out.
            grep -v -F -- "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD}" "${log}" \
                | sed 's/^/  signer: /' >&2 || true
            die "minisign could not sign ${artifact}"
        fi
    else
        minisign -S -s "${key}" -m "${artifact}" -x "${plain}" -t "${comment}" \
            || die "minisign could not sign ${artifact}"
    fi

    [ -s "${plain}" ] || die "minisign wrote no signature file for ${artifact}"

    # `latest.json` carries the signature base64-encoded (the updater decodes it once and hands the
    # text to `minisign-verify`), so the `.sig` next to the bundle is that base64, one line.
    signature="${artifact}.sig"
    base64 --wrap=0 "${plain}" > "${signature}"
    printf '\n' >> "${signature}"
    [ -s "${signature}" ] || die "signer produced no signature at ${signature}"
    printf 'sign-artifacts: signed %s -> %s\n' "${artifact}" "${signature}"
done
