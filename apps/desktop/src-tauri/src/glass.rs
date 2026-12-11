//! Liquid Glass behind the floating sidebar, on macOS 26 and later.
//!
//! Tauri can put Liquid Glass behind a whole window only, and the terminals
//! must stay on an opaque plane. termx instead puts one `NSGlassEffectView`,
//! with the rounded corners of the sidebar, below the webview in the content
//! view of the window, at the frame of the sidebar the page reports
//! (`window_set_glass_frame`). The webview is transparent there and paints
//! everything else itself. The glass follows the height of the window as it
//! is resized; the page reports the frame again when the layout changes.
//!
//! Everything here runs on the main thread, as `AppKit` requires: the view
//! is kept in a thread-local of that thread.

use serde::Deserialize;
use tauri::{Runtime, WebviewWindow};

/// The frame of the sidebar, in points (CSS pixels) from the top left of
/// the page, which covers the content view of the window.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct GlassFrame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Larger than any display: a frame beyond it is a mistake of the page.
const MAX_POINTS: f64 = 100_000.0;

impl GlassFrame {
    /// The frame, if it can be one: finite, not negative, with an area.
    #[must_use]
    pub fn valid(self) -> Option<Self> {
        let coordinates = [self.x, self.y, self.width, self.height];
        let sane = coordinates
            .iter()
            .all(|value| value.is_finite() && (0.0..=MAX_POINTS).contains(value));
        (sane && self.width >= 1.0 && self.height >= 1.0).then_some(self)
    }

    /// The origin `AppKit` takes for this frame in a view of `height`
    /// points: from the bottom left unless the view is flipped.
    #[must_use]
    pub fn origin_in(self, view_height: f64, flipped: bool) -> (f64, f64) {
        if flipped {
            (self.x, self.y)
        } else {
            (self.x, view_height - self.y - self.height)
        }
    }
}

/// Whether this Mac has Liquid Glass: macOS 26 or later, read from the
/// version of `AppKit` (2685), as window-vibrancy does.
#[cfg(target_os = "macos")]
#[must_use]
pub fn available() -> bool {
    /// `NSAppKitVersionNumber` of macOS 26.
    const LIQUID_GLASS_APPKIT: f64 = 2685.0;
    // SAFETY: a constant of AppKit, set before any code runs.
    #[allow(unsafe_code)]
    let version = unsafe { objc2_app_kit::NSAppKitVersionNumber };
    version >= LIQUID_GLASS_APPKIT
}

#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn available() -> bool {
    false
}

#[cfg(target_os = "macos")]
mod imp {
    use std::cell::RefCell;

    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{
        NSAutoresizingMaskOptions, NSGlassEffectView, NSGlassEffectViewStyle, NSView, NSWindow,
        NSWindowOrderingMode,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use tauri::{Runtime, WebviewWindow};
    use termx_core::diagnostics::tracing;

    use super::GlassFrame;
    use crate::appearance::SIDEBAR_RADIUS;

    struct Glass {
        view: Retained<NSGlassEffectView>,
        frame: Option<GlassFrame>,
        visible: bool,
    }

    thread_local! {
        static GLASS: RefCell<Option<Glass>> = const { RefCell::new(None) };
    }

    /// The content view of the window of `window`.
    fn content_view<R: Runtime>(window: &WebviewWindow<R>) -> Option<Retained<NSView>> {
        let pointer = window.ns_window().ok()?;
        if pointer.is_null() {
            return None;
        }
        // SAFETY: Tauri hands out the NSWindow of this window, which lives
        // as long as `window`; it is only used here, on the main thread.
        #[allow(unsafe_code)]
        let ns_window: &NSWindow = unsafe { &*pointer.cast::<NSWindow>() };
        ns_window.contentView()
    }

    /// Creates the glass view below everything in the content view.
    fn create(mtm: MainThreadMarker, content: &NSView) -> Retained<NSGlassEffectView> {
        let view = NSGlassEffectView::initWithFrame(mtm.alloc(), NSRect::ZERO);
        view.setStyle(NSGlassEffectViewStyle::Regular);
        view.setCornerRadius(SIDEBAR_RADIUS);
        // Its left edge, width and distance to the top and bottom are kept
        // while the window is resized, until the page reports again.
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewHeightSizable
                | NSAutoresizingMaskOptions::ViewMaxXMargin,
        );
        content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
        tracing::info!("Liquid Glass added behind the sidebar");
        view
    }

