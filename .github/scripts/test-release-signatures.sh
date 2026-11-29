#!/usr/bin/env bash
# Tests verify-updater-signatures.sh and updater-manifest.mjs with keys and
# signatures as the installers jobs write them, including the CRLF line
# endings and byte order marks of files written on Windows, and checks that
# a wrong, missing or malformed key or signature still fails.
#
# Usage: test-release-signatures.sh
# Needs `minisign` and `node`. Runs in CI (ci.yml).
set -euo pipefail
export LC_ALL=C

scripts="$(cd "$(dirname "$0")" && pwd)"
verify="$scripts/verify-updater-signatures.sh"
manifest="$scripts/updater-manifest.mjs"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$work"

failures=0
# expect <pass|fail> <description> <command...>
expect() {
  local want="$1" what="$2" got
  shift 2
  if "$@" >"$work/out" 2>&1; then got=pass; else got=fail; fi
  if [[ "$got" == "$want" ]]; then
    echo "ok: $what ($got)"
  else
    echo "FAILED: $what: expected $want, got $got"
    sed 's/^/    /' "$work/out"
    failures=$((failures + 1))
  fi
}

# One line of base64 without a line break, as `tauri signer` writes it.
encode() { base64 <"$1" | tr -d '\n'; }

# A key pair as `tauri signer generate` makes one, base64 encoded, in $1.pub.
make_key() {
  minisign -G -W -f -p "$1.minisign.pub" -s "$1.minisign.key" >/dev/null
  encode "$1.minisign.pub" >"$1.pub"
}

# Signs $2 with key $1 into $2.sig, as `tauri signer sign` does.
sign() {
  minisign -S -s "$1.minisign.key" -m "$2" -x "$work/raw.minisig" \
    -t "timestamp:0	file:$(basename "$2")	version:1.2.3" >/dev/null
  encode "$work/raw.minisig" >"$2.sig"
}

crlf() { printf '%s\r\n' "$(<"$1")" >"$2"; }
bom_crlf() { printf '\xef\xbb\xbf%s\r\n' "$(<"$1")" >"$2"; }

make_key release
make_key other
release="$(<release.pub)"

# A target directory with two signed artefacts, as the Windows job has.
new_target() {
  rm -rf "$1"
  mkdir -p "$1"
  printf 'msi %s\n' "$1" >"$1/termx_1.2.3_x64_en-US.msi"
  printf 'nsis %s\n' "$1" >"$1/termx_1.2.3_x64-setup.exe"
  sign "${2:-release}" "$1/termx_1.2.3_x64_en-US.msi"
  sign "${2:-release}" "$1/termx_1.2.3_x64-setup.exe"
}

# --- verify-updater-signatures.sh ---------------------------------------------

new_target lf
printf '%s\n' "$release" >lf.pub
expect pass "LF key file, the key of tauri.conf.json" "$verify" lf lf.pub "$release"
expect pass "LF key file, dry-run (no expected key)" "$verify" lf lf.pub

crlf lf.pub crlf.pub
expect pass "CRLF key file (the failure of run 46300895328)" "$verify" lf crlf.pub "$release"
bom_crlf lf.pub bom.pub
expect pass "key file with a byte order mark and CRLF" "$verify" lf bom.pub "$release"
expect pass "expected key with CRLF" "$verify" lf lf.pub "$release"$'\r\n'

