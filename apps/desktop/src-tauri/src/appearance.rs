//! How the window looks to the system: its title bar, the material of the
//! system behind its sidebar, and when it falls back to opaque colours.
//!
//! See `docs/window-appearance.md`. In short:
//!
//! - **macOS**: the window is transparent, with its title bar laid over
//!   the content (`TitleBarStyle::Overlay`, no title) and the traffic lights
//!   placed inside the sidebar. The sidebar material of `AppKit`
//!   (`NSVisualEffectView`, through Tauri's window effects) is behind the
//!   whole webview, and follows whether the window is active. Only the
//!   sidebar lets it show through: the terminals are always painted on an
//!   opaque plane. "Reduce transparency" and "Increase contrast" turn the
//!   material off, at once when they change.
//! - **Windows 11** (build 22000 or later): Mica behind a transparent
//!   webview, with the native title bar and caption buttons kept. Windows
//!   10: opaque, as before.
//! - **Linux**: opaque, as before. Transparency in `WebKitGTK` depends on
//!   the compositor and costs every frame.
//!
//! What to do is decided by [`plan`] and [`material`], which only read
//! their arguments; [`build_main_window`] applies it when the window is
//! created, and [`AppearanceState`] keeps what the frontend is told.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::utils::config::{WindowConfig, WindowEffectsConfig};
use tauri::window::{Effect, EffectState};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow, WebviewWindowBuilder};
use termx_core::diagnostics::tracing;

/// Event sent to the window when what it should look like changes: an
/// [`Appearance`].
pub const CHANGED_EVENT: &str = "window-appearance-changed";

/// The first build of Windows 11, the first with Mica.
pub const MICA_MIN_BUILD: u32 = 22_000;

/// Where the left edge of the close button goes, and the `y` that tao
/// turns into its vertical place, in logical pixels: the traffic lights sit
/// in the top of the sidebar, centred 30 px from the top of the window and
/// 20 px from its left, as in the approved design. tao gives the title bar
/// a height of `y` plus the height of a button and leaves the button 9 px
/// above its bottom edge (macOS 15 and later), so its centre is `y - 2`.
pub const TRAFFIC_LIGHTS: (f64, f64) = (20.0, 32.0);

/// The operating system, as far as the window differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    Macos,
    Windows,
    Linux,
}

impl Platform {
    /// The platform termx was built for.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// The title bar of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleBar {
    /// The title bar of the system, with its own buttons, above the page.
    Native,
    /// No title bar: the page goes to the top of the window, and the
    /// buttons of the system (the traffic lights) are laid over it. The
    /// page provides the region that drags the window.
    Overlay,
}

/// The material of the system behind the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// Liquid Glass (macOS 26 and later): an `NSGlassEffectView` with
    /// rounded corners behind the floating sidebar only, sized to the frame
    /// the page reports (see `glass`). The rest of the window is painted by
    /// the page.
    Glass,
    /// The sidebar material of macOS 15 and earlier (`NSVisualEffectView`
    /// behind the whole window), which follows the active state of the
    /// window. The page paints everything but the sidebar.
    Sidebar,
    /// Mica, on Windows 11.
    Mica,
}

impl Backdrop {
    /// The window effects of Tauri that show this material: none for
    /// Liquid Glass, which termx puts behind the sidebar itself, since
    /// Tauri's covers the whole window.
    #[must_use]
    pub fn effects(self) -> Option<WindowEffectsConfig> {
        let (effect, state) = match self {
            Self::Glass => return None,
            Self::Sidebar => (Effect::Sidebar, Some(EffectState::FollowsWindowActiveState)),
            Self::Mica => (Effect::Mica, None),
        };
        Some(WindowEffectsConfig {
            effects: vec![effect],
            state,
            radius: None,
            color: None,
            interactive: false,
        })
    }
}

/// How far the floating sidebar of macOS is from the edges of the window,
/// and the radius of its corners, in points: `--sidebar-inset` and
/// `--sidebar-radius` in `styles/window.css`.
pub const SIDEBAR_INSET: f64 = 8.0;
pub const SIDEBAR_RADIUS: f64 = 12.0;

/// How the window is created on a platform. Fixed for the life of the
/// window: a window cannot become transparent later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPlan {
    pub platform: Platform,
    /// The window and the webview have no background of their own, so
    /// that the material behind them can show.
    pub transparent: bool,
    pub title_bar: TitleBar,
    /// The material behind the window, if any.
    pub backdrop: Option<Backdrop>,
}

