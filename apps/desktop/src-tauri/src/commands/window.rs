//! Commands about how the window looks to the system (see `crate::appearance`).

use crate::appearance::{self, Appearance, AppearanceState};

/// What the window looks like: its platform, its title bar and whether its
/// sidebar shows the material of the system. Changes are sent as
/// `window-appearance-changed`.
#[tauri::command]
#[must_use]
pub fn window_appearance(state: tauri::State<'_, AppearanceState>) -> Appearance {
    state.appearance()
}

/// The page's title bar region was double-clicked: zooms or minimises the
/// window, or does nothing, as the settings of the system say.
#[tauri::command]
pub fn window_title_bar_double_click<R: tauri::Runtime>(window: tauri::Window<R>) {
    if let Err(error) = appearance::double_click(&window, appearance::system_double_click()) {
        termx_core::diagnostics::tracing::warn!(
            error = %error,
            "could not answer a double click on the title bar"
        );
    }
}

/// The page has painted once with its appearance and its theme: shows the
/// window, which was created hidden so that no frame of the wrong colours
/// is seen. Does nothing after the first time.
#[tauri::command]
pub fn window_ready<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    appearance::show_main_window(&app, "page ready");
}

/// The page asks for opaque colours (`forced-colors`, `prefers-contrast:
/// more`, `prefers-reduced-transparency`), or no longer: the material of
/// the system is turned off or on to match.
#[tauri::command]
pub fn window_set_page_opaque<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppearanceState>,
    opaque: bool,
) {
    let changed = state.set_page_opaque(opaque);
    appearance::publish(&app, changed);
}

/// Where the floating sidebar is, in points from the top left of the page,
/// or `None` when it is hidden: Liquid Glass (macOS 26 and later) is put
/// behind exactly that frame. Ignored elsewhere.
#[tauri::command]
pub fn window_set_glass_frame<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppearanceState>,
    frame: Option<crate::glass::GlassFrame>,
) {
    if state.plan().backdrop != Some(appearance::Backdrop::Glass) {
        return;
    }
    let visible = state.appearance().material == appearance::Material::Vibrant;
    crate::glass::set_frame(
        &window,
        frame.and_then(crate::glass::GlassFrame::valid),
        visible,
    );
}
