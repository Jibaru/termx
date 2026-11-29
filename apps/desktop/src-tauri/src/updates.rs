//! Updates of termx: finding a new release, downloading it, installing it
//! when the user says so.
//!
//! # What happens
//!
//! - **When termx looks.** A while after it starts, then every
//!   [`CHECK_INTERVAL`], while `updates.check` is on in `config.toml`, and
//!   whenever the user chooses **Check for Updates…**, whatever the
//!   setting. Only release builds look (see [`Availability`]).
//! - **Where.** `latest.json` of the latest GitHub Release (the endpoint in
//!   `tauri.conf.json`). The request carries nothing about the user.
//! - **What is trusted.** The download is verified against the public key
//!   in `tauri.conf.json` before anything is installed (minisign, done by
//!   `tauri-plugin-updater`); an update that does not verify is dropped.
//! - **When it is installed.** Never on its own. Once downloaded, the
//!   window shows *Update available — Restart to update*. Restarting stops
//!   the sessions that run, so with sessions running the window asks first
//!   and offers **Update on quit** instead: the update is then installed
//!   when termx quits, and the next start is the new version.
//!
//! # Per platform
//!
//! [`InstallMode`] says whether termx can install the update itself:
//!
//! | Installed from                 | Update                                         |
//! | ------------------------------ | ---------------------------------------------- |
//! | macOS `.app` (from the `.dmg`) | replaced in place, then restarted              |
//! | Windows `-setup.exe` (NSIS)    | the new installer runs, passive, then restarts |
//! | Windows `.msi`                 | the same, through `msiexec` (asks for admin)   |
//! | Linux `.AppImage`              | the file is replaced in place, then restarted  |
//! | Linux `.deb`, anything else    | a link to the release, to install by hand      |
//!
//! A `.deb` belongs to the package manager: replacing it behind its back
//! would need root, and the next `apt` run would not know about it. An app
//! that macOS runs from a randomised read-only copy (App Translocation: it
//! was opened from the disk image or the Downloads folder, still in
//! quarantine) cannot replace itself either.
//!
//! The logic is in [`Updates`], over a [`Source`]; the real source is
//! `tauri-plugin-updater` ([`PluginSource`]), and tests use a fake one.

use std::any::Any;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use termx_core::diagnostics::redact;
use termx_core::diagnostics::tracing::{info, warn};

/// The event the window receives with the [`Status`] whenever it changes.
pub const CHANGED_EVENT: &str = "updates-changed";

/// How long after the start the first automatic check waits: the start of
/// termx and of its sessions comes first.
pub const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);

/// How often termx looks again while it runs.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// The page of every release.
pub const RELEASES_URL: &str = "https://github.com/Jibaru/termx/releases";

/// The value `tauri.conf.json` had before the real public key was set. A
/// build that carries it (or no key) does not look for updates, and the
/// release workflow refuses to build with it.
pub const PLACEHOLDER_PUBKEY: &str = "REPLACE_WITH_THE_UPDATER_PUBLIC_KEY";

/// A release newer than this one, as the source found it.
pub struct Found {
    /// Its version, without `v`.
    pub version: String,
    /// What the source needs to download and install it.
    pub token: Arc<dyn Any + Send + Sync>,
}

/// Where updates come from. Every method blocks: [`Updates`] calls them off
/// the main thread.
pub trait Source: Send + Sync {
    /// The release newer than the running version, if there is one.
    ///
    /// # Errors
    ///
    /// The endpoint cannot be reached, or does not describe this platform.
    fn check(&self) -> Result<Option<Found>, String>;

