#!/bin/sh
# Local, offline install from an extracted bundle. No profile edits or downloads.
set -eu
if [ "$#" -ne 2 ] || [ "$1" != "--prefix" ]; then
    echo 'Usage: sh install.sh --prefix "$HOME/.local"' >&2
    exit 2
fi
case "$2" in
    /*) dest=$2/bin ;;
    *) echo 'Use an absolute path to a writable prefix.' >&2; exit 2 ;;
esac
src=$(CDPATH='' cd -P "$(dirname "$0")" && pwd)/bin/cloakspec
if [ ! -f "$src" ] || [ ! -x "$src" ]; then
    echo 'Run this installer from an extracted CloakSpec binary bundle.' >&2
    exit 2
fi
fail() {
    printf '%s\n' "$1" >&2
    exit 2
}
occupied() {
    if [ -e "$dest/cloakspec" ] || [ -L "$dest/cloakspec" ]; then
        fail "Already present at $dest/cloakspec. Use a new prefix to test an upgrade."
    fi
}
occupied
mkdir -p "$dest" || fail "Cannot create $dest. Choose a writable prefix."
stage=$(mktemp -d "$dest/.cloakspec.XXXXXXXX") || fail "Cannot create a temporary directory in $dest."
trap 'rm -f "$stage/cloakspec" && rmdir "$stage"' EXIT
trap 'exit 2' HUP INT TERM
cp "$src" "$stage/cloakspec" && chmod 755 "$stage/cloakspec" ||
    fail "Cannot stage the binary in $dest. Check free space and permissions."
version=$("$stage/cloakspec" --version) ||
    fail 'Cannot run the binary. Check the operating system, CPU architecture and execute permissions.'
case "$version" in
    "cloakspec "[0-9]*.[0-9]*.[0-9]*) ;;
    *) fail 'Unexpected program in bin/cloakspec. Check the extracted bundle.' ;;
esac
# The link is atomic. Report success only after this installer wins the race.
if ! ln "$stage/cloakspec" "$dest/"; then
    occupied
    fail "Cannot link the binary into $dest. Choose a writable prefix on a filesystem with hard links."
fi
printf '%s\nInstalled %s\nAdd %s to PATH if needed.\n' "$version" "$dest/cloakspec" "$dest"
