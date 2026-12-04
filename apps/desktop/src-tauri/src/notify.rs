//! Notifications of the system, and the badge of the application icon.
//!
//! The frontend decides when a session needs attention; this module only
//! shows it. A notification is shown with `notify-rust`, which tells which
//! ones are clicked on every platform; clicking one brings the window to
//! the front and sends it [`CLICKED_EVENT`] with the session, which the
//! frontend then shows.
//!
//! The badge (the number of sessions that need the user, as the frontend
//! counts them) is shown on the Dock on macOS, on launchers that support the
//! Unity launcher API on Linux (others show nothing), and on Windows as an
//! overlay on the taskbar button: a red dot with the count, `9+` past nine,
//! drawn here ([`badge_image`]).
//!
//! Before each notification termx checks, at that moment, that the system
//! shows it ([`permission`]): this is the only place that decides, so a
//! change in the system settings counts at once. The first notification
//! of a run held back that way is logged as a warning, the next ones at
//! debug level, so that a missing notification can be told from one never
//! sent.
//!
//! Nothing here logs the title or the body of a notification: they can
//! name a project or quote a session.

pub mod permission;

use std::sync::atomic::{AtomicBool, Ordering};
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

/// Logs the notifications held back because the system would not show
/// them: the first one of a run as a warning, the others at debug level.
struct HeldBack {
    warned: AtomicBool,
}

impl HeldBack {
    const fn new() -> Self {
        Self {
            warned: AtomicBool::new(false),
        }
    }

    fn note(&self, permission: NotificationPermission) {
        let first = !self.warned.swap(true, Ordering::AcqRel);
        let reason = match permission {
            NotificationPermission::Denied => "turned off in the system settings",
            _ => "the user did not answer whether termx may show them",
        };
        if first {
            warn!(reason, "a notification was not shown");
        } else {
            debug!(reason, "a notification was not shown");
        }
    }
}

