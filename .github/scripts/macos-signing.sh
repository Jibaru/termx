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
#   macos-signing.sh make-cert <dir> [<days>]
#       Makes a throwaway self-signed code-signing certificate, as the owner
#       makes the real one, valid for <days> (400 by default), and writes
#       <dir>/signing.p12.base64 and <dir>/signing.password. For the
#       installers dry-run and the tests.
#
#   macos-signing.sh check-secrets
#       Before a release is pushed (on any OS with openssl): fails when only
#       one of $MACOS_CERTIFICATE_P12 and $MACOS_CERTIFICATE_PASSWORD is set,
#       warns when neither is (the app is then signed ad hoc), and, when both
#       are, fails if the certificate has expired or expires within 30 days
#       (warns within a year).
#
#   macos-signing.sh setup <keychain>
#       Imports the certificate in $MACOS_CERTIFICATE_P12 (a .p12 file in
#       base64) with the password in $MACOS_CERTIFICATE_PASSWORD into a new
#       keychain at <keychain> (a path ending in .keychain-db), its private
#       key non-extractable, lets codesign use that key without asking,
#       checks the expiry as above, and prints the SHA-1 hash of the
#       certificate (the only line on stdout), which codesign takes as the
#       identity. The keychain locks itself after 30 minutes. It is added to
#       the user's search list, where the Tauri bundler's codesign finds it,
#       unless TERMX_SIGNING_NO_SEARCH_LIST=1 (local tests, which then pass
#       `--keychain` to codesign themselves). If setup fails, it deletes the
#       keychain again. Its temporary files (the .p12 among them) are in
#       $RUNNER_TEMP (or $TMPDIR) and deleted whatever happens; the .p12
#       right after the import.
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
# Messages go to stderr. Never prints a secret: the certificate's hash, name
# and dates are public, they are in every signed app.
set -euo pipefail

die() {
  echo "::error::$*" >&2
  exit 1
}

cn="termx Release Signing"
docs='See "Signing the macOS app" in docs/releasing.md.'

# Temporary files of this run, deleted on any exit (`die` included).
tmp=""
setup_keychain=""
on_exit() {
  local status=$?
  if [[ -n "$tmp" ]]; then rm -rf "$tmp"; fi
  # A setup that did not finish leaves no keychain behind.
  if [[ -n "$setup_keychain" ]]; then
    security delete-keychain "$setup_keychain" 2>/dev/null || true
    rm -f "$setup_keychain"
  fi
  return "$status"
}
trap on_exit EXIT
make_tmp() {
  local base="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
  tmp="$(mktemp -d "${base%/}/termx-signing.XXXXXX")"
  chmod 700 "$tmp"
}

# Decodes $MACOS_CERTIFICATE_P12 into $tmp/signing.p12.
decode_p12() {
  (umask 077 && printf '%s' "$MACOS_CERTIFICATE_P12" | tr -d ' \r\n' | base64 --decode > "$tmp/signing.p12") \
    || die "MACOS_CERTIFICATE_P12 is not base64. $docs"
}

# check_expiry <certificate.pem>: fails when the certificate has expired or
# expires within 30 days, warns within a year.
check_expiry() {
  local pem="$1" end
  end="$(openssl x509 -in "$pem" -noout -enddate | sed 's/^notAfter=//')"
  if ! openssl x509 -in "$pem" -noout -checkend 0 >/dev/null; then
    die "the certificate in MACOS_CERTIFICATE_P12 expired on $end. Make a new one and replace both secrets (users then give termx its permissions once more). $docs"
  fi
  if ! openssl x509 -in "$pem" -noout -checkend $((30 * 86400)) >/dev/null; then
    die "the certificate in MACOS_CERTIFICATE_P12 expires on $end, within 30 days. Make a new one and replace both secrets (users then give termx its permissions once more). $docs"
  fi
  if ! openssl x509 -in "$pem" -noout -checkend $((365 * 86400)) >/dev/null; then
    echo "::warning::the certificate in MACOS_CERTIFICATE_P12 expires on $end, within a year: plan its replacement. $docs" >&2
  fi
  echo "the signing certificate is valid until $end" >&2
}