/// What the window of `platform` is made of, without Liquid Glass: see
/// [`plan_for`].
#[must_use]
pub fn plan(platform: Platform, windows_build: Option<u32>) -> WindowPlan {
    plan_for(platform, windows_build, false)
}

/// What the window of `platform` is made of. `windows_build` is the build
/// number of Windows, where it is known; `liquid_glass` whether macOS has
/// Liquid Glass (26 and later).
#[must_use]
pub fn plan_for(platform: Platform, windows_build: Option<u32>, liquid_glass: bool) -> WindowPlan {
    match platform {
        Platform::Macos => WindowPlan {
            platform,
            transparent: true,
            title_bar: TitleBar::Overlay,
            backdrop: Some(if liquid_glass {
                Backdrop::Glass
            } else {
                Backdrop::Sidebar
            }),
        },
        // An unknown build is taken as Windows 10: opaque is always safe.
        Platform::Windows if windows_build.is_some_and(|build| build >= MICA_MIN_BUILD) => {
            WindowPlan {
                platform,
                transparent: true,
                title_bar: TitleBar::Native,
                backdrop: Some(Backdrop::Mica),
            }
        }
        Platform::Windows | Platform::Linux => WindowPlan {
            platform,
            transparent: false,
            title_bar: TitleBar::Native,
            backdrop: None,
        },
    }
}

/// The settings of accessibility of the system that ask for no
/// translucency.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Accessibility {
    /// "Reduce transparency" (macOS).
    pub reduce_transparency: bool,
    /// "Increase contrast" (macOS).
    pub increase_contrast: bool,
}

/// What the sidebar is painted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Material {
    /// Transparent, over the material of the system.
    Vibrant,
    /// The colours of the theme, opaque.
    Opaque,
}

/// What can change while the window is open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conditions {
    /// The settings of accessibility of the system (macOS).
    pub accessibility: Accessibility,
    /// The page asked for opaque colours: `forced-colors`, `prefers-contrast:
    /// more` or `prefers-reduced-transparency` match in the webview.
    pub page_opaque: bool,
    /// The window is in the native full screen of macOS.
    pub fullscreen: bool,
}

/// The material of the window planned as `plan`, under `conditions`.
#[must_use]
pub fn material(plan: &WindowPlan, conditions: Conditions) -> Material {
    let Accessibility {
        reduce_transparency,
        increase_contrast,
    } = conditions.accessibility;
    if plan.backdrop.is_some()
        && !reduce_transparency
        && !increase_contrast
        && !conditions.page_opaque
    {
        Material::Vibrant
    } else {
        Material::Opaque
    }
}

/// What the frontend is told about the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    pub platform: Platform,
    pub title_bar: TitleBar,
    pub material: Material,
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
    /// In the native full screen of macOS, where the traffic lights are
    /// hidden with the menu bar: the page needs no room for them.
    pub fullscreen: bool,
}

impl Appearance {
    #[must_use]
    pub fn new(plan: &WindowPlan, conditions: Conditions) -> Self {
        Self {
            platform: plan.platform,
            title_bar: plan.title_bar,
            material: material(plan, conditions),
            reduce_transparency: conditions.accessibility.reduce_transparency,
            increase_contrast: conditions.accessibility.increase_contrast,
            fullscreen: conditions.fullscreen,
        }
    }
}

/// What the window looks like, kept for the frontend, and whether it was
/// shown yet.
#[derive(Debug)]
pub struct AppearanceState {
    plan: WindowPlan,
    conditions: Mutex<Conditions>,
    shown: AtomicBool,
}

impl AppearanceState {
    #[must_use]
    pub fn new(plan: WindowPlan, accessibility: Accessibility) -> Self {
        Self {
            plan,
            conditions: Mutex::new(Conditions {
                accessibility,
                ..Conditions::default()
            }),
            shown: AtomicBool::new(false),
        }
    }

    /// For the platform termx runs on, with its settings now.
    #[must_use]
    pub fn start() -> Self {
        Self::new(
            plan_for(
                Platform::current(),
                crate::terminal::windows_build_number(),
                crate::glass::available(),
            ),
            read_accessibility(),
        )
    }

    #[must_use]
    pub fn plan(&self) -> WindowPlan {
        self.plan
    }