    /// The verified bytes of the update. `progress` gets the bytes received
    /// so far and the total, when known.
    ///
    /// # Errors
    ///
    /// The download failed, or its signature does not match the key.
    fn download(
        &self,
        found: &Found,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, String>;

    /// Installs `bytes`. On Windows it starts the installer and ends termx
    /// (it does not return when it works); `restart` says whether the
    /// installer starts termx again. Elsewhere the files are replaced and
    /// termx keeps running the old version until it restarts.
    ///
    /// # Errors
    ///
    /// The update could not be installed: termx is as it was.
    fn install(&self, found: &Found, bytes: &[u8], restart: bool) -> Result<(), String>;
}

/// Whether termx can install an update itself where it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallMode {
    /// It downloads it, and installs it on restart or on quit.
    InPlace,
    /// It only says that there is one, with a link to its page: installed
    /// by the package manager (`.deb`), or from a place it cannot change.
    Link,
}

/// What the window shows about updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Status {
    /// Nothing to show: not checked yet, or up to date after a check the
    /// user did not ask for.
    Idle,
    /// Looking for a release. `manual` when the user asked.
    Checking { manual: bool },
    /// The user asked, and this is the latest version.
    UpToDate { version: String },
    /// Downloading `version`.
    Downloading {
        version: String,
        received: u64,
        total: Option<u64>,
    },
    /// `version` is downloaded and verified: restart to install it, or it
    /// is installed when termx quits (`install_on_quit`).
    Ready {
        version: String,
        install_on_quit: bool,
    },
    /// `version` exists, and is installed by hand from `url`.
    Available { version: String, url: String },
    /// The check or the download failed. `manual` when the user asked;
    /// automatic failures are only logged, and try again later.
    Failed { message: String, manual: bool },
    /// This build does not update itself (`reason`): built from source,
    /// for development, or without the key of the releases.
    Unavailable { reason: String },
}

/// Whether this build looks for updates at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// It does, and installs them this way.
    Enabled(InstallMode),
    /// It does not, for this reason (shown to the user who asks).
    Disabled(String),
}

/// The answer to a request to restart now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum RestartAnswer {
    /// termx restarts into the new version.
    Restarting,
    /// Sessions run: nothing was done. Ask the user, then call again with
    /// `force`, or choose to update on quit.
    SessionsRunning { running: usize },
}

struct Inner {
    status: Status,
    found: Option<Arc<Found>>,
    bytes: Option<Arc<Vec<u8>>>,
    install_on_quit: bool,
    busy: bool,
    last_check: Option<Instant>,
}

type Listener = Box<dyn Fn(&Status) + Send + Sync>;

/// The updates of termx: what was found, downloaded, and what the user
/// chose. Shared by the commands, the menu and the timer.
pub struct Updates {
    source: Option<Arc<dyn Source>>,
    mode: InstallMode,
    inner: Mutex<Inner>,
    listener: Mutex<Option<Listener>>,
}

impl Updates {
    /// Updates from `source`, installed as `availability` says, or none.
    #[must_use]
    pub fn new(source: Option<Arc<dyn Source>>, availability: &Availability) -> Self {
        let (source, mode, status) = match (source, availability) {
            (Some(source), Availability::Enabled(mode)) => (Some(source), *mode, Status::Idle),
            (_, Availability::Disabled(reason)) => (
                None,
                InstallMode::Link,
                Status::Unavailable {
                    reason: reason.clone(),
                },
            ),
            (None, Availability::Enabled(_)) => (
                None,
                InstallMode::Link,
                Status::Unavailable {
                    reason: "updates could not be set up; see the log".to_owned(),
                },
            ),
        };
        Self {
            source,
            mode,
            inner: Mutex::new(Inner {
                status,
                found: None,
                bytes: None,
                install_on_quit: false,
                busy: false,
                last_check: None,
            }),
            listener: Mutex::new(None),
        }
    }

    /// Calls `listener` with every new status.
    pub fn on_change(&self, listener: impl Fn(&Status) + Send + Sync + 'static) {
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(listener));
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The status now.
    #[must_use]
    pub fn status(&self) -> Status {
        self.inner().status.clone()
    }