make_cert() {
  local dir="$1" days="${2:-400}"
  [[ -n "$dir" && "$days" =~ ^[0-9]+$ ]] || die "usage: macos-signing.sh make-cert <dir> [<days>]"
  mkdir -p "$dir"
  make_tmp
  (
    umask 077
    openssl rand -hex 24 | tr -d '\n' > "$dir/signing.password"
    # The same recipe as docs/releasing.md, but valid for <days>.
    openssl req -x509 -newkey rsa:2048 -sha256 -days "$days" -nodes \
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
  echo "made a throwaway certificate in $dir" >&2
}

check_secrets() {
  local p12="${MACOS_CERTIFICATE_P12:-}" password="${MACOS_CERTIFICATE_PASSWORD:-}"
  if [[ -z "$p12" && -z "$password" ]]; then
    echo "::warning::The secrets MACOS_CERTIFICATE_P12 and MACOS_CERTIFICATE_PASSWORD of the 'release' environment are not set: the macOS app will be signed ad hoc, and users lose the permissions they gave termx (the microphone) on this update. $docs" >&2
    return 0
  fi
  if [[ -z "$p12" ]]; then die "MACOS_CERTIFICATE_PASSWORD is set but MACOS_CERTIFICATE_P12 is not: set both secrets of the 'release' environment, or neither. $docs"; fi
  if [[ -z "$password" ]]; then die "MACOS_CERTIFICATE_P12 is set but MACOS_CERTIFICATE_PASSWORD is not: set both secrets of the 'release' environment, or neither. $docs"; fi
  make_tmp
  decode_p12
  # The certificate only, never the key. OpenSSL 3 needs `-legacy` for the
  # RC2 that older exports use; the setup on macOS checks again anyway.
  if openssl pkcs12 -in "$tmp/signing.p12" -nokeys -clcerts -passin env:MACOS_CERTIFICATE_PASSWORD -out "$tmp/cert.pem" 2>/dev/null \
    || openssl pkcs12 -legacy -in "$tmp/signing.p12" -nokeys -clcerts -passin env:MACOS_CERTIFICATE_PASSWORD -out "$tmp/cert.pem" 2>/dev/null; then
    rm -f "$tmp/signing.p12"
    grep -q 'BEGIN CERTIFICATE' "$tmp/cert.pem" || die "MACOS_CERTIFICATE_P12 holds no certificate. $docs"
    check_expiry "$tmp/cert.pem"
  else
    die "could not open MACOS_CERTIFICATE_P12 with MACOS_CERTIFICATE_PASSWORD: it must be a .p12 file in base64, and the password the one it was exported with. $docs"
  fi
}

setup() {
  local keychain="$1"
  [[ "$keychain" == *.keychain-db ]] || die "usage: macos-signing.sh setup <path ending in .keychain-db>"
  [[ -n "${MACOS_CERTIFICATE_P12:-}" ]] || die "MACOS_CERTIFICATE_P12 is empty"
  [[ -n "${MACOS_CERTIFICATE_PASSWORD:-}" ]] || die "MACOS_CERTIFICATE_PASSWORD is empty"
  [[ ! -e "$keychain" ]] || die "$keychain exists already"

  make_tmp
  decode_p12
  # Only for this run: nothing else needs to unlock the keychain again.
  local keychain_password
  keychain_password="$(openssl rand -hex 24)"

  setup_keychain="$keychain"
  security create-keychain -p "$keychain_password" "$keychain"
  # Locks itself after 30 minutes, enough to bundle and sign the app.
  security set-keychain-settings -lut 1800 "$keychain"
  security unlock-keychain -p "$keychain_password" "$keychain"
  # -x: the private key can never be exported from the keychain again.
  if ! security import "$tmp/signing.p12" -k "$keychain" -f pkcs12 -t agg -x \
    -P "$MACOS_CERTIFICATE_PASSWORD" -T /usr/bin/codesign >/dev/null 2>"$tmp/import.log"; then
    rm -f "$tmp/signing.p12"
    sed 's/^/security: /' "$tmp/import.log" >&2
    die "could not import MACOS_CERTIFICATE_P12: it must be a .p12 holding the certificate and its private key, and MACOS_CERTIFICATE_PASSWORD its password. $docs"
  fi
  rm -f "$tmp/signing.p12"
  # The identity: the SHA-1 of the one certificate with a private key in
  # the keychain. A self-signed certificate is not trusted, so it is listed
  # without `-v`, which codesign does not need. The same certificate may
  # show twice (valid identities, then all of them).
  local identities count sha1
  identities="$(security find-identity -p codesigning "$keychain" | grep -E '^ *[0-9]+\) [0-9A-F]{40} ' | awk '{print $2}' | sort -u || true)"
  count="$(grep -c . <<<"$identities" || true)"
  if [[ "$count" == "0" ]]; then
    die "MACOS_CERTIFICATE_P12 holds no code-signing identity: it needs a certificate with the extended key usage codeSigning, and its private key. $docs"
  fi
  if [[ "$count" != "1" ]]; then
    die "MACOS_CERTIFICATE_P12 holds $count code-signing identities; it must hold one. $docs"
  fi
  sha1="$identities"

  # codesign may use the key without a dialog (there is no one to click it).
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s \
    -k "$keychain_password" "$keychain" >/dev/null

  security find-certificate -a -Z -p "$keychain" | awk -v sha1="$sha1" '
    /^SHA-1 hash:/ { keep = ($3 == sha1) }
    keep && /BEGIN CERTIFICATE/ { printing = 1 }
    printing { print }
    printing && /END CERTIFICATE/ { printing = 0; keep = 0 }
  ' > "$tmp/cert.pem"
  grep -q 'BEGIN CERTIFICATE' "$tmp/cert.pem" || die "could not read the certificate $sha1 back from the keychain"
  check_expiry "$tmp/cert.pem"

  if [[ "${TERMX_SIGNING_NO_SEARCH_LIST:-}" != "1" ]]; then
    local current=() line
    while IFS= read -r line; do
      line="${line#"${line%%[![:space:]]*}"}"
      line="${line#\"}"
      line="${line%\"}"
      [[ -n "$line" && "$line" != "$keychain" ]] && current+=("$line")
    done < <(security list-keychains -d user)
    # (An empty array is "unbound" to the bash 3.2 of macOS.)
    security list-keychains -d user -s "$keychain" ${current[@]+"${current[@]}"}
  fi

  setup_keychain=""
  echo "$sha1"
}

cleanup() {
  local keychain="$1"
  [[ -n "$keychain" ]] || die "usage: macos-signing.sh cleanup <keychain>"
  if [[ -e "$keychain" ]]; then
    # Also takes it off the search list.
    security delete-keychain "$keychain" || true
    rm -f "$keychain"
    echo "deleted the signing keychain" >&2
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
  make-cert) make_cert "${1:-}" "${2:-}" ;;
  check-secrets) check_secrets ;;
  setup) setup "${1:-}" ;;
  cleanup) cleanup "${1:-}" ;;
  verify) verify "${1:-}" "${2:-}" "${3:-}" ;;
  *) die "usage: macos-signing.sh make-cert|check-secrets|setup|cleanup|verify ..." ;;
esac
