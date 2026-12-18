#!/usr/bin/env bash
# Checks what `tauri build` produced for one target, before anything is
# uploaded, and fails the release when any check does not hold:
#
# 1. Every installer exists and holds termx-cli (the hook sender the Claude
#    Code plugin copies), the licence and the third-party notices; its
#    metadata has the identifier and the version of the release.
# 2. No binary contains the test-only automation of the end-to-end suite
#    (the WebDriver server: `wdio`, `TAURI_WEBDRIVER_PORT`, the marker the
#    `e2e` feature injects), nor the text only builds with debug assertions
#    contain.
# 3. No binary contains the paths of the build machine (the workspace, the
#    home directory, the Cargo and rustup homes): they would end up in the
#    backtraces of users' logs. See release-rustflags.sh.
# 4. Every updater artefact has a signature, made for this version.
# 5. On macOS, the app (in the .dmg and in the updater archive) and every
#    executable in it are signed with the hardened runtime and the
#    microphone entitlement, by the certificate of the releases when
#    MACOS_SIGNING=certificate (its SHA-1 in MACOS_SIGNING_IDENTITY), or ad
#    hoc when MACOS_SIGNING=ad-hoc (the default).
#
# The binaries are checked as built and as packaged (extracted from the
# .dmg, .deb, AppImage, .msi and NSIS installer), since the bundler copies
# and patches them.
#
# Usage: release-check-bundles.sh <target triple> <version>
# Runs from the repository root, after `tauri build --target <target>`.
set -euo pipefail

target="$1"
version="$2"
scripts="$(cd "$(dirname "$0")" && pwd)"
macos_signing="${MACOS_SIGNING:-ad-hoc}"
macos_identity="${MACOS_SIGNING_IDENTITY:-}"
if [[ "$macos_identity" == "-" ]]; then macos_identity=""; fi
release="target/$target/release"
bundle="$release/bundle"
identifier="io.github.jibaru.termx"
work="${RUNNER_TEMP:-/tmp}/termx-check-$target"
rm -rf "$work"
mkdir -p "$work"

failures=0
fail() {
  echo "::error::$target: $*"
  failures=$((failures + 1))
}
pass() {
  echo "ok: $*"
}
# expect <what> <actual> <expected>
expect() {
  if [[ "$2" == "$3" ]]; then
    pass "$1 is $2"
  else
    fail "$1 is $2, not $3"
  fi
}

exe=""
if [[ "$target" == *windows* ]]; then exe=".exe"; fi

# Binaries to search, as built and as packaged.
binaries=("$release/termx-desktop$exe" "$release/termx-cli$exe")

# The one file matching a pattern under the bundle directory.
one() {
  local found
  found="$(find "$bundle" -path "$1" -type f | head -n 1)"
  if [[ -z "$found" ]]; then
    fail "no file matches $1 under $bundle"
    return 1
  fi
  printf '%s' "$found"
}

# Checks that the packaged tree in $1 has termx-cli next to the
# application, the licence and the notices; adds its binaries to the list.
check_tree() {
  local root="$1" what="$2" cli
  cli="$(find "$root" -type f \( -name "termx-cli$exe" \) | head -n 1)"
  if [[ -z "$cli" ]]; then
    fail "$what does not contain termx-cli$exe"
  else
    pass "$what contains ${cli#"$root"/}"
    binaries+=("$cli")
    local app
    app="$(find "$(dirname "$cli")" -maxdepth 1 -type f \( -name "termx-desktop$exe" -o -name "termx$exe" \) | head -n 1)"
    if [[ -z "$app" ]]; then
      fail "$what: termx-cli is not next to the application, where the installer looks for it"
    else
      pass "$what: termx-cli is next to ${app#"$root"/}"
      binaries+=("$app")
    fi
  fi
  for file in LICENSE THIRD_PARTY_NOTICES.md; do
    if [[ -n "$(find "$root" -type f -name "$file" | head -n 1)" ]]; then
      pass "$what contains $file"
    else
      fail "$what does not contain $file"
    fi
  done
}

# --- 1. The installers -------------------------------------------------------