    fn layout(glass: &Glass, content: &NSView) {
        match glass.frame {
            Some(frame) if glass.visible => {
                let (x, y) = frame.origin_in(content.bounds().size.height, content.isFlipped());
                glass.view.setFrame(NSRect::new(
                    NSPoint::new(x, y),
                    NSSize::new(frame.width, frame.height),
                ));
                glass.view.setHidden(false);
            }
            _ => glass.view.setHidden(true),
        }
    }

    fn update<R: Runtime>(window: &WebviewWindow<R>, apply: impl FnOnce(&mut Glass)) {
        let Some(mtm) = MainThreadMarker::new() else {
            tracing::warn!("the glass of the sidebar can only change on the main thread");
            return;
        };
        let Some(content) = content_view(window) else {
            return;
        };
        GLASS.with_borrow_mut(|slot| {
            let glass = slot.get_or_insert_with(|| Glass {
                view: create(mtm, &content),
                frame: None,
                visible: false,
            });
            apply(glass);
            layout(glass, &content);
        });
    }

    pub fn set_frame<R: Runtime>(
        window: &WebviewWindow<R>,
        frame: Option<GlassFrame>,
        visible: bool,
    ) {
        let target = window.clone();
        let run = move || {
            update(&target, |glass| {
                glass.frame = frame;
                glass.visible = visible;
            });
        };
        if let Err(error) = window.run_on_main_thread(run) {
            tracing::warn!(error = %error, "could not place the glass of the sidebar");
        }
    }

    pub fn set_visible<R: Runtime>(window: &WebviewWindow<R>, visible: bool) {
        let target = window.clone();
        let run = move || {
            update(&target, |glass| glass.visible = visible);
        };
        if let Err(error) = window.run_on_main_thread(run) {
            tracing::warn!(error = %error, "could not change the glass of the sidebar");
        }
    }
}

/// Puts the glass at `frame` (hidden for `None`), shown when `visible`.
pub fn set_frame<R: Runtime>(window: &WebviewWindow<R>, frame: Option<GlassFrame>, visible: bool) {
    #[cfg(target_os = "macos")]
    imp::set_frame(window, frame, visible);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, frame, visible);
}

/// Shows or hides the glass, where it is: hidden while the window is
/// opaque (Reduce transparency, Increase contrast, a page that asks).
pub fn set_visible<R: Runtime>(window: &WebviewWindow<R>, visible: bool) {
    #[cfg(target_os = "macos")]
    imp::set_visible(window, visible);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, visible);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: f64, y: f64, width: f64, height: f64) -> GlassFrame {
        GlassFrame {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn only_a_real_frame_is_taken() {
        assert!(frame(8.0, 8.0, 272.0, 784.0).valid().is_some());
        assert!(frame(8.0, 8.0, 0.0, 784.0).valid().is_none());
        assert!(frame(-1.0, 8.0, 272.0, 784.0).valid().is_none());
        assert!(frame(8.0, f64::NAN, 272.0, 784.0).valid().is_none());
        assert!(frame(8.0, 8.0, f64::INFINITY, 784.0).valid().is_none());
        assert!(frame(8.0, 8.0, 272.0, 1e9).valid().is_none());
    }

    #[test]
    fn the_frame_is_turned_into_appkit_coordinates() {
        // An 800 point window, the sidebar inset 8 points on every side.
        let sidebar = frame(8.0, 8.0, 272.0, 784.0);
        assert_eq!(sidebar.origin_in(800.0, false), (8.0, 8.0));
        assert_eq!(sidebar.origin_in(800.0, true), (8.0, 8.0));
        // A frame that does not reach the bottom.
        let short = frame(8.0, 60.0, 272.0, 400.0);
        assert_eq!(short.origin_in(800.0, false), (8.0, 340.0));
        assert_eq!(short.origin_in(800.0, true), (8.0, 60.0));
    }

    #[test]
    fn the_frame_is_read_as_the_page_sends_it() {
        let read: GlassFrame =
            serde_json::from_str(r#"{"x":8,"y":8,"width":272.5,"height":784}"#).unwrap();
        assert_eq!(read, frame(8.0, 8.0, 272.5, 784.0));
    }
}