    #[must_use]
    pub fn appearance(&self) -> Appearance {
        Appearance::new(&self.plan, *self.lock())
    }

    /// Records the settings of accessibility. Returns the new appearance
    /// when it changed.
    pub fn set_accessibility(&self, accessibility: Accessibility) -> Option<Appearance> {
        self.change(|conditions| conditions.accessibility = accessibility)
    }

    /// Records whether the page asks for opaque colours. Returns the new
    /// appearance when it changed.
    pub fn set_page_opaque(&self, opaque: bool) -> Option<Appearance> {
        self.change(|conditions| conditions.page_opaque = opaque)
    }

    /// Records whether the window is in full screen. Returns the new
    /// appearance when it changed.
    pub fn set_fullscreen(&self, fullscreen: bool) -> Option<Appearance> {
        self.change(|conditions| conditions.fullscreen = fullscreen)
    }

    /// Whether the window is to be shown now: true once, for the first
    /// caller, whether the page or the fallback timer.
    pub fn take_show(&self) -> bool {
        !self.shown.swap(true, Ordering::SeqCst)
    }

    fn change(&self, apply: impl FnOnce(&mut Conditions)) -> Option<Appearance> {
        let mut conditions = self.lock();
        let before = Appearance::new(&self.plan, *conditions);
        apply(&mut conditions);
        let after = Appearance::new(&self.plan, *conditions);
        (after != before).then_some(after)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Conditions> {
        self.conditions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The appearance the window takes from the theme of the configuration:
/// that of the theme, or the system's with `theme = "system"`.
#[must_use]
pub fn window_theme(themes: &termx_core::config::load::Themes) -> Option<tauri::Theme> {
    if themes.follow_system {
        return None;
    }
    Some(match themes.dark.appearance {
        termx_core::config::theme::Appearance::Light => tauri::Theme::Light,
        termx_core::config::theme::Appearance::Dark => tauri::Theme::Dark,
    })
}

/// The entry of the main window in `tauri.conf.json` (`"create": false`),
/// made as `plan` says. Everything else in the entry is kept: label, title,
/// sizes, drag and drop.
///
/// The window starts hidden, with the appearance of the theme: the page
/// shows it once its colours are in the DOM (see [`show_main_window`]), so that no
/// frame of the wrong colours is ever seen.
#[must_use]
pub fn window_config(
    base: &WindowConfig,
    plan: &WindowPlan,
    material: Material,
    theme: Option<tauri::Theme>,
) -> WindowConfig {
    let mut config = base.clone();
    config.visible = false;
    config.theme = theme;
    if plan.transparent {
        // An opaque background would cover the material.
        config.transparent = true;
        config.background_color = Some(tauri::utils::config::Color(0, 0, 0, 0));
    }
    if plan.title_bar == TitleBar::Overlay {
        config.title_bar_style = tauri::TitleBarStyle::Overlay;
        config.hidden_title = true;
        config.traffic_light_position = Some(tauri::utils::config::LogicalPosition {
            x: TRAFFIC_LIGHTS.0,
            y: TRAFFIC_LIGHTS.1,
        });
    }
    config.window_effects = match (plan.backdrop, material) {
        (Some(backdrop), Material::Vibrant) => backdrop.effects(),
        _ => None,
    };
    config
}

/// Creates the main window, hidden: see [`window_config`].
///
/// # Errors
///
/// When the window cannot be created.
pub fn build_main_window<R: Runtime, M: Manager<R>>(
    manager: &M,
    config: &WindowConfig,
) -> tauri::Result<WebviewWindow<R>> {
    WebviewWindowBuilder::from_config(manager, config)?.build()
}

/// How long the window waits for the page before it is shown anyway.
pub const SHOW_FALLBACK: Duration = Duration::from_millis(500);

/// Shows the main window, once: when the page has applied its
/// appearance and its theme, or after [`SHOW_FALLBACK`], whichever comes
/// first, so that termx can never stay invisible.
pub fn show_main_window<R: Runtime>(app: &AppHandle<R>, why: &'static str) {
    let Some(state) = app.try_state::<AppearanceState>() else {
        return;
    };
    if !state.take_show() {
        return;
    }
    let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) else {
        return;
    };
    tracing::info!(why, "showing the window");
    if let Err(error) = window.show() {
        tracing::warn!(error = %error, "could not show the window");
    }
    if let Err(error) = window.set_focus() {
        tracing::debug!(error = %error, "could not focus the window");
    }
}

/// Shows the main window after [`SHOW_FALLBACK`] if the page has not by
/// then.
pub fn show_main_window_later<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("termx-show-window".to_owned())
        .spawn(move || {
            std::thread::sleep(SHOW_FALLBACK);
            let handle = app.clone();
            if let Err(error) =
                app.run_on_main_thread(move || show_main_window(&handle, "fallback"))
            {
                tracing::warn!(error = %error, "could not show the window");
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(error = %error, "could not start the fallback that shows the window");
    }
}

/// Turns the material behind `window` on or off to match `material`.
/// Tauri reports no failure: the effects of an unsupported platform are
/// left out without an error.
pub fn apply_material<R: Runtime>(
    window: &WebviewWindow<R>,
    plan: &WindowPlan,
    material: Material,
) {
    let Some(backdrop) = plan.backdrop else {
        return;
    };
    if backdrop == Backdrop::Glass {
        crate::glass::set_visible(window, material == Material::Vibrant);
        return;
    }
    let effects = (material == Material::Vibrant)
        .then(|| backdrop.effects())
        .flatten();
    // Always `Ok` in Tauri 2.12.
    let _ = window.set_effects(effects);
}

/// The settings of accessibility that ask for no translucency, now.
#[cfg(target_os = "macos")]
#[must_use]
pub fn read_accessibility() -> Accessibility {
    let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
    Accessibility {
        reduce_transparency: workspace.accessibilityDisplayShouldReduceTransparency(),
        increase_contrast: workspace.accessibilityDisplayShouldIncreaseContrast(),
    }
}

/// The settings of accessibility that ask for no translucency, now. Only
/// read on macOS: Mica follows "Transparency effects" of Windows itself,
/// and the page reports `forced-colors` and `prefers-contrast`
/// ([`AppearanceState::set_page_opaque`]).
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn read_accessibility() -> Accessibility {
    Accessibility::default()
}

/// Reads the settings of accessibility again, and applies the result.
pub fn refresh<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<AppearanceState>() else {
        return;
    };
    let changed = state.set_accessibility(read_accessibility());
    publish(app, changed);
}

/// Records whether `window` is in full screen, and applies the result.
pub fn refresh_fullscreen<R: Runtime>(window: &tauri::Window<R>) {
    let app = window.app_handle();
    let Some(state) = app.try_state::<AppearanceState>() else {
        return;
    };
    let Ok(fullscreen) = window.is_fullscreen() else {
        return;
    };
    let changed = state.set_fullscreen(fullscreen);
    publish(app, changed);
}

/// When the appearance changed, turns the material on or off and tells the
/// window.
pub fn publish<R: Runtime>(app: &AppHandle<R>, changed: Option<Appearance>) {
    let (Some(appearance), Some(state)) = (changed, app.try_state::<AppearanceState>()) else {
        return;
    };
    tracing::info!(
        material = ?appearance.material,
        fullscreen = appearance.fullscreen,
        "the appearance of the window changed"
    );
    if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
        apply_material(&window, &state.plan(), appearance.material);
    }
    if let Err(error) = app.emit_to(crate::MAIN_WINDOW, CHANGED_EVENT, appearance) {
        tracing::warn!(error = %error, "could not tell the window its appearance changed");
    }
}

/// Follows "Reduce transparency" and "Increase contrast" as the user
/// changes them. Call it once, on the main thread.
#[cfg(target_os = "macos")]
// The one call into AppKit that has no safe binding: see the SAFETY note.
#[allow(unsafe_code)]
pub fn watch_accessibility<R: Runtime>(app: &AppHandle<R>) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    use objc2_foundation::NSNotification;