    /// Whether this build looks for updates.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.source.is_some()
    }

    fn set(&self, status: Status) {
        self.inner().status = status.clone();
        if let Some(listener) = self
            .listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            listener(&status);
        }
    }

    /// Whether an automatic check is due at `now`: never checked, or
    /// checked more than `interval` ago, and nothing found yet.
    #[must_use]
    pub fn due(&self, now: Instant, interval: Duration) -> bool {
        let inner = self.inner();
        self.source.is_some()
            && !inner.busy
            && inner.found.is_none()
            && inner
                .last_check
                .is_none_or(|last| now.saturating_duration_since(last) >= interval)
    }

    /// Looks for a release, and downloads it when termx can install it.
    /// Blocks: call it off the main thread. `manual` when the user asked:
    /// then being up to date, and failures, are shown.
    pub fn check(&self, manual: bool) {
        let Some(source) = self.source.clone() else {
            // Shown again, for the user who asked.
            if manual {
                let status = self.status();
                self.set(status);
            }
            return;
        };
        {
            let mut inner = self.inner();
            if inner.busy {
                return;
            }
            // Found already: say it again rather than download it twice.
            if inner.found.is_some() {
                let status = inner.status.clone();
                drop(inner);
                self.set(status);
                return;
            }
            inner.busy = true;
            inner.last_check = Some(Instant::now());
        }
        self.set(Status::Checking { manual });
        let outcome = self.check_and_fetch(source.as_ref(), manual);
        self.inner().busy = false;
        match outcome {
            Ok(status) => self.set(status),
            Err(message) => {
                warn!(error = %redact::text(&message), manual, "could not check for updates");
                self.set(if manual {
                    Status::Failed { message, manual }
                } else {
                    Status::Idle
                });
            }
        }
    }

    fn check_and_fetch(&self, source: &dyn Source, manual: bool) -> Result<Status, String> {
        let Some(found) = source.check()? else {
            info!(manual, "termx is up to date");
            return Ok(if manual {
                Status::UpToDate {
                    version: env!("CARGO_PKG_VERSION").to_owned(),
                }
            } else {
                Status::Idle
            });
        };
        let found = Arc::new(found);
        let version = found.version.clone();
        info!(version = %version, mode = ?self.mode, "a new version of termx is available");
        if self.mode == InstallMode::Link {
            self.inner().found = Some(Arc::clone(&found));
            return Ok(Status::Available {
                url: release_url(&version),
                version,
            });
        }
        self.set(Status::Downloading {
            version: version.clone(),
            received: 0,
            total: None,
        });
        let mut last_report = Instant::now();
        let mut progress = |received: u64, total: Option<u64>| {
            // A few times a second is enough for a progress bar.
            if last_report.elapsed() >= Duration::from_millis(250) {
                last_report = Instant::now();
                self.set(Status::Downloading {
                    version: version.clone(),
                    received,
                    total,
                });
            }
        };
        let bytes = source.download(&found, &mut progress)?;
        info!(version = %version, bytes = bytes.len(), "update downloaded and verified");
        let mut inner = self.inner();
        inner.found = Some(found);
        inner.bytes = Some(Arc::new(bytes));
        Ok(Status::Ready {
            version,
            install_on_quit: inner.install_on_quit,
        })
    }

    /// Whether to install the downloaded update when termx quits.
    pub fn set_install_on_quit(&self, enabled: bool) {
        let status = {
            let mut inner = self.inner();
            inner.install_on_quit = enabled;
            match &mut inner.status {
                Status::Ready {
                    install_on_quit, ..
                } => {
                    *install_on_quit = enabled;
                    Some(inner.status.clone())
                }
                _ => None,
            }
        };
        if let Some(status) = status {
            info!(enabled, "update on quit");
            self.set(status);
        }
    }

    /// Whether an update is downloaded and verified, ready to install.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.downloaded().is_some()
    }

    /// The update downloaded, if any.
    fn downloaded(&self) -> Option<(Arc<Found>, Arc<Vec<u8>>)> {
        let inner = self.inner();
        Some((
            Arc::clone(inner.found.as_ref()?),
            Arc::clone(inner.bytes.as_ref()?),
        ))
    }

    /// Installs the downloaded update so that the next start is the new
    /// version. `restart` as in [`Source::install`].
    ///
    /// # Errors
    ///
    /// Nothing is downloaded, or the update could not be installed.
    pub fn install(&self, restart: bool) -> Result<(), String> {
        let (Some(source), Some((found, bytes))) = (self.source.as_ref(), self.downloaded()) else {
            return Err("no update is ready to install".to_owned());
        };
        info!(version = %found.version, restart, "installing the update");
        source
            .install(&found, &bytes, restart)
            .inspect_err(|error| {
                warn!(error = %redact::text(error), "the update could not be installed");
            })?;
        // Installed: quitting (the restart, on macOS and Linux) must not
        // install the same bundle a second time.
        self.inner().install_on_quit = false;
        Ok(())
    }

    /// Installs the update and restarts, once quitting has stopped
    /// everything, if the workspace step finished (`saved`). When it did
    /// not, the save may still be under way, and an installer that ends
    /// termx could cut it short: skipped, with the warning quitting gives,
    /// and offered again the next time termx runs.
    ///
    /// # Errors
    ///
    /// The save did not finish, nothing is downloaded, or the update could
    /// not be installed.
    pub fn install_after_save(&self, saved: bool) -> Result<(), String> {
        if !saved {
            crate::shutdown::warn_skipped("update", crate::shutdown::WORKSPACE_STEP);
            return Err(
                "the workspace was still being saved; the update is offered again next time"
                    .to_owned(),
            );
        }
        self.install(true)
    }

    /// Installs the update when termx quits, if the user asked for it.
    /// Called once the sessions have ended and the state is saved.
    pub fn install_on_exit(&self) {
        if !self.inner().install_on_quit {
            return;
        }
        // Logged by `install`; termx quits either way.
        let _ = self.install(false);
    }
}

