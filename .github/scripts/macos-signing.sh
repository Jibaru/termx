#!/usr/bin/env bash
# The code signature of termx.app on macOS. See "Signing the macOS app" in
# docs/releasing.md.
#
# Every release is signed with one stable, self-signed code-signing
# certificate (no paid Apple account). The designated requirement of the app
# then names that certificate instead of the hash of one build, so the
# permissions macOS keeps per app (the microphone of the programs run in
# termx, for one) survive updates. Gatekeeper still warns on first launch.
#
# Usage:
#
#   macos-signing.sh make-cert <dir>
#       Makes a throwaway self-signed code-signing certificate, as the owner
#       makes the real one, and writes <dir>/signing.p12.base64 and
#       <dir>/signing.password. For the installers dry-run and local tests.
#
#   macos-signing.sh setup <keychain>
#       Imports the certificate in $MACOS_CERTIFICATE_P12 (a .p12 file in
#       base64) with the password in $MACOS_CERTIFICATE_PASSWORD into a new
#       keychain at <keychain> (a path ending in .keychain-db), lets codesign
#       use its key without asking, and prints the SHA-1 hash of the
#       certificate, which codesign takes as the identity. The keychain is
#       added to the user's search list, where the Tauri bundler's codesign
#       finds it, unless TERMX_SIGNING_NO_SEARCH_LIST=1 (local tests, which
#       then pass `--keychain` to codesign themselves).
#
#   macos-signing.sh cleanup <keychain>
#       Deletes the keychain (and takes it off the search list). Safe to run
#       when setup failed or never ran.
#
#   macos-signing.sh verify <termx.app> <certificate|ad-hoc> [<sha1>]
#       Checks the signature of an app: it verifies (deep, strict), uses the
#       hardened runtime, carries the microphone entitlement, and its
#       designated requirement, and that of every executable in
#       Contents/MacOS (termx-cli included), names the certificate (and,
#       given <sha1>, that certificate) or, ad hoc, a code hash.
#
# Never prints a secret: the certificate's hash and name are public, they
# are in every signed app.
set -euo pipefail

die() {
  echo "::error::$*" >&2
  exit 1
}

cn="termx Release Signing"

make_cert() {
  local dir="$1"
  [[ -n "$dir" ]] || die "usage: macos-signing.sh make-cert <dir>"
  mkdir -p "$dir"
  local tmp
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN
  (
    umask 077
    openssl rand -hex 24 | tr -d '\n' > "$dir/signing.password"
    # The same recipe as docs/releasing.md, but valid for one day.
    openssl req -x509 -newkey rsa:2048 -sha256 -days 1 -nodes \
      -keyout "$tmp/key.pem" -out "$tmp/cert.pem" \
      -subj "/CN=$cn (throwaway)" \
      -addext "basicConstraints=critical,CA:false" \
      -addext "keyUsage=critical,digitalSignature" \
      -addext "extendedKeyUsage=critical,codeSigning" 2>/dev/null
    # 3DES and a SHA-1 MAC: the encryption `security import` reads on every
    # macOS, with OpenSSL 3 or later and LibreSSL alike.
    openssl pkcs12 -export -inkey "$tmp/key.pem" -in "$tmp/cert.pem" \
      -name "$cn (throwaway)" \
      -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 \
      -passout file:"$dir/signing.password" -out "$tmp/signing.p12"
    base64 < "$tmp/signing.p12" | tr -d '\n' > "$dir/signing.p12.base64"
  )
  echo "made a throwaway certificate in $dir"
}

setup() {
  local keychain="$1"
  [[ "$keychain" == *.keychain-db ]] || die "usage: macos-signing.sh setup <path ending in .keychain-db>"
  [[ -n "${MACOS_CERTIFICATE_P12:-}" ]] || die "MACOS_CERTIFICATE_P12 is empty"
  [[ -n "${MACOS_CERTIFICATE_PASSWORD:-}" ]] || die "MACOS_CERTIFICATE_PASSWORD is empty"

  local tmp keychain_password
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN
  (umask 077 && printf '%s' "$MACOS_CERTIFICATE_P12" | tr -d ' \r\n' | base64 --decode > "$tmp/signing.p12") \
    || die "MACOS_CERTIFICATE_P12 is not base64"
  # Only for this run: nothing else needs to unlock the keychain again.
  keychain_password="$(openssl rand -hex 24)"

  security create-keychain -p "$keychain_password" "$keychain"
  # No automatic lock for six hours, which outlasts the build.
  security set-keychain-settings -lut 21600 "$keychain"
  security unlock-keychain -p "$keychain_password" "$keychain"
  security import "$tmp/signing.p12" -k "$keychain" -f pkcs12 -t agg \
    -P "$MACOS_CERTIFICATE_PASSWORD" -T /usr/bin/codesign >/dev/null \
    || die "could not import MACOS_CERTIFICATE_P12: it must be a .p12 holding the certificate and its private key, and MACOS_CERTIFICATE_PASSWORD its password"
  # codesign may use the key without a dialog (there is no one to click it).
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s \
    -k "$keychain_password" "$keychain" >/dev/null

  if [[ "${TERMX_SIGNING_NO_SEARCH_LIST:-}" != "1" ]]; then
    local current=()
    while IFS= read -r line; do
      line="${line#"${line%%[![:space:]]*}"}"
      line="${line#\"}"
      line="${line%\"}"
      [[ -n "$line" && "$line" != "$keychain" ]] && current+=("$line")
    done < <(security list-keychains -d user)
    # (An empty array is "unbound" to the bash 3.2 of macOS.)
    security list-keychains -d user -s "$keychain" ${current[@]+"${current[@]}"}
  fi

  # The identity: the SHA-1 of the one certificate with a private key in
  # the keychain. A self-signed certificate is not trusted, so it is listed
  # without `-v`, which codesign does not need.
  local identities count
  identities="$(security find-identity -p codesigning "$keychain" | grep -E '^ *[0-9]+\) [0-9A-F]{40} ' || true)"
  count="$(grep -c . <<<"$identities" || true)"
  if [[ -z "$identities" ]]; then
    die "the certificate in MACOS_CERTIFICATE_P12 is no code-signing identity (it needs the extended key usage codeSigning and its private key)"
  fi
  # The same certificate may show twice (valid, then all identities).
  if [[ "$(awk '{print $2}' <<<"$identities" | sort -u | wc -l | tr -d ' ')" != "1" ]]; then
    die "MACOS_CERTIFICATE_P12 holds $count code-signing identities; it must hold one"
  fi
  awk 'NR == 1 {print $2}' <<<"$identities"
}

