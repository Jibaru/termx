//! Notifications of the system, and the badge of the application icon.
//!
//! The frontend decides when a session needs attention; this module only
//! shows it. A notification is shown with `notify-rust`, which tells which
//! ones are clicked on every platform; clicking one brings the window to
//! the front and sends it [`CLICKED_EVENT`] with the session, which the
//! frontend then shows.
//!
//! The badge (the number of sessions waiting) is shown on the Dock on macOS
//! and on launchers that support it on Linux. Windows has no such badge:
//! there it does nothing.
//!
//! Before each notification termx checks that the system shows it
//! ([`permission`]): one it would drop is logged as a warning instead, so
//! that a missing notification can be told from one never sent.
//!
//! Nothing here logs the title or the body of a notification: they can
//! name a project or quote a session.

pub mod permission;

use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use termx_core::diagnostics::tracing::{debug, warn};

use self::permission::NotificationPermission;

/// The event the window receives when a notification is clicked.
pub const CLICKED_EVENT: &str = "notification-clicked";

/// The longest title and body that are shown, in characters.
const MAX_TEXT_CHARS: usize = 256;

/// How many notifications are watched for a click at once. Each takes a
/// thread that waits; past this, notifications are still shown, without
/// reacting to a click.
const MAX_WATCHED: usize = 16;

/// How long a notification holds its place among the [`MAX_WATCHED`]. One
/// left unclicked in the notification centre can be waited for forever;
/// after this its place goes to a new one (a click on it still works while
/// its thread waits).
const WATCH_TIMEOUT: Duration = Duration::from_secs(10 * 60);

static WATCHED: Watched = Watched::new(MAX_WATCHED, WATCH_TIMEOUT);

/// The places of the notifications watched for a click. A place is freed
/// when the watch ends, or when it is older than `timeout`.
struct Watched {
    max: usize,
    timeout: Duration,
    /// When each place was taken, by number.
    taken: Mutex<Vec<(u64, Instant)>>,
    next: Mutex<u64>,
}

impl Watched {
    const fn new(max: usize, timeout: Duration) -> Self {
        Self {
            max,
            timeout,
            taken: Mutex::new(Vec::new()),
            next: Mutex::new(0),
        }
    }

    /// A place, if one is free at `now`.
    fn take(&self, now: Instant) -> Option<u64> {
        let mut taken = self
            .taken
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        taken.retain(|(_, since)| now.saturating_duration_since(*since) < self.timeout);
        if taken.len() >= self.max {
            return None;
        }
        let mut next = self
            .next
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *next += 1;
        taken.push((*next, now));
        Some(*next)
    }

    /// Gives the place back; nothing if it timed out meanwhile.
    fn free(&self, place: u64) {
        self.taken
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(number, _)| *number != place);
    }
}

/// The payload of [`CLICKED_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationClicked {
    /// The session the notification was about.
    pub session_id: String,
}

/// Shows a notification about `session_id`. Returns at once; the
/// notification is shown, and watched for a click, on a thread of its own.
pub fn show<R: Runtime>(app: &AppHandle<R>, title: &str, body: &str, session_id: String) {
    let title = shorten(title);
    let body = shorten(body);
    let app = app.clone();
    let identifier = app.config().identifier.clone();
    let place = WATCHED.take(Instant::now());
    let spawned = std::thread::Builder::new()
        .name("termx-notification".to_owned())
        .spawn(move || {
            deliver(
                &app,
                &identifier,
                &title,
                &body,
                &session_id,
                place.is_some(),
            );
            if let Some(place) = place {
                WATCHED.free(place);
            }
        });
    if let Err(error) = spawned {
        if let Some(place) = place {
            WATCHED.free(place);
        }
        warn!(error = %error, "could not start the thread of a notification");
    }
}