new_target crlf-sigs
for sig in crlf-sigs/*.sig; do crlf "$sig" "$sig.tmp" && mv "$sig.tmp" "$sig"; done
expect pass "CRLF signatures" "$verify" crlf-sigs crlf.pub "$release"
new_target bom-sigs
for sig in bom-sigs/*.sig; do bom_crlf "$sig" "$sig.tmp" && mv "$sig.tmp" "$sig"; done
expect pass "signatures with a byte order mark and CRLF" "$verify" bom-sigs crlf.pub "$release"

# What must still fail.
crlf other.pub other-crlf.pub
expect fail "another key than the one in tauri.conf.json" "$verify" lf other.pub "$release"
expect fail "another key than the one in tauri.conf.json, CRLF" "$verify" lf other-crlf.pub "$release"
expect fail "an empty expected key" "$verify" lf lf.pub ""
expect fail "signed by another key, dry-run" "$verify" lf other.pub
new_target by-other other
expect fail "signed by another key than the expected one" "$verify" by-other lf.pub "$release"
: >empty.pub
expect fail "an empty key file" "$verify" lf empty.pub
expect fail "a missing key file" "$verify" lf missing.pub
printf '%s \n' "$release" >space.pub
expect fail "a key file with other text than base64" "$verify" lf space.pub
printf '%s\r\r\n' "${release:0:40}" >cut.pub
expect fail "a truncated key" "$verify" lf cut.pub "$release"

new_target tampered
printf 'changed\n' >>tampered/termx_1.2.3_x64-setup.exe
expect fail "a changed artefact" "$verify" tampered lf.pub "$release"
new_target garbage
printf 'not a signature\r\n' >garbage/termx_1.2.3_x64-setup.exe.sig
expect fail "a signature that is not base64" "$verify" garbage lf.pub "$release"
new_target alone
rm alone/termx_1.2.3_x64-setup.exe
expect fail "a signature without its artefact" "$verify" alone lf.pub "$release"
mkdir -p unsigned
printf 'x\n' >unsigned/termx_1.2.3_x64-setup.exe
expect fail "no signature at all" "$verify" unsigned lf.pub "$release"

# --- updater-manifest.mjs -----------------------------------------------------

# Every asset of a release, with CRLF signatures (the Windows ones with a
# byte order mark as well).
new_manifest_dir() {
  rm -rf "$1"
  mkdir -p "$1"
  local asset
  for asset in termx_1.2.3_aarch64.app.tar.gz termx_1.2.3_x64.app.tar.gz termx_1.2.3_amd64.AppImage \
    termx_1.2.3_x64-setup.exe termx_1.2.3_x64_en-US.msi; do
    printf '%s\n' "$asset" >"$1/$asset"
    sign release "$1/$asset"
    if [[ "$asset" == *x64[-_]* ]]; then
      bom_crlf "$1/$asset.sig" "$1/$asset.sig.tmp"
    else
      crlf "$1/$asset.sig" "$1/$asset.sig.tmp"
    fi
    mv "$1/$asset.sig.tmp" "$1/$asset.sig"
  done
}

new_manifest_dir assets
expect pass "latest.json from CRLF signatures" node "$manifest" assets 1.2.3
# Each signature of latest.json is the one line of base64, and verifies.
check_manifest() {
  local platform signature asset
  for platform in darwin-aarch64 darwin-x86_64 windows-x86_64 windows-x86_64-nsis windows-x86_64-msi \
    linux-x86_64 linux-x86_64-appimage; do
    signature="$(node -e 'const m = require(process.argv[1]); process.stdout.write(m.platforms[process.argv[2]].signature)' \
      "$work/assets/latest.json" "$platform")"
    asset="$(node -e 'const m = require(process.argv[1]); process.stdout.write(m.platforms[process.argv[2]].url.split("/").pop())' \
      "$work/assets/latest.json" "$platform")"
    [[ "$signature" =~ ^[A-Za-z0-9+/]+={0,2}$ ]] || return 1
    printf '%s' "$signature" | base64 --decode >"$work/manifest.minisig"
    minisign -V -q -p release.minisign.pub -m "assets/$asset" -x "$work/manifest.minisig" || return 1
  done
}
expect pass "every signature in latest.json is clean base64 and verifies" check_manifest

new_manifest_dir bad-sig
printf 'not a signature\r\n' >bad-sig/termx_1.2.3_x64-setup.exe.sig
expect fail "latest.json with a signature that is not base64" node "$manifest" bad-sig 1.2.3
new_manifest_dir no-sig
rm no-sig/termx_1.2.3_x64_en-US.msi.sig
expect fail "latest.json with a missing signature" node "$manifest" no-sig 1.2.3

if ((failures > 0)); then
  echo "$failures test(s) failed"
  exit 1
fi
echo "All tests passed."