cleanup() {
  local keychain="$1"
  [[ -n "$keychain" ]] || die "usage: macos-signing.sh cleanup <keychain>"
  if [[ -e "$keychain" ]]; then
    # Also takes it off the search list.
    security delete-keychain "$keychain" || true
    rm -f "$keychain"
    echo "deleted the signing keychain"
  fi
}

verify() {
  local app="$1" mode="$2" sha1="${3:-}"
  [[ -d "$app" && ("$mode" == "certificate" || "$mode" == "ad-hoc") ]] \
    || die "usage: macos-signing.sh verify <termx.app> <certificate|ad-hoc> [<sha1>]"
  local failures=0
  fail() {
    echo "::error::$app: $*"
    failures=$((failures + 1))
  }

  if codesign --verify --deep --strict --verbose=2 "$app" 2>&1; then
    echo "ok: the signature of $(basename "$app") verifies (deep, strict)"
  else
    fail "the signature does not verify"
  fi

  local details
  details="$(codesign -d --verbose=4 "$app" 2>&1)"
  grep -E '^(Identifier|Format|CodeDirectory|Signature|Authority|TeamIdentifier)' <<<"$details" || true
  if grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]*\(.*runtime.*\)' <<<"$details"; then
    echo "ok: hardened runtime"
  else
    fail "the app is not signed with the hardened runtime"
  fi

  local entitlements
  entitlements="$(codesign -d --entitlements - --xml "$app" 2>/dev/null || true)"
  if grep -q 'com.apple.security.device.audio-input' <<<"$entitlements"; then
    echo "ok: the entitlement com.apple.security.device.audio-input is present"
  else
    fail "the entitlement com.apple.security.device.audio-input is missing"
  fi

  # The app, then every executable in it: termx-cli is signed on its own,
  # and macOS checks it when the plugin of Claude Code runs it.
  local targets=("$app") file
  while IFS= read -r -d '' file; do
    targets+=("$file")
  done < <(find "$app/Contents/MacOS" -type f -perm -u+x -print0)
  local target requirement
  for target in "${targets[@]}"; do
    # An ad hoc signature has no explicit requirement: codesign prints the
    # implicit one, a code hash, as a comment.
    requirement="$(codesign -d -r- "$target" 2>&1 | sed -n 's/^\(# \)\{0,1\}designated => //p')"
    echo "${target#"$(dirname "$app")"/}: designated => $requirement"
    case "$mode" in
      certificate)
        if [[ "$requirement" == *cdhash* ]]; then
          fail "${target##*/}: the designated requirement is a code hash, which changes with every build"
        elif [[ "$requirement" != *"certificate leaf = H\""* ]]; then
          fail "${target##*/}: the designated requirement does not name the certificate"
        elif [[ -n "$sha1" && "$requirement" != *"certificate leaf = H\"$(tr '[:upper:]' '[:lower:]' <<<"$sha1")\""* ]]; then
          fail "${target##*/}: the designated requirement names another certificate than $sha1"
        else
          echo "ok: ${target##*/} is signed with the certificate"
        fi
        ;;
      ad-hoc)
        if [[ "$requirement" == *cdhash* ]]; then
          echo "ok: ${target##*/} is signed ad hoc"
        else
          fail "${target##*/}: expected an ad hoc signature"
        fi
        ;;
    esac
  done

  if ((failures > 0)); then
    echo "$failures signature check(s) failed" >&2
    return 1
  fi
}

command="${1:-}"
shift || true
case "$command" in
  make-cert) make_cert "${1:-}" ;;
  setup) setup "${1:-}" ;;
  cleanup) cleanup "${1:-}" ;;
  verify) verify "${1:-}" "${2:-}" "${3:-}" ;;
  *) die "usage: macos-signing.sh make-cert|setup|cleanup|verify ..." ;;
esac