fn deliver<R: Runtime>(
    app: &AppHandle<R>,
    identifier: &str,
    title: &str,
    body: &str,
    session_id: &str,
    watch: bool,
) {
    if !allowed(permission::request()) {
        return;
    }
    let mut notification = notify_rust::Notification::new();
    notification.summary(title).body(body).appname("termx");
    #[cfg(target_os = "macos")]
    {
        // Only a bundled termx has its own identifier; otherwise the
        // notification is shown on behalf of the default application.
        let _ = notify_rust::set_application(identifier);
    }
    #[cfg(windows)]
    {
        notification.app_id(identifier);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // Servers only report a click on the body for a default action.
        let _ = identifier;
        notification.action("default", "Show");
    }
    let handle = match notification.show() {
        Ok(handle) => handle,
        Err(error) => {
            warn!(error = %error, "a notification could not be shown");
            return;
        }
    };
    if !watch {
        return;
    }
    handle.wait_for_action(|action| {
        if action == "__closed" {
            return;
        }
        debug!("a notification was clicked");
        focus(app, session_id);
    });
}

/// Whether a notification is worth showing with `permission`. Logs why
/// one is not, or may not be, shown.
fn allowed(permission: NotificationPermission) -> bool {
    match permission {
        NotificationPermission::Granted => true,
        NotificationPermission::Denied => {
            warn!("notifications are turned off for termx in the system settings: not shown");
            false
        }
        NotificationPermission::Prompt => {
            warn!("the user did not answer whether termx may show notifications: not shown");
            false
        }
        NotificationPermission::Unbundled => {
            static ONCE: Once = Once::new();
            ONCE.call_once(|| {
                warn!(
                    "termx does not run from its app bundle: macOS shows its notifications on \
                     behalf of Terminal, if at all"
                );
            });
            true
        }
    }
}

/// Brings the window to the front and tells it which session to show.
fn focus<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
    if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    let payload = NotificationClicked {
        session_id: session_id.to_owned(),
    };
    if let Err(error) = app.emit_to(crate::MAIN_WINDOW, CLICKED_EVENT, payload) {
        warn!(error = %error, "the click on a notification could not reach the window");
    }
}

/// Shows `count` on the icon of the application, or nothing for 0.
/// Returns whether the platform shows such a badge.
pub fn set_badge<R: Runtime>(app: &AppHandle<R>, count: u32) -> bool {
    if cfg!(windows) {
        return false;
    }
    let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) else {
        return false;
    };
    let count = (count > 0).then_some(i64::from(count));
    match window.set_badge_count(count) {
        Ok(()) => true,
        Err(error) => {
            debug!(error = %error, "the badge could not be set");
            false
        }
    }
}

/// `text` without control characters, cut at [`MAX_TEXT_CHARS`].
fn shorten(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(MAX_TEXT_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cleaned_and_cut() {
        assert_eq!(shorten("a\u{1b}[31mb\nc"), "a[31mb\nc");
        assert_eq!(shorten(&"x".repeat(1000)).chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn only_a_notification_the_system_would_drop_is_held_back() {
        assert!(allowed(NotificationPermission::Granted));
        // Shown on behalf of Terminal, maybe: still worth trying.
        assert!(allowed(NotificationPermission::Unbundled));
        assert!(!allowed(NotificationPermission::Denied));
        assert!(!allowed(NotificationPermission::Prompt));
    }

    #[test]
    fn a_place_to_watch_a_click_is_freed_after_its_time() {
        let watched = Watched::new(2, Duration::from_secs(60));
        let start = Instant::now();
        let first = watched.take(start).unwrap();
        let _second = watched.take(start + Duration::from_secs(30)).unwrap();
        assert_eq!(watched.take(start + Duration::from_secs(45)), None);

        // Never clicked, never closed: its place comes back anyway.
        let third = watched.take(start + Duration::from_secs(61));
        assert!(third.is_some());
        assert_eq!(watched.take(start + Duration::from_secs(61)), None);

        // Freeing a place that timed out frees no other.
        watched.free(first);
        assert_eq!(watched.take(start + Duration::from_secs(62)), None);
        watched.free(third.unwrap());
        assert!(watched.take(start + Duration::from_secs(62)).is_some());
    }

    #[test]
    fn the_click_is_sent_with_the_session() {
        let payload = serde_json::to_value(NotificationClicked {
            session_id: "s-1".to_owned(),
        })
        .unwrap();
        assert_eq!(payload, serde_json::json!({ "sessionId": "s-1" }));
    }
}