static HELD_BACK: HeldBack = HeldBack::new();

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
    if !allowed(permission::request(), &HELD_BACK) {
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
fn allowed(permission: NotificationPermission, held_back: &HeldBack) -> bool {
    match permission {
        NotificationPermission::Granted => true,
        NotificationPermission::Denied | NotificationPermission::Prompt => {
            held_back.note(permission);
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
    let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) else {
        return false;
    };
    #[cfg(windows)]
    let result = {
        let icon = (count > 0)
            .then(|| tauri::image::Image::new_owned(badge_image(count), BADGE_SIZE, BADGE_SIZE));
        window.set_overlay_icon(icon)
    };
    #[cfg(not(windows))]
    let result = window.set_badge_count((count > 0).then_some(i64::from(count)));
    match result {
        Ok(()) => true,
        Err(error) => {
            debug!(error = %error, "the badge could not be set");
            false
        }
    }
}

/// The side of the overlay of the taskbar button on Windows, in pixels.
/// Windows shows it at 16 pixels at 100 %: drawn larger, it stays sharp at
/// larger scales.
pub const BADGE_SIZE: u32 = 32;

/// The digits and `+`, 3 pixels wide and 5 high, one row per byte (the
/// three low bits, the leftmost highest).
const GLYPHS: [(char, [u8; 5]); 11] = [
    ('0', [0b111, 0b101, 0b101, 0b101, 0b111]),
    ('1', [0b010, 0b110, 0b010, 0b010, 0b111]),
    ('2', [0b111, 0b001, 0b111, 0b100, 0b111]),
    ('3', [0b111, 0b001, 0b111, 0b001, 0b111]),
    ('4', [0b101, 0b101, 0b111, 0b001, 0b001]),
    ('5', [0b111, 0b100, 0b111, 0b001, 0b111]),
    ('6', [0b111, 0b100, 0b111, 0b101, 0b111]),
    ('7', [0b111, 0b001, 0b010, 0b010, 0b010]),
    ('8', [0b111, 0b101, 0b111, 0b101, 0b111]),
    ('9', [0b111, 0b101, 0b111, 0b001, 0b111]),
    ('+', [0b000, 0b010, 0b111, 0b010, 0b000]),
];

/// The overlay for `count` (at least 1): a red disc with the count in
/// white, `9+` past nine, as [`BADGE_SIZE`]² RGBA pixels.
#[must_use]
pub fn badge_image(count: u32) -> Vec<u8> {
    let size = BADGE_SIZE as usize;
    let mut pixels = vec![0u8; size * size * 4];
    let text = if count > 9 {
        "9+".to_owned()
    } else {
        count.to_string()
    };
    // The disc, with a soft edge.
    let centre = (size as f32 - 1.0) / 2.0;
    let radius = size as f32 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let distance = ((x as f32 - centre).powi(2) + (y as f32 - centre).powi(2)).sqrt();
            let coverage = (radius - distance).clamp(0.0, 1.0);
            let at = (y * size + x) * 4;
            pixels[at..at + 4].copy_from_slice(&[0xd9, 0x2d, 0x20, (coverage * 255.0) as u8]);
        }
    }
    // The text, centred: the glyphs four times larger for one digit, three
    // times for two.
    let scale = if text.len() == 1 { 4 } else { 3 };
    let glyphs: Vec<[u8; 5]> = text
        .chars()
        .filter_map(|c| GLYPHS.iter().find(|(g, _)| *g == c).map(|(_, rows)| *rows))
        .collect();
    let width = glyphs.len() * 3 * scale + (glyphs.len().saturating_sub(1)) * scale;
    let height = 5 * scale;
    let left = (size - width) / 2;
    let top = (size - height) / 2;
    for (index, rows) in glyphs.iter().enumerate() {
        let x0 = left + index * 4 * scale;
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..3 {
                if bits & (0b100 >> column) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = x0 + column * scale + dx;
                        let y = top + row * scale + dy;
                        let at = (y * size + x) * 4;
                        pixels[at..at + 4].copy_from_slice(&[0xff, 0xff, 0xff, 0xff]);
                    }
                }
            }
        }
    }
    pixels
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
    use termx_core::diagnostics::tracing;

    use super::*;
    use crate::test_support::TestLog;

    #[test]
    fn texts_are_cleaned_and_cut() {
        assert_eq!(shorten("a\u{1b}[31mb\nc"), "a[31mb\nc");
        assert_eq!(shorten(&"x".repeat(1000)).chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn only_a_notification_the_system_would_drop_is_held_back() {
        let held_back = HeldBack::new();
        assert!(allowed(NotificationPermission::Granted, &held_back));
        // Shown on behalf of Terminal, maybe: still worth trying.
        assert!(allowed(NotificationPermission::Unbundled, &held_back));
        assert!(!allowed(NotificationPermission::Denied, &held_back));
        assert!(!allowed(NotificationPermission::Prompt, &held_back));
    }

    #[test]
    fn the_first_notification_held_back_is_a_warning_and_the_next_ones_are_not() {
        let log = TestLog::new();
        let held_back = HeldBack::new();
        tracing::dispatcher::with_default(&log.dispatch, || {
            for _ in 0..3 {
                assert!(!allowed(NotificationPermission::Denied, &held_back));
            }
        });
        let warnings: Vec<_> = log
            .finish()
            .into_iter()
            .filter(|record| record["msg"] == "a notification was not shown")
            .collect();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0]["level"], "WARN");
        assert_eq!(
            warnings[0]["fields"]["reason"],
            "turned off in the system settings"
        );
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
    fn the_overlay_of_windows_is_a_red_disc_with_the_count() {
        let size = BADGE_SIZE as usize;
        let pixel = |image: &[u8], x: usize, y: usize| {
            let at = (y * size + x) * 4;
            [image[at], image[at + 1], image[at + 2], image[at + 3]]
        };
        let one = badge_image(1);
        assert_eq!(one.len(), size * size * 4);
        // Transparent in the corners, red on the edge of the disc.
        assert_eq!(pixel(&one, 0, 0)[3], 0);
        assert_eq!(pixel(&one, 1, size / 2), [0xd9, 0x2d, 0x20, 0xff]);
        let white = |image: &[u8]| {
            image
                .chunks(4)
                .filter(|p| *p == [0xff, 0xff, 0xff, 0xff])
                .count()
        };
        // "1" has 8 lit cells of 4 × 4 pixels, "8" has 13.
        assert_eq!(white(&one), 8 * 16);
        assert_eq!(white(&badge_image(8)), 13 * 16);
        // Past nine, "9+": 12 and 5 cells of 3 × 3 pixels.
        assert_eq!(white(&badge_image(10)), (12 + 5) * 9);
        assert_eq!(badge_image(10), badge_image(250));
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