    let app = app.clone();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| refresh(&app));
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the name is a constant of AppKit, and the block lives as long
    // as the observer, which lives as long as the application. The
    // notification centre of NSWorkspace posts on the main thread.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
            None,
            None,
            &block,
        )
    };
    std::mem::forget(observer);
}

/// What a double click on the title bar does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoubleClick {
    /// Zoom the window, or zoom it back.
    Zoom,
    Minimize,
    Nothing,
}

/// What a double click on the title bar does, from the settings of macOS:
/// `AppleActionOnDoubleClick` (System Settings > Desktop & Dock, "Double-click
/// a window's title bar to"), or the older `AppleMiniaturizeOnDoubleClick`
/// when it is not set.
#[must_use]
pub fn double_click_action(action: Option<&str>, legacy_minimize: bool) -> DoubleClick {
    match action {
        Some("Minimize") => DoubleClick::Minimize,
        Some("None") => DoubleClick::Nothing,
        // "Maximize" (zoom) and "Fill" (macOS 15), which a zoom comes
        // closest to, and the values of versions to come.
        Some(_) => DoubleClick::Zoom,
        None if legacy_minimize => DoubleClick::Minimize,
        None => DoubleClick::Zoom,
    }
}

/// What a double click on the title bar does on this Mac.
#[cfg(target_os = "macos")]
#[must_use]
pub fn system_double_click() -> DoubleClick {
    use objc2_foundation::{NSString, NSUserDefaults};

    let defaults = NSUserDefaults::standardUserDefaults();
    let action = defaults
        .stringForKey(&NSString::from_str("AppleActionOnDoubleClick"))
        .map(|value| value.to_string());
    let legacy = defaults.boolForKey(&NSString::from_str("AppleMiniaturizeOnDoubleClick"));
    double_click_action(action.as_deref(), legacy)
}