case "$target" in
  *apple-darwin)
    expected_arch="x86_64"
    if [[ "$target" == aarch64-* ]]; then expected_arch="arm64"; fi
    if dmg="$(one '*/dmg/*.dmg')"; then
      mount="$work/dmg"
      mkdir -p "$mount"
      hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$dmg" >/dev/null
      app="$mount/termx.app"
      if [[ -d "$app" ]]; then
        cp -R "$app" "$work/termx.app"
        check_tree "$work/termx.app" "$(basename "$dmg")"
        plist="$work/termx.app/Contents/Info.plist"
        id="$(plutil -extract CFBundleIdentifier raw "$plist")"
        short="$(plutil -extract CFBundleShortVersionString raw "$plist")"
        echo "Info.plist: CFBundleIdentifier=$id CFBundleShortVersionString=$short"
        expect "CFBundleIdentifier" "$id" "$identifier"
        expect "CFBundleShortVersionString" "$short" "$version"
        for binary in "$work/termx.app/Contents/MacOS/"*; do
          expect "the architecture of $(basename "$binary")" "$(lipo -archs "$binary")" "$expected_arch"
        done
        # Not signed by a developer ID, but by the self-signed certificate
        # of the releases (or ad hoc, without it), which Apple silicon
        # requires to run it at all. See macos-signing.sh.
        if "$scripts/macos-signing.sh" verify "$work/termx.app" "$macos_signing" "$macos_identity"; then
          pass "the signature of termx.app in $(basename "$dmg") ($macos_signing)"
        else
          fail "the signature of termx.app in $(basename "$dmg") ($macos_signing)"
        fi
      else
        fail "$(basename "$dmg") has no termx.app"
      fi
      hdiutil detach "$mount" >/dev/null
    fi
    if tarball="$(one '*/macos/*.app.tar.gz')"; then
      if tar -tzf "$tarball" | grep -q 'termx.app/Contents/MacOS/termx-cli$'; then
        pass "the updater archive contains termx-cli"
      else
        fail "the updater archive does not contain termx-cli"
      fi
      # The app the updater installs is signed as the one in the .dmg.
      mkdir -p "$work/updater"
      tar -xzf "$tarball" -C "$work/updater"
      if "$scripts/macos-signing.sh" verify "$work/updater/termx.app" "$macos_signing" "$macos_identity"; then
        pass "the signature of termx.app in $(basename "$tarball") ($macos_signing)"
      else
        fail "the signature of termx.app in $(basename "$tarball") ($macos_signing)"
      fi
    fi
    ;;
  *linux*)
    if deb="$(one '*/deb/*.deb')"; then
      dpkg-deb --info "$deb"
      expect "the version of the .deb" "$(dpkg-deb --field "$deb" Version)" "$version"
      echo "Depends: $(dpkg-deb --field "$deb" Depends)"
      dpkg-deb --contents "$deb"
      dpkg-deb --extract "$deb" "$work/deb"
      check_tree "$work/deb" "$(basename "$deb")"
    fi
    if appimage="$(one '*/appimage/*.AppImage')"; then
      chmod +x "$appimage"
      (cd "$work" && "$OLDPWD/$appimage" --appimage-extract >/dev/null)
      check_tree "$work/squashfs-root" "$(basename "$appimage")"
    fi
    ;;
  *windows*)
    if msi="$(one '*/msi/*.msi')"; then
      # An administrative install only unpacks the files.
      MSYS2_ARG_CONV_EXCL='*' powershell.exe -NoProfile -Command "
        \$p = Start-Process msiexec.exe -Wait -PassThru -ArgumentList '/a', '\"$(cygpath -w "$msi")\"', '/qn', 'TARGETDIR=\"$(cygpath -w "$work/msi")\"';
        exit \$p.ExitCode"
      check_tree "$work/msi" "$(basename "$msi")"
      properties="$(MSYS2_ARG_CONV_EXCL='*' powershell.exe -NoProfile -Command "
        \$installer = New-Object -ComObject WindowsInstaller.Installer;
        \$db = \$installer.GetType().InvokeMember('OpenDatabase', 'InvokeMethod', \$null, \$installer, @('$(cygpath -w "$msi")', 0));
        foreach (\$name in 'ProductName', 'ProductVersion', 'Manufacturer') {
          \$view = \$db.GetType().InvokeMember('OpenView', 'InvokeMethod', \$null, \$db, @(\"SELECT Value FROM Property WHERE Property='\$name'\"));
          \$view.GetType().InvokeMember('Execute', 'InvokeMethod', \$null, \$view, \$null);
          \$record = \$view.GetType().InvokeMember('Fetch', 'InvokeMethod', \$null, \$view, \$null);
          \$name + '=' + \$record.GetType().InvokeMember('StringData', 'GetProperty', \$null, \$record, 1)
        }" | tr -d '\r')"
      echo "$properties"
      expect "the ProductVersion of the .msi" "$(sed -n 's/^ProductVersion=//p' <<<"$properties")" "$version"
    fi
    if setup="$(one '*/nsis/*-setup.exe')"; then
      7z x -y -o"$work/nsis" "$setup" >/dev/null
      check_tree "$work/nsis" "$(basename "$setup")"
    fi
    ;;
  *)
    fail "unknown target"
    ;;
esac

# --- 2 and 3. What the binaries must not contain -----------------------------

forbidden=(
  "wdio"
  "TAURI_WEBDRIVER_PORT"
  "window.__TERMX_E2E__ = true"
  "termx was built with debug assertions"
)

# The paths of this machine, as rustc and the linker would write them.
workspace="$(pwd)"
paths=("$workspace" "$HOME/" "${CARGO_HOME:-$HOME/.cargo}" "${RUSTUP_HOME:-$HOME/.rustup}")
if command -v cygpath >/dev/null 2>&1; then
  for path in "${paths[@]}"; do
    paths+=("$(cygpath -w "$path")" "$(cygpath -m "$path")")
  done
fi
paths+=("/Users/runner/" "/home/runner/" "runneradmin")

for binary in "${binaries[@]}"; do
  [[ -f "$binary" ]] || {
    fail "missing binary $binary"
    continue
  }
  name="${binary#"$work"/}"
  for text in "${forbidden[@]}"; do
    if grep -a -q -F -- "$text" "$binary"; then
      fail "$name contains \"$text\""
      grep -a -o -F -- "$text" "$binary" | head -n 3
    fi
  done
  for path in "${paths[@]}"; do
    # Some machines have a short home (`/c/Users/x/`); the specific ones
    # above are what matters.
    ((${#path} >= 8)) || continue
    if grep -a -q -i -F -- "$path" "$binary"; then
      fail "$name contains the build path \"$path\""
      grep -a -o -i -E -- ".{0,40}$(printf '%s' "$path" | sed 's/[][\.*^$/\\]/\\&/g').{0,60}" "$binary" | head -n 5 || true
    fi
  done
  pass "$name: $(wc -c <"$binary" | tr -d ' ') bytes searched"
done

# The search finds what it looks for: long texts the application holds
# (short ones, such as the identifier, may be built from immediate values of
# instructions on x86_64 rather than stored).
seen=0
for text in "https://github.com/Jibaru/termx/releases" "default-src 'self'; img-src 'self'"; do
  if grep -a -q -F -- "$text" "$release/termx-desktop$exe"; then seen=$((seen + 1)); fi
done
if ((seen > 0)); then
  pass "the search sees the strings of the application ($seen of 2 known texts found)"
else
  fail "no known text is found in termx-desktop$exe: the search above cannot be trusted"
fi

# --- 4. The signatures of the updater artefacts ------------------------------

updater=()
while IFS= read -r file; do updater+=("$file"); done < <(
  find "$bundle" -type f \( -name '*.app.tar.gz' -o -name '*.AppImage' -o -name '*-setup.exe' -o -name '*.msi' \)
)
((${#updater[@]} > 0)) || fail "no updater artefact was built"
for file in "${updater[@]}"; do
  if [[ ! -f "$file.sig" ]]; then
    fail "$(basename "$file") has no signature"
    continue
  fi
  # Without the line breaks (CRLF on Windows) that are no part of the base64.
  comment="$(tr -d '\r\n' <"$file.sig" | base64 --decode | tr -d '\r' | grep '^trusted comment:' || true)"
  echo "$(basename "$file").sig: $comment"
  if [[ "$comment" == *$'\t'"version:$version"* || "$comment" == *" version:$version"* ]]; then
    pass "$(basename "$file") is signed for $version"
  else
    fail "the signature of $(basename "$file") does not carry version:$version (requireSignedVersion would reject it)"
  fi
done

if ((failures > 0)); then
  echo "::error::$target: $failures check(s) failed"
  exit 1
fi
echo "All checks passed for $target."
