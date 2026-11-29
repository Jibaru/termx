#!/usr/bin/env bash
# Verifies every `<asset>.sig` in a directory against a public key of the
# updater, as the updater of termx will: a release whose signatures do not
# match the key in tauri.conf.json would install on no machine.
#
# Usage: verify-updater-signatures.sh <dir> <public key file> [<expected key>]
#
# The public key file is the one an installers job wrote, and the expected
# key, when given, is the one in tauri.conf.json: the script fails unless
# both are the same key. Needs `minisign`. The key and the signatures are
# base64 encoded minisign files, as `tauri signer` writes them.
#
# Files written on the Windows runner may end in CRLF, or start with a UTF-8
# byte order mark: neither is part of the base64 text, so both are dropped
# before anything is compared or decoded. Anything else that is not base64
# fails.
set -euo pipefail
export LC_ALL=C

dir="$1"
key_file="$2"
expected="${3-}"
compare=$(($# >= 3))
name="$(basename "$dir")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Prints $2 as one line of base64, without a byte order mark and line
# breaks. Fails, naming it $1, when it is empty or anything else remains.
base64_text() {
  local text="$2"
  text="${text#$'\xef\xbb\xbf'}"
  text="${text//$'\r'/}"
  text="${text//$'\n'/}"
  if [[ ! "$text" =~ ^[A-Za-z0-9+/]+={0,2}$ ]]; then
    echo "::error::$1 is not base64 text" >&2
    return 1
  fi
  printf '%s' "$text"
}

if [[ ! -s "$key_file" ]]; then
  echo "::error::$name: the public key file $key_file is missing or empty"
  exit 1
fi
key="$(base64_text "the public key in $key_file" "$(<"$key_file")")"
if ((compare)); then
  if [[ -z "$expected" ]]; then
    echo "::error::$name: the expected public key is empty"
    exit 1
  fi
  expected="$(base64_text "the expected public key" "$expected")"
  if [[ "$key" != "$expected" ]]; then
    echo "::error::$name was signed with another key than the one in tauri.conf.json"
    exit 1
  fi
fi

printf '%s' "$key" | base64 --decode >"$work/key.pub"
count=0
for sig in "$dir"/*.sig; do
  [[ -e "$sig" ]] || continue
  asset="${sig%.sig}"
  if [[ ! -f "$asset" ]]; then
    echo "::error::$name: $(basename "$sig") has no $(basename "$asset") next to it"
    exit 1
  fi
  signature="$(base64_text "$(basename "$sig")" "$(<"$sig")")"
  printf '%s' "$signature" | base64 --decode >"$work/signature"
  if ! minisign -V -q -p "$work/key.pub" -m "$asset" -x "$work/signature"; then
    echo "::error::$(basename "$asset") is not signed by the key of the updater"
    exit 1
  fi
  echo "verified: $(basename "$asset")"
  count=$((count + 1))
done
if ((count == 0)); then
  echo "::error::no signature in $dir"
  exit 1
fi
echo "$count signature(s) verified."
