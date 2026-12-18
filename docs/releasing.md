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

None is signed with a paid certificate. The macOS app is signed ad hoc
(`signingIdentity: "-"`), which Apple silicon requires to run it at all;
Gatekeeper still warns, and the README tells users how to open it. Windows
SmartScreen warns about the installers. Homebrew and winget come after the
first stable release.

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

An ad hoc signature has no certificate, so the designated requirement of
the app is its code hash, which changes with every build. macOS stores the
microphone permission against that requirement: after an update, the
permission the user gave no longer matches, and macOS asks again or
refuses. Signing every release with one self-signed code-signing
certificate, kept as a secret of the `release` environment, would make the
requirement name the certificate instead, and permissions would survive
updates (Gatekeeper would still warn, as it does now). That is not done
yet.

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

The workflow uses no other secret: the release is created with the
workflow's own `GITHUB_TOKEN`.

Only the jobs of a real release use the environment: `prepare`, which checks
that the key is there before pushing anything, and `installers`, where the
key is given to one step, the one that runs `tauri signer sign`; the build
runs without it, and without caches. A run whose environment is missing,
does not allow the branch, or lacks the secrets stops in `prepare` with an
error naming the secret, before the release commit is pushed. (Referencing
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

1. **prepare**: checks that the updater key is set up, compiles the change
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
  architecture; the ad hoc signature of the app verifies.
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
- **Windows**: the updater runs the new installer in passive mode (a
  progress bar, no questions), which restarts termx. The `.msi` asks for
  administrator rights.
- **Linux**: the AppImage is replaced in place. A `.deb` belongs to the
  package manager, so termx only links to the new release.

The details are in
[`src-tauri/src/updates.rs`](../apps/desktop/src-tauri/src/updates.rs).