/// The page of the release `version`.
#[must_use]
pub fn release_url(version: &str) -> String {
    format!("{RELEASES_URL}/tag/v{version}")
}

/// How this build installs updates, from how it was packaged and where it
/// runs. `bundle` is what the bundler wrote into the executable.
#[must_use]
pub fn availability(
    debug_build: bool,
    pubkey: Option<&str>,
    bundle: Option<tauri::utils::config::BundleType>,
    exe: Option<&std::path::Path>,
) -> Availability {
    use tauri::utils::config::BundleType;

    if debug_build {
        return Availability::Disabled("development builds do not update themselves".to_owned());
    }
    match pubkey.map(str::trim) {
        None | Some("") | Some(PLACEHOLDER_PUBKEY) => {
            return Availability::Disabled(
                "this build has no key to verify updates with; download new versions from the releases page".to_owned(),
            );
        }
        Some(_) => {}
    }
    let mode = match bundle {
        Some(BundleType::Nsis | BundleType::Msi | BundleType::AppImage) => InstallMode::InPlace,
        Some(BundleType::App) if cfg!(target_os = "macos") => {
            let movable = exe.is_some_and(|exe| {
                crate::notify::permission::runs_from_app_bundle(exe)
                    && !exe.to_string_lossy().contains("/AppTranslocation/")
            });
            if movable {
                InstallMode::InPlace
            } else {
                InstallMode::Link
            }
        }
        _ => InstallMode::Link,
    };
    Availability::Enabled(mode)
}

/// Application state for updates, managed by Tauri.
pub struct UpdatesState(pub Arc<Updates>);

