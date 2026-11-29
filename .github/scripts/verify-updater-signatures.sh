#!/usr/bin/env bash
# Verifies every `<asset>.sig` in a directory against a public key of the
# updater, as the updater of termx will: a release whose signatures do not
# match the key in tauri.conf.json would install on no machine.
#
# Usage: verify-updater-signatures.sh <dir> <public key, as in tauri.conf.json>
# Needs `minisign`. The key and the signatures are base64 encoded minisign
# files, as `tauri signer` writes them.
set -euo pipefail

dir="$1"
key="$2"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

printf '%s' "$key" | base64 --decode >"$work/key.pub"
count=0
for sig in "$dir"/*.sig; do
  [[ -e "$sig" ]] || continue
  asset="${sig%.sig}"
  base64 --decode <"$sig" >"$work/signature"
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
