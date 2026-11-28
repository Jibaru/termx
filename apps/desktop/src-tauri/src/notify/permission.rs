//! Whether the system lets termx show notifications, and asking for it.
//!
//! On macOS an application asks once, with a prompt of the system, and the
//! user can turn its notifications off in System Settings at any time;
//! notifications are then dropped without an error. termx asks when the
//! user accepts the Claude Code integration and, failing that, before its
//! first notification, and checks before each one, so that a notification
//! that cannot be shown is logged and the window can say why.
//!
//! Only an application started from its bundle (`termx.app`) has an
//! identity of its own on macOS. The binary that `pnpm dev` runs
//! (`target/debug/termx-desktop`) has none: macOS cannot ask for it, and
//! shows its notifications on behalf of Terminal, if at all. That is
//! [`NotificationPermission::Unbundled`]; to test notifications, build the
//! bundle (see CONTRIBUTING.md).
//!
//! Windows and Linux have no such question for termx: notifications are
//! [`NotificationPermission::Granted`] there, and what the notification
//! server does with them is its own business.

use std::path::Path;

use serde::Serialize;

/// Whether termx can show notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationPermission {
    /// They are shown.
    Granted,
    /// The user turned them off (System Settings on macOS).
    Denied,
    /// Not asked yet: the next notification, or [`request`], asks.
    Prompt,
    /// macOS, not started from the bundle: nothing to ask, and macOS shows
    /// the notifications on behalf of Terminal, if at all.
    Unbundled,
}

/// Where the program at `exe` runs from, as far as notifications go:
/// inside `<name>.app/Contents/MacOS/`.
pub fn is_in_app_bundle(exe: &Path) -> bool {
    let mut parents = exe.ancestors().skip(1);
    let (Some(macos), Some(contents), Some(app)) = (parents.next(), parents.next(), parents.next())
    else {
        return false;
    };
    macos.file_name().is_some_and(|name| name == "MacOS")
        && contents.file_name().is_some_and(|name| name == "Contents")
        && app
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
}

/// Whether the program at `exe` runs from an app bundle, once links are
/// followed: a link to `termx.app/Contents/MacOS/termx-desktop` does.
pub fn runs_from_app_bundle(exe: &Path) -> bool {
    let real = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_owned());
    is_in_app_bundle(&real)
}

/// What the system says now. Never asks the user.
pub fn state() -> NotificationPermission {
    imp::state()
}

/// Asks the user, if they were never asked; otherwise what [`state`] says.
/// Blocks until the user answers: call it off the main thread.
pub fn request() -> NotificationPermission {
    imp::request()
}