impl UpdatesState {
    /// The updates of this build: from GitHub Releases in a release build
    /// with the key of the releases, none otherwise.
    #[must_use]
    pub fn start<R: Runtime>(app: &AppHandle<R>) -> Self {
        let pubkey = app
            .config()
            .plugins
            .0
            .get("updater")
            .and_then(|updater| updater.get("pubkey"))
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned);
        let exe = std::env::current_exe().ok();
        let availability = availability(
            cfg!(debug_assertions),
            pubkey.as_deref(),
            tauri::utils::platform::bundle_type(),
            exe.as_deref(),
        );
        info!(availability = ?availability, "updates");
        let source: Option<Arc<dyn Source>> = match availability {
            Availability::Enabled(_) => Some(Arc::new(PluginSource { app: app.clone() })),
            Availability::Disabled(_) => None,
        };
        Self(Arc::new(Updates::new(source, &availability)))
    }

    /// Without updates: for tests.
    #[must_use]
    pub fn disabled() -> Self {
        Self(Arc::new(Updates::new(
            None,
            &Availability::Disabled("tests".to_owned()),
        )))
    }

    /// Tells the window about every change, and checks on a timer, on a
    /// thread of its own, while `updates.check` is on.
    pub fn watch<R: Runtime>(app: &AppHandle<R>) {
        let Some(state) = app.try_state::<Self>() else {
            return;
        };
        let updates = Arc::clone(&state.0);
        let handle = app.clone();
        updates.on_change(move |status| {
            if let Err(error) = handle.emit(CHANGED_EVENT, status) {
                warn!(error = %error, "could not tell the window about an update");
            }
        });
        if !updates.enabled() {
            return;
        }
        let app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("termx-updates".to_owned())
            .spawn(move || {
                std::thread::sleep(FIRST_CHECK_DELAY);
                loop {
                    if checks_enabled(&app) && updates.due(Instant::now(), CHECK_INTERVAL) {
                        updates.check(false);
                    }
                    std::thread::sleep(Duration::from_secs(60));
                }
            });
        if let Err(error) = spawned {
            warn!(error = %error, "could not start the thread that checks for updates");
        }
    }

    /// Checks now, because the user asked, on a thread of its own.
    pub fn check_now(&self) {
        let updates = Arc::clone(&self.0);
        let spawned = std::thread::Builder::new()
            .name("termx-update-check".to_owned())
            .spawn(move || updates.check(true));
        if let Err(error) = spawned {
            warn!(error = %error, "could not start the thread that checks for updates");
        }
    }
}

/// Whether `updates.check` is on.
fn checks_enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<crate::config::ConfigState>()
        .and_then(|state| {
            state
                .service()
                .map(|service| service.snapshot().effective.config.updates.check)
        })
        .unwrap_or(true)
}

/// Restarts into the downloaded update, unless sessions run and the user
/// did not confirm (`force`).
///
/// # Errors
///
/// Nothing is downloaded, or it could not be installed.
pub fn restart<R: Runtime>(app: &AppHandle<R>, force: bool) -> Result<RestartAnswer, String> {
    let Some(state) = app.try_state::<UpdatesState>() else {
        return Err("updates are not available".to_owned());
    };
    if !state.0.ready() {
        return Err("no update is ready to install".to_owned());
    }
    let running = crate::quit::running_sessions(app);
    if running > 0 && !force {
        return Ok(RestartAnswer::SessionsRunning { running });
    }
    let confirm_quit = || {
        if let Some(quit) = app.try_state::<crate::quit::QuitState>() {
            quit.confirm();
        }
    };
    if cfg!(windows) {
        confirm_quit();
        // The installer ends termx at once: save and stop everything first,
        // as quitting does.
        let saved = crate::shutdown(app);
        if let Err(error) = state.0.install_after_save(saved) {
            // The sessions are stopped already: start again, on the version
            // that runs, rather than stay without them.
            app.request_restart();
            return Err(error);
        }
        // Not reached when the installer started.
        return Ok(RestartAnswer::Restarting);
    }
    state.0.install(true)?;
    confirm_quit();
    info!("restarting into the update");
    app.request_restart();
    Ok(RestartAnswer::Restarting)
}

/// Opens the page of the release found (or of every release) in the
/// browser. Never a URL from the window.
///
/// # Errors
///
/// The browser could not be opened.
pub fn open_page<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = match app
        .try_state::<UpdatesState>()
        .map(|state| state.0.status())
    {
        Some(Status::Available { url, .. }) => url,
        Some(Status::Ready { version, .. }) => release_url(&version),
        _ => format!("{RELEASES_URL}/latest"),
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| error.to_string())
}