/// What a double click on the title bar does elsewhere: the title bar is
/// the system's own there, and this is only asked for a region of the page.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn system_double_click() -> DoubleClick {
    DoubleClick::Zoom
}

/// Does to `window` what a double click on its title bar does.
///
/// # Errors
///
/// When the window refuses.
pub fn double_click<R: Runtime>(
    window: &tauri::Window<R>,
    action: DoubleClick,
) -> tauri::Result<()> {
    match action {
        DoubleClick::Zoom if window.is_maximized()? => window.unmaximize(),
        DoubleClick::Zoom => window.maximize(),
        DoubleClick::Minimize => window.minimize(),
        DoubleClick::Nothing => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Conditions = Conditions {
        accessibility: Accessibility {
            reduce_transparency: false,
            increase_contrast: false,
        },
        page_opaque: false,
        fullscreen: false,
    };

    fn with(accessibility: Accessibility) -> Conditions {
        Conditions {
            accessibility,
            ..NONE
        }
    }

    /// The entry of `tauri.conf.json`, as Tauri reads it.
    fn conf_window() -> WindowConfig {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        serde_json::from_value(conf["app"]["windows"][0].clone()).unwrap()
    }

    #[test]
    fn macos_is_transparent_with_the_title_bar_over_the_page() {
        let plan = plan(Platform::Macos, None);
        assert!(plan.transparent);
        assert_eq!(plan.title_bar, TitleBar::Overlay);
        assert_eq!(plan.backdrop, Some(Backdrop::Sidebar));
        assert_eq!(material(&plan, NONE), Material::Vibrant);
    }

    #[test]
    fn macos_26_puts_liquid_glass_behind_the_sidebar_only() {
        let plan = plan_for(Platform::Macos, None, true);
        assert!(plan.transparent);
        assert_eq!(plan.title_bar, TitleBar::Overlay);
        assert_eq!(plan.backdrop, Some(Backdrop::Glass));
        assert_eq!(material(&plan, NONE), Material::Vibrant);
        // No window-wide effect: the glass is sized to the sidebar.
        let config = window_config(&conf_window(), &plan, Material::Vibrant, None);
        assert!(config.window_effects.is_none());
        assert!(config.transparent);
        // Reduce transparency and Increase contrast still win.
        let reduced = with(Accessibility {
            reduce_transparency: true,
            increase_contrast: false,
        });
        assert_eq!(material(&plan, reduced), Material::Opaque);
    }

    #[test]
    fn liquid_glass_is_only_for_macos() {
        for platform in [Platform::Windows, Platform::Linux] {
            let plan = plan_for(platform, Some(22_631), true);
            assert_ne!(plan.backdrop, Some(Backdrop::Glass), "{platform:?}");
        }
        assert_eq!(
            plan_for(Platform::Macos, None, false).backdrop,
            Some(Backdrop::Sidebar)
        );
    }

    #[test]
    fn windows_11_has_mica_and_keeps_its_title_bar() {
        for build in [MICA_MIN_BUILD, 22_631, 26_100] {
            let plan = plan(Platform::Windows, Some(build));
            assert!(plan.transparent, "build {build}");
            assert_eq!(plan.title_bar, TitleBar::Native);
            assert_eq!(plan.backdrop, Some(Backdrop::Mica));
            assert_eq!(material(&plan, NONE), Material::Vibrant);
        }
    }

    #[test]
    fn windows_10_and_an_unknown_build_are_opaque() {
        for build in [Some(19_045), Some(MICA_MIN_BUILD - 1), Some(20_348), None] {
            let plan = plan(Platform::Windows, build);
            assert!(!plan.transparent, "build {build:?}");
            assert_eq!(plan.title_bar, TitleBar::Native);
            assert_eq!(plan.backdrop, None);
            assert_eq!(material(&plan, NONE), Material::Opaque);
        }
    }

    #[test]
    fn linux_is_opaque() {
        let plan = plan(Platform::Linux, None);
        assert!(!plan.transparent);
        assert_eq!(plan.title_bar, TitleBar::Native);
        assert_eq!(plan.backdrop, None);
        assert_eq!(material(&plan, NONE), Material::Opaque);
    }

    #[test]
    fn reduce_transparency_or_increase_contrast_make_it_opaque() {
        let plan = plan(Platform::Macos, None);
        for accessibility in [
            Accessibility {
                reduce_transparency: true,
                increase_contrast: false,
            },
            Accessibility {
                reduce_transparency: false,
                increase_contrast: true,
            },
            Accessibility {
                reduce_transparency: true,
                increase_contrast: true,
            },
        ] {
            assert_eq!(
                material(&plan, with(accessibility)),
                Material::Opaque,
                "{accessibility:?}"
            );
        }
    }

    #[test]
    fn a_page_that_asks_for_opaque_colours_turns_the_material_off() {
        let plan = plan(Platform::Windows, Some(22_631));
        let conditions = Conditions {
            page_opaque: true,
            ..NONE
        };
        assert_eq!(material(&plan, conditions), Material::Opaque);
    }

    #[test]
    fn the_state_reports_a_change_once() {
        let state = AppearanceState::new(plan(Platform::Macos, None), Accessibility::default());
        assert_eq!(state.appearance().material, Material::Vibrant);
        assert_eq!(state.set_accessibility(Accessibility::default()), None);
        let reduced = Accessibility {
            reduce_transparency: true,
            increase_contrast: false,
        };
        let changed = state.set_accessibility(reduced).unwrap();
        assert_eq!(changed.material, Material::Opaque);
        assert!(changed.reduce_transparency);
        assert_eq!(state.set_accessibility(reduced), None);
        assert_eq!(
            state
                .set_accessibility(Accessibility::default())
                .unwrap()
                .material,
            Material::Vibrant
        );

        assert_eq!(
            state.set_page_opaque(true).unwrap().material,
            Material::Opaque
        );
        assert_eq!(state.set_page_opaque(true), None);
        assert_eq!(
            state.set_page_opaque(false).unwrap().material,
            Material::Vibrant
        );

        assert!(state.set_fullscreen(true).unwrap().fullscreen);
        assert_eq!(state.set_fullscreen(true), None);
        assert!(!state.set_fullscreen(false).unwrap().fullscreen);
    }

    #[test]
    fn the_window_is_shown_once() {
        let state = AppearanceState::new(plan(Platform::Linux, None), Accessibility::default());
        assert!(state.take_show());
        assert!(!state.take_show());
        assert!(!state.take_show());
    }

    #[test]
    fn the_window_keeps_its_entry_in_the_configuration() {
        let base = conf_window();
        assert!(!base.create, "termx creates the window itself");
        for platform in [Platform::Macos, Platform::Windows, Platform::Linux] {
            let plan = plan(platform, Some(22_631));
            let config = window_config(&base, &plan, material(&plan, NONE), None);
            assert_eq!(config.label, "main");
            assert_eq!(config.title, base.title);
            assert_eq!((config.width, config.height), (base.width, base.height));
            assert_eq!(
                (config.min_width, config.min_height),
                (base.min_width, base.min_height)
            );
            assert_eq!(config.drag_drop_enabled, base.drag_drop_enabled);
            assert!(!config.drag_drop_enabled);
            // Shown by the page once its colours are applied, or by the fallback.
            assert!(!config.visible, "{platform:?}");
        }
    }

    #[test]
    fn the_window_is_made_as_planned() {
        let base = conf_window();
        let mac = plan(Platform::Macos, None);
        let config = window_config(&base, &mac, Material::Vibrant, Some(tauri::Theme::Light));
        assert!(config.transparent);
        assert_eq!(
            config.background_color,
            Some(tauri::utils::config::Color(0, 0, 0, 0))
        );
        assert_eq!(config.title_bar_style, tauri::TitleBarStyle::Overlay);
        assert!(config.hidden_title);
        assert_eq!(
            config
                .traffic_light_position
                .map(|position| (position.x, position.y)),
            Some(TRAFFIC_LIGHTS)
        );
        assert_eq!(
            config.window_effects.unwrap().effects,
            vec![Effect::Sidebar]
        );
        assert_eq!(config.theme, Some(tauri::Theme::Light));

        // Reduce transparency at start: no material, the rest the same.
        let config = window_config(&base, &mac, Material::Opaque, None);
        assert!(config.transparent);
        assert!(config.window_effects.is_none());
        assert_eq!(config.theme, None);

        let linux = window_config(&base, &plan(Platform::Linux, None), Material::Opaque, None);
        assert!(!linux.transparent);
        assert_eq!(linux.background_color, base.background_color);
        assert_eq!(linux.title_bar_style, base.title_bar_style);
        assert!(linux.traffic_light_position.is_none());
        assert!(linux.window_effects.is_none());

        let mica = window_config(
            &base,
            &plan(Platform::Windows, Some(22_631)),
            Material::Vibrant,
            Some(tauri::Theme::Dark),
        );
        assert!(mica.transparent);
        assert_eq!(mica.title_bar_style, base.title_bar_style);
        assert_eq!(mica.window_effects.unwrap().effects, vec![Effect::Mica]);
    }

    #[test]
    fn the_window_takes_the_appearance_of_the_theme() {
        use termx_core::config::theme::{self, Appearance as ThemeAppearance};
        let themes = |follow_system, appearance| termx_core::config::Themes {
            follow_system,
            dark: theme::base_of(appearance),
            light: theme::base_of(ThemeAppearance::Light),
        };
        assert_eq!(
            window_theme(&themes(false, ThemeAppearance::Dark)),
            Some(tauri::Theme::Dark)
        );
        assert_eq!(
            window_theme(&themes(false, ThemeAppearance::Light)),
            Some(tauri::Theme::Light)
        );
        assert_eq!(window_theme(&themes(true, ThemeAppearance::Dark)), None);
    }

    #[test]
    fn the_appearance_is_sent_in_camel_case() {
        let appearance = Appearance::new(&plan(Platform::Windows, Some(22_631)), NONE);
        assert_eq!(
            serde_json::to_value(appearance).unwrap(),
            serde_json::json!({
                "platform": "windows",
                "titleBar": "native",
                "material": "vibrant",
                "reduceTransparency": false,
                "increaseContrast": false,
                "fullscreen": false,
            })
        );
    }

    #[test]
    fn the_backdrops_ask_for_the_right_effects() {
        assert_eq!(Backdrop::Glass.effects(), None);
        let sidebar = Backdrop::Sidebar.effects().unwrap();
        assert_eq!(sidebar.effects, vec![Effect::Sidebar]);
        assert_eq!(sidebar.state, Some(EffectState::FollowsWindowActiveState));
        assert_eq!(
            Backdrop::Mica.effects().unwrap().effects,
            vec![Effect::Mica]
        );
    }

    #[test]
    fn a_double_click_does_what_the_system_says() {
        assert_eq!(
            double_click_action(Some("Maximize"), false),
            DoubleClick::Zoom
        );
        assert_eq!(double_click_action(Some("Fill"), false), DoubleClick::Zoom);
        assert_eq!(
            double_click_action(Some("Minimize"), false),
            DoubleClick::Minimize
        );
        assert_eq!(
            double_click_action(Some("None"), true),
            DoubleClick::Nothing
        );
        // The newer setting wins over the older one.
        assert_eq!(
            double_click_action(Some("Maximize"), true),
            DoubleClick::Zoom
        );
        assert_eq!(double_click_action(None, true), DoubleClick::Minimize);
        assert_eq!(double_click_action(None, false), DoubleClick::Zoom);
    }

    #[test]
    fn the_platform_is_the_one_built_for() {
        let expected = if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        };
        assert_eq!(Platform::current(), expected);
    }
}