/// The page of the system settings where the user turns the notifications
/// of the application `identifier` on and off, if the platform has one.
pub fn settings_url(identifier: &str) -> Option<String> {
    if cfg!(target_os = "macos") {
        Some(format!(
            "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={identifier}"
        ))
    } else if cfg!(windows) {
        Some("ms-settings:notifications".to_owned())
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
// The completion handlers receive raw pointers from the system: see the
// SAFETY notes.
#[allow(unsafe_code)]
mod imp {
    use std::ptr::NonNull;
    use std::sync::OnceLock;
    use std::sync::mpsc;
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::NSError;
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSettings,
        UNUserNotificationCenter,
    };
    use termx_core::diagnostics::tracing::warn;

    use super::NotificationPermission;

    /// How long the system has to say what the settings are.
    const SETTINGS_TIMEOUT: Duration = Duration::from_secs(5);
    /// How long the user has to answer the prompt.
    const PROMPT_TIMEOUT: Duration = Duration::from_secs(600);

    /// Whether this process runs from an application bundle. Decided from
    /// the path of the program: `NSBundle` cannot be asked, because the
    /// notification library gives the main bundle the identifier of
    /// Terminal once it posted a notification from outside a bundle.
    /// `UNUserNotificationCenter` raises an exception, which aborts,
    /// outside a bundle: it is only used when this is true.
    fn bundled() -> bool {
        static BUNDLED: OnceLock<bool> = OnceLock::new();
        *BUNDLED.get_or_init(|| {
            std::env::current_exe().is_ok_and(|exe| super::runs_from_app_bundle(&exe))
        })
    }

    pub fn state() -> NotificationPermission {
        if !bundled() {
            return NotificationPermission::Unbundled;
        }
        let (sender, receiver) = mpsc::channel();
        let handler = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            // SAFETY: the system hands a valid settings object to the handler.
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            let _ = sender.send(status);
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .getNotificationSettingsWithCompletionHandler(&handler);
        match receiver.recv_timeout(SETTINGS_TIMEOUT) {
            Ok(status) => from_status(status),
            Err(_) => {
                // Not knowing must not silence notifications.
                warn!("the notification settings of the system did not answer");
                NotificationPermission::Granted
            }
        }
    }

    pub fn request() -> NotificationPermission {
        let current = state();
        if current != NotificationPermission::Prompt {
            return current;
        }
        let (sender, receiver) = mpsc::channel();
        let handler = RcBlock::new(move |granted: Bool, error: *mut NSError| {
            // SAFETY: the error is either null or a valid NSError.
            let code = unsafe { error.as_ref() }.map(NSError::code);
            let _ = sender.send((granted.as_bool(), code));
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &handler,
            );
        match receiver.recv_timeout(PROMPT_TIMEOUT) {
            Ok((true, _)) => NotificationPermission::Granted,
            Ok((false, code)) => {
                if let Some(code) = code {
                    warn!(code, "the system refused to ask for notifications");
                }
                // Denied, or the system did not ask (an error): what it
                // says now.
                state()
            }
            Err(_) => NotificationPermission::Prompt,
        }
    }

    fn from_status(status: UNAuthorizationStatus) -> NotificationPermission {
        if status == UNAuthorizationStatus::Denied {
            NotificationPermission::Denied
        } else if status == UNAuthorizationStatus::NotDetermined {
            NotificationPermission::Prompt
        } else {
            // Authorized, provisional, ephemeral, or a status newer than
            // this code: let the system decide.
            NotificationPermission::Granted
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::NotificationPermission;

    pub fn state() -> NotificationPermission {
        NotificationPermission::Granted
    }

    pub fn request() -> NotificationPermission {
        NotificationPermission::Granted
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn only_a_program_inside_an_app_bundle_is_bundled() {
        assert!(is_in_app_bundle(&PathBuf::from(
            "/Applications/termx.app/Contents/MacOS/termx-desktop"
        )));
        assert!(is_in_app_bundle(&PathBuf::from(
            "/work/target/debug/bundle/macos/termx.app/Contents/MacOS/termx-desktop"
        )));
        assert!(!is_in_app_bundle(&PathBuf::from(
            "/work/target/debug/termx-desktop"
        )));
        assert!(!is_in_app_bundle(&PathBuf::from(
            "/work/termx.app/Contents/Resources/termx-desktop"
        )));
        assert!(!is_in_app_bundle(&PathBuf::from("termx-desktop")));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_the_program_of_a_bundle_runs_from_the_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let macos = dir.path().join("termx.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let program = macos.join("termx-desktop");
        std::fs::write(&program, "").unwrap();
        let link = dir.path().join("termx");
        std::os::unix::fs::symlink(&program, &link).unwrap();

        assert!(!is_in_app_bundle(&link));
        assert!(runs_from_app_bundle(&link));
        // And the other way round: a link inside a bundle to a bare program.
        let bare = dir.path().join("bare");
        std::fs::write(&bare, "").unwrap();
        let inside = macos.join("other");
        std::os::unix::fs::symlink(&bare, &inside).unwrap();
        assert!(is_in_app_bundle(&inside));
        assert!(!runs_from_app_bundle(&inside));
    }

    #[test]
    fn a_test_binary_is_not_bundled() {
        // `cargo test` runs from `target/`: on macOS that is the dev case.
        let expected = if cfg!(target_os = "macos") {
            NotificationPermission::Unbundled
        } else {
            NotificationPermission::Granted
        };
        assert_eq!(state(), expected);
        assert_eq!(request(), expected);
    }

    #[test]
    fn the_settings_page_names_the_application() {
        let url = settings_url("io.github.jibaru.termx");
        if cfg!(target_os = "macos") {
            assert_eq!(
                url.as_deref(),
                Some(
                    "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=io.github.jibaru.termx"
                )
            );
        } else if cfg!(windows) {
            assert_eq!(url.as_deref(), Some("ms-settings:notifications"));
        } else {
            assert_eq!(url, None);
        }
    }

    #[test]
    fn the_permission_is_sent_in_camel_case() {
        let values = [
            NotificationPermission::Granted,
            NotificationPermission::Denied,
            NotificationPermission::Prompt,
            NotificationPermission::Unbundled,
        ]
        .map(|permission| serde_json::to_value(permission).unwrap());
        assert_eq!(
            values,
            ["granted", "denied", "prompt", "unbundled"].map(serde_json::Value::from)
        );
    }
}
