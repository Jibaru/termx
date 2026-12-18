#!/usr/bin/env bash
# Tests macos-signing.sh on macOS: makes a throwaway certificate, imports it
# into a keychain of its own, signs a small app bundle with it as the Tauri
# bundler does (the executables, then the app, with the hardened runtime and
# the entitlements of termx), and checks that `verify` accepts what it
# should and rejects the rest. Deletes the keychain whatever happens.
#
# Touches no other keychain. Outside CI, it leaves the keychain search list
# alone too, and tells codesign where the keychain is; that is enough on
# recent macOS, but older codesign (the CI runners') only finds an identity
# in a keychain on the search list, so on CI (CI=true) the keychain is put
# there, as in a release, and `cleanup` takes it off.
#
# Usage: test-macos-signing.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
signing="$root/.github/scripts/macos-signing.sh"
entitlements="$root/apps/desktop/src-tauri/Entitlements.plist"
work="$(mktemp -d)"
no_search_list=1
if [[ "${CI:-}" == "true" ]]; then no_search_list=0; fi
keychain="$work/test.keychain-db"
cleanup() {
  "$signing" cleanup "$keychain" >/dev/null
  rm -rf "$work"
}
trap cleanup EXIT

failures=0
# expect_ok|expect_fail <what> <command...>
expect_ok() {
  local what="$1"
  shift
  if "$@" >"$work/out.log" 2>&1; then
    echo "ok: $what"
  else
    cat "$work/out.log"
    echo "::error::$what: failed, expected to pass"
    failures=$((failures + 1))
  fi
}
expect_fail() {
  local what="$1"
  shift
  if "$@" >"$work/out.log" 2>&1; then
    cat "$work/out.log"
    echo "::error::$what: passed, expected to fail"
    failures=$((failures + 1))
  else
    echo "ok: $what"
  fi
}

# A bundle shaped as termx.app: the application and termx-cli in MacOS.
make_app() {
  local app="$1"
  rm -rf "$app"
  mkdir -p "$app/Contents/MacOS"
  cp /bin/echo "$app/Contents/MacOS/termx-desktop"
  cp /bin/echo "$app/Contents/MacOS/termx-cli"
  cat >"$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>termx-desktop</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.jibaru.termx</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
</dict>
</plist>
PLIST
}

# sign <app> <identity> [<codesign options>...]: the executables, then the app.
sign() {
  local app="$1" identity="$2"
  shift 2
  local args=(--force -s "$identity" "$@")
  if [[ "$identity" != "-" ]]; then args+=(--keychain "$keychain"); fi
  codesign "${args[@]}" "$app/Contents/MacOS/termx-cli"
  codesign "${args[@]}" "$app"
}

"$signing" make-cert "$work/cert"
identity="$(
  MACOS_CERTIFICATE_P12="$(cat "$work/cert/signing.p12.base64")" \
    MACOS_CERTIFICATE_PASSWORD="$(cat "$work/cert/signing.password")" \
    TERMX_SIGNING_NO_SEARCH_LIST="$no_search_list" \
    "$signing" setup "$keychain"
)"
echo "identity: $identity"
[[ "$identity" =~ ^[0-9A-F]{40}$ ]] || {
  echo "::error::setup printed no SHA-1"
  exit 1
}

# setup_with <p12 base64 file> <password file> <keychain>: runs setup with
# the temporary files of this test in $work/runner-temp.
setup_with() {
  env MACOS_CERTIFICATE_P12="$(cat "$1")" MACOS_CERTIFICATE_PASSWORD="$(cat "$2")" \
    TERMX_SIGNING_NO_SEARCH_LIST="$no_search_list" RUNNER_TEMP="$work/runner-temp" \
    "$signing" setup "$3"
}
mkdir -p "$work/runner-temp"
on_search_list() {
  security list-keychains -d user | grep -qF "$1"
}

# A failed setup leaves neither its keychain (nor on the search list) nor
# its temporary files (the .p12) behind.
expect_failed_setup() {
  local what="$1" p12="$2" password="$3" failed="$work/failed.keychain-db"
  expect_fail "$what" setup_with "$p12" "$password" "$failed"
  if [[ -e "$failed" ]] || { [[ "$no_search_list" == 0 ]] && on_search_list "$failed"; }; then
    echo "::error::$what: the keychain was left behind"
    failures=$((failures + 1))
  fi
  if [[ -n "$(ls -A "$work/runner-temp")" ]]; then
    ls -lA "$work/runner-temp"
    echo "::error::$what: temporary files were left behind"
    failures=$((failures + 1))
    rm -rf "${work:?}/runner-temp/"*
  fi
}

echo wrong > "$work/wrong.password"
expect_failed_setup "setup refuses a wrong password" "$work/cert/signing.p12.base64" "$work/wrong.password"

