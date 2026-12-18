# Releasing termx

For maintainers. A release is cut by the
[Release workflow](../.github/workflows/release.yml), started by hand. The
day-to-day rules (change files, versions) are in
[CONTRIBUTING.md](../CONTRIBUTING.md#changelog-and-commits).

## What a release produces

One GitHub Release, `v<version>`, with the changelog section as its notes
and these assets:

| Asset                                     | For                                          |
| ----------------------------------------- | -------------------------------------------- |
| `termx_<v>_aarch64.dmg`                   | macOS, Apple silicon                         |
| `termx_<v>_x64.dmg`                       | macOS, Intel                                 |
| `termx_<v>_aarch64.app.tar.gz` (+ `.sig`) | The updater, macOS Apple silicon             |
| `termx_<v>_x64.app.tar.gz` (+ `.sig`)     | The updater, macOS Intel                     |
| `termx_<v>_x64-setup.exe` (+ `.sig`)      | Windows, per user (NSIS); also its updater   |
| `termx_<v>_x64_en-US.msi` (+ `.sig`)      | Windows, per machine (WiX); also its updater |
| `termx_<v>_amd64.AppImage` (+ `.sig`)     | Linux, any distribution; also its updater    |
| `termx_<v>_amd64.deb`                     | Debian, Ubuntu                               |
| `latest.json`                             | What the updater of every termx reads        |
| `SHA256SUMS.txt`                          | Checksums of all of the above                |

Two `.dmg` rather than one universal app: each is half the size, they build
in parallel, and the updater has an entry per architecture anyway.

None is signed with a paid certificate. The macOS app is signed with one
self-signed code-signing certificate, the same for every release (see
[Signing the macOS app](#signing-the-macos-app)); Apple silicon requires a
signature to run it at all. Gatekeeper still warns, since no Apple account
vouches for that certificate, and the README tells users how to open it.
Windows SmartScreen warns about the installers. Homebrew and winget come
after the first stable release.

The macOS app is built with the hardened runtime. Its
[`Info.plist`](../apps/desktop/src-tauri/Info.plist), which the bundler
merges into the app's, declares `NSMicrophoneUsageDescription`, and its
[`Entitlements.plist`](../apps/desktop/src-tauri/Entitlements.plist) holds
`com.apple.security.device.audio-input`. macOS attributes the microphone
use of every program run in termx to termx, and without both it refuses
them the microphone without asking (Claude Code's voice input then finds
no recording device). Check both on a built app:

```sh
plutil -p termx.app/Contents/Info.plist | grep NSMicrophoneUsageDescription
codesign -d --entitlements - termx.app
```

## Signing the macOS app

macOS keeps the permissions a user gives an app (the microphone of the
programs run in termx, for one) against the app's _designated
requirement_. With an ad hoc signature (`signingIdentity: "-"`) there is no
certificate, so that requirement is the code hash of one build, which
changes with every update: the permission no longer matches, and macOS asks
again or refuses. So every release is signed with **one stable
self-signed certificate**, kept as a secret of the `release` environment;
the requirement then names the certificate, not the build:

```text
designated => identifier "io.github.jibaru.termx" and certificate leaf = H"<SHA-1 of the certificate>"
```

and permissions survive updates. No paid Apple Developer account is used:
Gatekeeper warns on first launch, as before, and the app is not notarised.

How the workflow does it
([`.github/scripts/macos-signing.sh`](../.github/scripts/macos-signing.sh)):

1. **prepare**, before anything is pushed, _Check the macOS signing
   certificate_: fails when only one of the secrets `MACOS_CERTIFICATE_P12`
   and `MACOS_CERTIFICATE_PASSWORD` is set, or when the certificate has
   expired or expires within 30 days (it warns within a year); warns when
   neither is set.
2. In each macOS installers job, **Build the installers** only compiles
   (`tauri build --no-bundle`), without any signing key: the build scripts
   and procedural macros of the dependencies never have the certificate in
   reach.
3. **Set up the macOS signing identity**, the only installers step that
   sees the secrets, checks them again, creates a keychain of the run in
   `$RUNNER_TEMP` that locks itself after 30 minutes, imports the
   certificate with its private key non-extractable (`security import -x`),
   lets `codesign` use the key without a dialog, and gives the bundler the
   certificate's SHA-1 as `bundle.macOS.signingIdentity` (a `--config`
   override of `tauri.release.conf.json`, whose `"-"` stays the default).
   The SHA-1 is public: it is in every signed app. The decoded `.p12` is
   deleted right after the import, and every temporary file when the step
   ends, even when it fails.
4. **Bundle and sign the macOS app** (`tauri bundle`, which compiles
   nothing): the Tauri bundler signs `termx-cli`, then the app, with that
   identity, the hardened runtime and
   [`Entitlements.plist`](../apps/desktop/src-tauri/Entitlements.plist).
   The `.dmg` and the updater archive (`.app.tar.gz`, then signed with
   minisign as before) hold that signed app.
5. **Delete the signing keychain**, right after, whether bundling
   succeeded or not.
6. **Check the installers** verifies the app in the `.dmg` and in the
   updater archive: `codesign --verify --deep --strict`; the hardened
   runtime; `com.apple.security.device.audio-input` in
   `codesign -d --entitlements -`; and, for the app and every executable
   in `Contents/MacOS` (termx-cli included), that `codesign -d -r-` names
   `certificate leaf = H"<that SHA-1>"` and no `cdhash`.

**Without either secret** the release still goes out: the app is signed ad
hoc, as before, the run shows a warning, and users lose their permissions
on that update. **With only one of them**, the release stops in `prepare`,
before anything is pushed: set both, or delete both. A dry-run never sees
the secrets (below).

### Making the certificate

Once, on the owner's Mac. It is valid for ten years; until it is replaced,
every release keeps the same designated requirement. In a new folder
outside any repository:

```sh
mkdir -m 700 ~/termx-signing && cd ~/termx-signing
umask 077

# The certificate and its private key: self-signed, for code signing only,
# valid for ten years.
openssl req -x509 -newkey rsa:2048 -sha256 -days 3650 -nodes \
  -keyout termx-signing.key -out termx-signing.crt \
  -subj "/CN=termx Release Signing" \
  -addext "basicConstraints=critical,CA:false" \
  -addext "keyUsage=critical,digitalSignature" \
  -addext "extendedKeyUsage=critical,codeSigning"

# A random password, and both in one .p12 protected by it. 3DES and a SHA-1
# MAC: what `security import` reads on every macOS.
openssl rand -base64 32 | tr -d '\n' > termx-signing.password
openssl pkcs12 -export -inkey termx-signing.key -in termx-signing.crt \
  -name "termx Release Signing" \
  -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 \
  -passout file:termx-signing.password -out termx-signing.p12

# The .p12 as one line of base64, the form of the secret.
base64 -i termx-signing.p12 | tr -d '\n' > termx-signing.p12.base64

# Check it: the name, the end date, and the SHA-1 the releases will name.
openssl x509 -in termx-signing.crt -noout -subject -enddate -fingerprint -sha1
```

Both the `openssl` that comes with macOS (LibreSSL) and Homebrew's work.
Nothing is added to a keychain.

**Or with Keychain Access**: Keychain Access › Certificate Assistant ›
Create a Certificate…; Name `termx Release Signing`, Identity Type _Self
Signed Root_, Certificate Type _Code Signing_, tick _Let me override
defaults_ and set the Validity Period to `3650` days, then Continue through
the defaults. In _My Certificates_, right-click the new certificate ›
Export…, as `termx-signing.p12` (Personal Information Exchange) with a long
password, which you save in `termx-signing.password` (no line break). Then
the base64 line as above. This way, the certificate also stays in your
login keychain; delete it there once it is backed up.

### Adding the secrets

To the `release` environment, never as repository secrets, from the folder
above (with a `gh` signed in as an admin of the repository):

```sh
gh secret set MACOS_CERTIFICATE_P12 --env release --repo Jibaru/termx < termx-signing.p12.base64
gh secret set MACOS_CERTIFICATE_PASSWORD --env release --repo Jibaru/termx < termx-signing.password
```

Or in the repository settings › Environments › `release` › Environment
secrets, pasting each file's content. The next release is signed with the
certificate; its _Check the installers_ step prints the designated
requirement.

### Backing it up

Keep `termx-signing.p12` and its password in a password manager (or on two
offline disks), as with the updater key, then delete the folder: its
`termx-signing.key` is the private key without a password.

```sh
rm -rf ~/termx-signing
```

GitHub never shows a secret again, so the backup is the only copy. **If the
certificate is lost** (or replaced when it expires, or rotated after a
leak), releases are signed with a new one: the designated requirement
changes once, and users give termx its permissions (the microphone) once
more, after that update only. Releases signed in the meantime ad hoc lose
them on every update. If it leaks, anyone can sign an app macOS takes for
termx as far as those permissions go (not the updater, whose key is
separate): make a new certificate and replace both secrets.

### Rotating the certificate

The certificate is valid for ten years (`openssl x509 -in termx-signing.crt
-noout -enddate`, or the release log, which prints the date). From a year
before it expires, every release warns; within 30 days of it, or after it,
the release stops in `prepare`, before anything is pushed. To replace it,
make a new one as above, replace both secrets, and say in the changelog of
that release that macOS will ask once more for the permissions termx had
(the microphone): its designated requirement names the new certificate.
Rotating a little before the deadline is better than letting releases
stop.

## Secrets

The updater only installs an update signed by the key whose public half is
in `plugins.updater.pubkey` of
[`tauri.conf.json`](../apps/desktop/src-tauri/tauri.conf.json). It is set:
its public key (minisign key ID `CF64CBCB9353F933`) is in `tauri.conf.json`.
If that value is ever empty or back to the placeholder
`REPLACE_WITH_THE_UPDATER_PUBLIC_KEY`, the release workflow refuses to run,
and builds do not look for updates.

The key pair was generated once, on a trusted machine, as below; generate a
new one only to rotate the key. The `release` environment and its secrets
(step 1) must hold the private half of that same key:

```sh
pnpm tauri signer generate -w ~/.tauri/termx-updater.key
```

It asks for a password (use a long one) and writes the private key
(`termx-updater.key`) and the public key (`termx-updater.key.pub`). Then:

1. In the repository settings › Environments, create an environment named
   **`release`**:
   - **Deployment branches and tags**: _Selected branches and tags_, with
     one rule for the branch `main`. Only a run on `main` can then read its
     secrets.
   - **Environment secrets**: add two:
     - `TAURI_SIGNING_PRIVATE_KEY`: the content of `termx-updater.key`.
     - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password.
   - Optionally, **Required reviewers**: a maintainer then approves each
     release before its jobs start.

   Do not add them as repository secrets: those would be readable by a run
   of the workflow on any branch.

2. Put the content of `termx-updater.key.pub` (one line of base64) in
   `plugins.updater.pubkey` of `tauri.conf.json`, in a pull request. This is
   done for the current key.
3. Keep the private key and the password somewhere safe besides the
   secrets (a password manager). **If they are lost, no installed termx can
   ever be updated again**: users would have to download a new version by
   hand. If they leak, anyone can sign an update that every termx accepts
   from the release URL: rotate the key (a release signed with the old key
   that ships the new public key, then only the new key).

Two more secrets of the same environment, `MACOS_CERTIFICATE_P12` and
`MACOS_CERTIFICATE_PASSWORD`, sign the macOS app: see
[Signing the macOS app](#signing-the-macos-app). The workflow uses no
other secret: the release is created with the workflow's own
`GITHUB_TOKEN`.

Only the jobs of a real release use the environment: `prepare`, which checks
that the key is there before pushing anything, and `installers`, where the
key is given to one step, the one that runs `tauri signer sign`; the build
runs without it, and without caches. The macOS certificate, likewise, is
given only to the step that checks it in `prepare` and to the step that
imports it into the keychain of the run, after the compilation. A run
whose environment is missing, does not allow the branch, or lacks the
updater secrets stops in `prepare` with an error naming the secret, before
the release commit is pushed; so does one with only one of the two macOS
secrets, or an expiring certificate. Without both macOS secrets it goes
on, signing the app ad hoc, with a warning. (Referencing
an environment that does not exist creates it empty, so a missing one shows
up as a missing secret: then create the secrets and the branch rule
above.)

## Cutting a release

1. Check that `main` is green, and preview the changelog:

   ```sh
   pnpm release:dry-run
   ```

2. Start the workflow on `main`:

   ```sh
   gh workflow run release.yml -f version=0.1.0
   ```

   or from the Actions tab (Release › Run workflow). Leave the version empty
   to take it from the change files.

The workflow:

1. **prepare**: checks that the updater key is set up and the macOS
   certificate (both secrets or neither, not about to expire), compiles the change
   files into `CHANGELOG.md`, bumps the version everywhere and pushes
   `chore: release <version>` to `main`.
2. **installers**: four jobs build that exact commit (macOS on Apple silicon
   and Intel, Windows, Linux on Ubuntu 22.04, the oldest glibc we support)
   from a clean slate, without caches, sign the updater artefacts and check
   the result (below). About 25 to 35 minutes.
3. **updater-manifest**: verifies every signature with `minisign` against
   the public key in `tauri.conf.json`, writes `latest.json` and
   `SHA256SUMS.txt`. Keys and signatures written on Windows may end in CRLF
   or start with a byte order mark, which are dropped before anything is
   compared; anything else that is not base64 fails. Its scripts
   (`verify-updater-signatures.sh`, `updater-manifest.mjs`) come from the
   commit the workflow runs from, so a fix to them also applies when a run
   finishes an earlier, untagged release. CI tests them
   (`.github/scripts/test-release-signatures.sh`).
4. **release**: tags the commit `v<version>` and creates the GitHub Release:
   Knope creates it as a draft, uploads every asset, then publishes it, so
   it never shows without its installers. Installed copies of termx see it
   within six hours.

Then download one installer per platform from the release and open it.

## The installers dry-run

To check the installers without releasing anything, on any branch:

```sh
gh workflow run release.yml --ref <branch> -f installers-dry-run=true
```

Only the installers and the manifest jobs run, on the commit of the branch,
with its current version. Nothing is pushed, tagged or released; the
installers, `latest.json` and what the checks printed are workflow
artefacts for 7 days (`gh run download <run id>`). A dry-run never uses the
`release` environment, so it never sees the signing key, whatever branch it
runs on: each job signs with a key made for the run, and the app is built
with that key's public half. The files are good for inspecting, useless as
an update. Dry-runs use the build caches; real releases do not.

Nor does it see the macOS certificate. By default it signs the app ad hoc;
to exercise the path of a real release, with a self-signed certificate made
for the run (and the same checks of the designated requirement):

```sh
gh workflow run release.yml --ref <branch> -f installers-dry-run=true -f dry-run-macos-signing=throwaway-certificate
```

CI also tests the signing script on every pull request
(`.github/scripts/test-macos-signing.sh`), with a throwaway certificate in
a keychain of its own.

## What the checks assert

`.github/scripts/release-check-bundles.sh` runs in every installers job,
after the build and before anything is uploaded, and fails the release if
any of these does not hold:

- **termx-cli is in every installer, next to the application.** The
  installer of the Claude Code plugin copies it from there
  (`current_exe()`'s folder): `termx.app/Contents/MacOS/` on macOS, the
  installation folder on Windows (MSI and NSIS), `/usr/bin` in the `.deb`
  and in the AppImage. The copy goes to termx's state directory, so it
  survives the AppImage's temporary mount. So are `LICENSE` and
  `THIRD_PARTY_NOTICES.md`.
- **The metadata is that of the release.** The identifier
  (`io.github.jibaru.termx`) and version of the `Info.plist`, the version
  of the `.deb` and of the `.msi`; each Mac binary has the right
  architecture.
- **The macOS app is signed as a release.** In the `.dmg` and in the
  updater archive, the signature verifies (deep, strict), with the hardened
  runtime and the microphone entitlement, and the designated requirement of
  the app and of each executable in it names the certificate of the
  releases (or, without it, is ad hoc). See
  [Signing the macOS app](#signing-the-macos-app).
- **No test automation.** No binary, as built or as extracted from an
  installer, contains `wdio`, `TAURI_WEBDRIVER_PORT` or the marker the
  `e2e` feature injects. The build also refuses the feature in a release
  build (see "End-to-end tests" in CONTRIBUTING.md); this checks the result.
- **A release build.** `tauri build` without `--debug`, the
  `[profile.release]` of `Cargo.toml` (no debug assertions), and the
  binaries do not contain the line that builds with debug assertions log.
- **No paths of the build machine.** Sources are remapped with
  `--remap-path-prefix` (`.github/scripts/release-rustflags.sh`; Cargo's
  `trim-paths` is not stable), and on Windows the linker writes only the
  file name of the PDB. The binaries must not contain the workspace, the
  home directory, or the Cargo and rustup homes, in any spelling; they would
  otherwise end up in the backtraces of users' logs.
- **Signed updates.** Every updater artefact has a signature whose trusted
  comment carries the version: the updater refuses any other
  (`requireSignedVersion`), so an old signed release cannot be passed off as
  a new one.

## Recovering a failed release

- **Failed before the push** (prepare): nothing changed. Fix and start
  again.
- **Failed after the push, before the tag** (an installer did not build, a
  check failed, the release job failed): `main` has the release commit, and
  no tag or release exists. Re-run the failed jobs, or fix the cause on
  `main` and start the workflow again: it notices the untagged version
  (`.github/scripts/release-preflight.sh`), skips the preparation and
  builds and releases the **original release commit**. A fix that must be
  in the release itself needs a new version instead: let the next release
  carry it, or tag nothing and release `0.1.1`.
- **A draft release was left behind** (the release job failed while
  uploading): delete the draft and its tag, if any, then re-run the release
  job.
- **A bad release was published**: never delete or re-tag a published
  version, since installed copies may have downloaded it. Publish a fixed
  version; `latest.json` of the newest release is what every termx reads.

## Per-platform notes on updates

- **macOS**: the updater replaces `termx.app` in place and restarts it. An
  app still in quarantine runs from a translocated read-only copy and only
  links to the release; so do apps outside `.app` bundles. Since the app is
  not notarised, macOS may ask again whether to open it after an update.
  The permissions users gave it (the microphone) carry over, since every
  release is signed with the same certificate.
- **Windows**: the updater runs the new installer in passive mode (a
  progress bar, no questions), which restarts termx. The `.msi` asks for
  administrator rights.
- **Linux**: the AppImage is replaced in place. A `.deb` belongs to the
  package manager, so termx only links to the new release.

The details are in
[`src-tauri/src/updates.rs`](../apps/desktop/src-tauri/src/updates.rs).