/// Updates from GitHub Releases, through `tauri-plugin-updater`.
struct PluginSource<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> PluginSource<R> {
    fn update(found: &Found) -> Result<&tauri_plugin_updater::Update, String> {
        found
            .token
            .downcast_ref::<tauri_plugin_updater::Update>()
            .ok_or_else(|| "the update is of another source".to_owned())
    }
}

impl<R: Runtime> Source for PluginSource<R> {
    fn check(&self) -> Result<Option<Found>, String> {
        use tauri_plugin_updater::UpdaterExt;
        let updater = self
            .app
            .updater_builder()
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|error| error.to_string())?;
        let update =
            tauri::async_runtime::block_on(updater.check()).map_err(|error| error.to_string())?;
        Ok(update.map(|update| Found {
            version: update.version.clone(),
            token: Arc::new(update),
        }))
    }

    fn download(
        &self,
        found: &Found,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, String> {
        let update = Self::update(found)?;
        let mut received: u64 = 0;
        tauri::async_runtime::block_on(update.download(
            |chunk, total| {
                received += chunk as u64;
                progress(received, total);
            },
            || {},
        ))
        .map_err(|error| error.to_string())
    }

    fn install(&self, found: &Found, bytes: &[u8], restart: bool) -> Result<(), String> {
        let update = Self::update(found)?.clone().restart_after_install(restart);
        update.install(bytes).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tauri::utils::config::BundleType;

    use super::*;

    /// A source that finds what it is told to, and records what it is
    /// asked.
    #[derive(Default)]
    struct FakeSource {
        release: Mutex<Option<String>>,
        fail_check: Mutex<Option<String>>,
        fail_download: Mutex<Option<String>>,
        checks: AtomicUsize,
        downloads: AtomicUsize,
        installs: Mutex<Vec<(String, usize, bool)>>,
    }

    impl Source for FakeSource {
        fn check(&self) -> Result<Option<Found>, String> {
            self.checks.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = self.fail_check.lock().unwrap().clone() {
                return Err(error);
            }
            Ok(self.release.lock().unwrap().clone().map(|version| Found {
                version,
                token: Arc::new(()),
            }))
        }

        fn download(
            &self,
            _: &Found,
            progress: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<Vec<u8>, String> {
            self.downloads.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = self.fail_download.lock().unwrap().clone() {
                return Err(error);
            }
            progress(3, Some(3));
            Ok(vec![1, 2, 3])
        }

        fn install(&self, found: &Found, bytes: &[u8], restart: bool) -> Result<(), String> {
            self.installs
                .lock()
                .unwrap()
                .push((found.version.clone(), bytes.len(), restart));
            Ok(())
        }
    }

    fn with(source: &Arc<FakeSource>, mode: InstallMode) -> (Updates, Arc<Mutex<Vec<Status>>>) {
        let updates = Updates::new(
            Some(Arc::clone(source) as Arc<dyn Source>),
            &Availability::Enabled(mode),
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        updates.on_change(move |status| record.lock().unwrap().push(status.clone()));
        (updates, seen)
    }

    fn release(source: &FakeSource, version: &str) {
        *source.release.lock().unwrap() = Some(version.to_owned());
    }

    #[test]
    fn a_new_version_is_downloaded_and_waits_for_a_restart() {
        let source = Arc::new(FakeSource::default());
        release(&source, "0.2.0");
        let (updates, seen) = with(&source, InstallMode::InPlace);

        updates.check(false);

        assert_eq!(
            updates.status(),
            Status::Ready {
                version: "0.2.0".to_owned(),
                install_on_quit: false
            }
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0], Status::Checking { manual: false });
        assert!(matches!(seen[1], Status::Downloading { .. }));
        // Never installed without the user.
        assert!(source.installs.lock().unwrap().is_empty());
    }

    #[test]
    fn up_to_date_is_only_said_to_the_user_who_asked() {
        let source = Arc::new(FakeSource::default());
        let (updates, _) = with(&source, InstallMode::InPlace);

        updates.check(false);
        assert_eq!(updates.status(), Status::Idle);

        updates.check(true);
        assert_eq!(
            updates.status(),
            Status::UpToDate {
                version: env!("CARGO_PKG_VERSION").to_owned()
            }
        );
    }

    #[test]
    fn failures_are_shown_only_when_asked_and_tried_again_later() {
        let source = Arc::new(FakeSource::default());
        *source.fail_check.lock().unwrap() = Some("offline".to_owned());
        let (updates, _) = with(&source, InstallMode::InPlace);

        updates.check(false);
        assert_eq!(updates.status(), Status::Idle);
        let now = Instant::now();
        assert!(!updates.due(now, CHECK_INTERVAL), "checked just now");
        assert!(updates.due(now + CHECK_INTERVAL, CHECK_INTERVAL));

        updates.check(true);
        assert_eq!(
            updates.status(),
            Status::Failed {
                message: "offline".to_owned(),
                manual: true
            }
        );

        // A download that fails (a bad signature) installs nothing.
        *source.fail_check.lock().unwrap() = None;
        *source.fail_download.lock().unwrap() = Some("signature mismatch".to_owned());
        release(&source, "0.2.0");
        updates.check(true);
        assert!(matches!(updates.status(), Status::Failed { .. }));
        assert!(updates.install(true).is_err());
        assert!(source.installs.lock().unwrap().is_empty());
    }

    #[test]
    fn where_termx_cannot_install_it_only_links_to_the_release() {
        let source = Arc::new(FakeSource::default());
        release(&source, "0.3.1");
        let (updates, _) = with(&source, InstallMode::Link);

        updates.check(false);

        assert_eq!(
            updates.status(),
            Status::Available {
                version: "0.3.1".to_owned(),
                url: "https://github.com/Jibaru/termx/releases/tag/v0.3.1".to_owned()
            }
        );
        assert_eq!(source.downloads.load(Ordering::SeqCst), 0);
        assert!(updates.install(true).is_err());
    }

    #[test]
    fn once_found_it_is_not_looked_for_or_downloaded_again() {
        let source = Arc::new(FakeSource::default());
        release(&source, "0.2.0");
        let (updates, _) = with(&source, InstallMode::InPlace);

        updates.check(false);
        assert!(!updates.due(Instant::now() + CHECK_INTERVAL * 2, CHECK_INTERVAL));
        updates.check(true);

        assert_eq!(source.checks.load(Ordering::SeqCst), 1);
        assert_eq!(source.downloads.load(Ordering::SeqCst), 1);
        assert!(matches!(updates.status(), Status::Ready { .. }));
    }

    #[test]
    fn update_on_quit_installs_when_termx_quits_without_restarting_it() {
        let source = Arc::new(FakeSource::default());
        release(&source, "0.2.0");
        let (updates, _) = with(&source, InstallMode::InPlace);
        updates.check(false);

        updates.install_on_exit();
        assert!(source.installs.lock().unwrap().is_empty(), "not asked for");

        updates.set_install_on_quit(true);
        assert_eq!(
            updates.status(),
            Status::Ready {
                version: "0.2.0".to_owned(),
                install_on_quit: true
            }
        );
        updates.install_on_exit();
        assert_eq!(
            source.installs.lock().unwrap().as_slice(),
            [("0.2.0".to_owned(), 3, false)]
        );
    }

    #[test]
    fn restart_now_installs_and_asks_for_a_restart() {
        let source = Arc::new(FakeSource::default());
        release(&source, "0.2.0");
        let (updates, _) = with(&source, InstallMode::InPlace);
        assert!(updates.install(true).is_err(), "nothing downloaded");
        updates.check(false);

        updates.install(true).unwrap();
        assert_eq!(
            source.installs.lock().unwrap().as_slice(),
            [("0.2.0".to_owned(), 3, true)]
        );
    }

    #[test]
    fn restart_now_is_not_installed_while_the_save_may_still_run() {
        let source = Arc::new(FakeSource::default());
        release(&source, "0.2.0");
        let (updates, _) = with(&source, InstallMode::InPlace);
        updates.check(false);
        let log = crate::test_support::TestLog::new();

        let skipped =
            termx_core::diagnostics::tracing::dispatcher::with_default(&log.dispatch, || {
                updates.install_after_save(false)
            });

        assert!(skipped.is_err());
        assert!(source.installs.lock().unwrap().is_empty());
        // Still ready: offered again.
        assert!(updates.ready());
        let records = log.finish();
        let warning = records
            .iter()
            .find(|record| {
                record["msg"]
                    .as_str()
                    .is_some_and(|msg| msg.starts_with("a final step of quitting is skipped"))
            })
            .unwrap_or_else(|| panic!("no warning: {records:?}"));
        assert_eq!(warning["level"], "WARN");
        assert_eq!(warning["fields"]["step"], "update");
        assert_eq!(warning["fields"]["after"], "workspace");

        updates.install_after_save(true).unwrap();
        assert_eq!(
            source.installs.lock().unwrap().as_slice(),
            [("0.2.0".to_owned(), 3, true)]
        );
    }

    #[test]
    fn restart_now_after_update_on_quit_installs_once() {
        let source = Arc::new(FakeSource::default());
        release(&source, "0.2.0");
        let (updates, _) = with(&source, InstallMode::InPlace);
        updates.check(false);
        updates.set_install_on_quit(true);

        // Restart now, then the exit of the restart.
        updates.install(true).unwrap();
        updates.install_on_exit();

        assert_eq!(
            source.installs.lock().unwrap().as_slice(),
            [("0.2.0".to_owned(), 3, true)]
        );
    }

    #[test]
    fn a_build_without_updates_says_why_and_never_checks() {
        let updates = Updates::new(
            None,
            &Availability::Disabled("development builds do not update themselves".to_owned()),
        );
        updates.check(true);
        assert!(!updates.due(Instant::now(), CHECK_INTERVAL));
        assert_eq!(
            updates.status(),
            Status::Unavailable {
                reason: "development builds do not update themselves".to_owned()
            }
        );
    }

    #[test]
    fn only_release_builds_with_the_key_look_and_each_package_updates_its_way() {
        let key = Some("dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk=");
        assert!(matches!(
            availability(true, key, Some(BundleType::Nsis), None),
            Availability::Disabled(_)
        ));
        for missing in [None, Some(""), Some(PLACEHOLDER_PUBKEY)] {
            assert!(matches!(
                availability(false, missing, Some(BundleType::Nsis), None),
                Availability::Disabled(_)
            ));
        }
        let mode = |bundle| match availability(false, key, bundle, None) {
            Availability::Enabled(mode) => mode,
            Availability::Disabled(reason) => panic!("{reason}"),
        };
        assert_eq!(mode(Some(BundleType::Nsis)), InstallMode::InPlace);
        assert_eq!(mode(Some(BundleType::Msi)), InstallMode::InPlace);
        assert_eq!(mode(Some(BundleType::AppImage)), InstallMode::InPlace);
        assert_eq!(mode(Some(BundleType::Deb)), InstallMode::Link);
        assert_eq!(mode(Some(BundleType::Rpm)), InstallMode::Link);
        // Built from source with `cargo build`: no package to update.
        if !cfg!(target_os = "macos") {
            assert_eq!(mode(None), InstallMode::Link);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_app_updates_itself_only_from_a_place_it_can_change() {
        use std::path::Path;
        let key = Some("key");
        let mode =
            |exe: &str| match availability(false, key, Some(BundleType::App), Some(Path::new(exe)))
            {
                Availability::Enabled(mode) => mode,
                Availability::Disabled(reason) => panic!("{reason}"),
            };
        assert_eq!(
            mode("/Applications/termx.app/Contents/MacOS/termx"),
            InstallMode::InPlace
        );
        assert_eq!(
            mode("/private/var/folders/x/T/AppTranslocation/1234/d/termx.app/Contents/MacOS/termx"),
            InstallMode::Link
        );
        assert_eq!(mode("/usr/local/bin/termx"), InstallMode::Link);
    }
}