# A .p12 with the certificate but no private key: no identity.
x() { openssl "$@" 2>/dev/null; }
(
  cd "$work/cert"
  pw="$(cat signing.password)"
  x req -x509 -newkey rsa:2048 -sha256 -days 400 -nodes -keyout k.pem -out c1.pem \
    -subj "/CN=one" -addext "extendedKeyUsage=critical,codeSigning"
  x req -x509 -new -key k.pem -sha256 -days 400 -out c2.pem \
    -subj "/CN=two" -addext "extendedKeyUsage=critical,codeSigning"
  x pkcs12 -export -nokeys -in c1.pem -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 \
    -passout "pass:$pw" -out none.p12
  # Two certificates for the same key: two identities.
  x pkcs12 -export -inkey k.pem -in c1.pem -certfile c2.pem \
    -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 -passout "pass:$pw" -out two.p12
  base64 < none.p12 | tr -d '\n' > none.p12.base64
  base64 < two.p12 | tr -d '\n' > two.p12.base64
)
expect_failed_setup "setup refuses a .p12 without an identity" "$work/cert/none.p12.base64" "$work/cert/signing.password"
expect_failed_setup "setup refuses a .p12 with two identities" "$work/cert/two.p12.base64" "$work/cert/signing.password"

# A certificate that expires within 30 days.
"$signing" make-cert "$work/soon" 10
expect_failed_setup "setup refuses a certificate about to expire" "$work/soon/signing.p12.base64" "$work/soon/signing.password"

# check-secrets, as `prepare` runs it.
check_secrets() {
  env MACOS_CERTIFICATE_P12="$1" MACOS_CERTIFICATE_PASSWORD="$2" RUNNER_TEMP="$work/runner-temp" \
    "$signing" check-secrets
}
good_p12="$(cat "$work/cert/signing.p12.base64")"
good_password="$(cat "$work/cert/signing.password")"
expect_ok "check-secrets passes without either secret" check_secrets "" ""
expect_ok "check-secrets passes a good certificate" check_secrets "$good_p12" "$good_password"
expect_fail "check-secrets refuses the .p12 alone" check_secrets "$good_p12" ""
expect_fail "check-secrets refuses the password alone" check_secrets "" "$good_password"
expect_fail "check-secrets refuses a wrong password" check_secrets "$good_p12" wrong
expect_fail "check-secrets refuses a certificate about to expire" \
  check_secrets "$(cat "$work/soon/signing.p12.base64")" "$(cat "$work/soon/signing.password")"
if [[ -n "$(ls -A "$work/runner-temp")" ]]; then
  echo "::error::check-secrets left temporary files behind"
  failures=$((failures + 1))
fi

# cleanup takes the keychain off the search list (only on CI, where setup
# puts it there).
if [[ "$no_search_list" == 0 ]]; then
  "$signing" make-cert "$work/listed"
  setup_with "$work/listed/signing.p12.base64" "$work/listed/signing.password" "$work/listed.keychain-db" >/dev/null
  if on_search_list "$work/listed.keychain-db"; then
    echo "ok: setup puts the keychain on the search list"
  else
    echo "::error::setup did not put the keychain on the search list"
    failures=$((failures + 1))
  fi
  "$signing" cleanup "$work/listed.keychain-db"
  if on_search_list "$work/listed.keychain-db" || [[ -e "$work/listed.keychain-db" ]]; then
    echo "::error::cleanup left the keychain behind"
    failures=$((failures + 1))
  else
    echo "ok: cleanup deletes the keychain and takes it off the search list"
  fi
fi

app="$work/certificate/termx.app"
make_app "$app"
sign "$app" "$identity" --options runtime --entitlements "$entitlements"
expect_ok "a certificate signature passes" "$signing" verify "$app" certificate "$identity"
expect_ok "a certificate signature passes without the SHA-1" "$signing" verify "$app" certificate
expect_fail "another certificate's SHA-1 fails" "$signing" verify "$app" certificate 0000000000000000000000000000000000000000
expect_fail "a certificate signature is no ad hoc one" "$signing" verify "$app" ad-hoc
codesign -d -r- "$app" 2>&1 | grep designated

app="$work/ad-hoc/termx.app"
make_app "$app"
sign "$app" - --options runtime --entitlements "$entitlements"
expect_ok "an ad hoc signature passes as ad hoc" "$signing" verify "$app" ad-hoc
expect_fail "an ad hoc signature fails as a certificate one" "$signing" verify "$app" certificate

app="$work/no-entitlements/termx.app"
make_app "$app"
sign "$app" "$identity" --options runtime
expect_fail "a signature without the microphone entitlement fails" "$signing" verify "$app" certificate "$identity"

app="$work/no-runtime/termx.app"
make_app "$app"
sign "$app" "$identity" --entitlements "$entitlements"
expect_fail "a signature without the hardened runtime fails" "$signing" verify "$app" certificate "$identity"

app="$work/cli-ad-hoc/termx.app"
make_app "$app"
codesign --force -s - --options runtime "$app/Contents/MacOS/termx-cli"
codesign --force -s "$identity" --keychain "$keychain" --options runtime --entitlements "$entitlements" "$app"
expect_fail "an ad hoc termx-cli in a certificate-signed app fails" "$signing" verify "$app" certificate "$identity"

app="$work/tampered/termx.app"
make_app "$app"
sign "$app" "$identity" --options runtime --entitlements "$entitlements"
printf 'x' >>"$app/Contents/MacOS/termx-cli"
expect_fail "a modified binary fails" "$signing" verify "$app" certificate "$identity"

if ((failures > 0)); then
  echo "::error::$failures test(s) failed"
  exit 1
fi
echo "All macOS signing tests passed."
