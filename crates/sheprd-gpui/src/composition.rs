//! Starting the native GPUI platform.
//!
//! How a Windows window reaches the screen. A page is a child window, so it
//! shows only if GPUI's drawing stays below the window's children. GPUI's
//! DirectComposition target used to be topmost, which hid every page behind
//! GPUI's opaque paint (#826); since gpui-pre 0.3.12 it has sat below them.
//!
//! Opaque windows still start without DirectComposition: GPUI then draws into
//! the window itself, and a page that is not repainting survives a lost GPU
//! device, which it does not under DirectComposition. Only DirectComposition
//! blends with what lies behind the window, so a window that starts
//! translucent keeps it. GPUI reads this once, as it starts: changing the
//! backdrop takes a restart.
//!
//! GPUI takes the choice only from its environment variable. Writing the
//! process's environment has no safe form.
#![cfg_attr(windows, allow(unsafe_code))]

use gpui::Application;

#[cfg(windows)]
const DISABLE: &str = "GPUI_DISABLE_DIRECT_COMPOSITION";

/// Starts GPUI for windows that begin `translucent` or not. The variable
/// lasts only while GPUI starts, so terminals and other programs the app
/// starts never inherit it. A value the user set is left to GPUI.
pub(crate) fn application(translucent: bool) -> Application {
    #[cfg(windows)]
    if !translucent && std::env::var_os(DISABLE).is_none() {
        // SAFETY: Windows guards its environment block, and the standard
        // library's accessors, which other threads use, take its lock.
        unsafe { std::env::set_var(DISABLE, "1") };
        let application = gpui_platform::application();
        // SAFETY: as above.
        unsafe { std::env::remove_var(DISABLE) };
        return application;
    }
    let _ = translucent;
    #[cfg(target_os = "linux")]
    {
        let platform = gpui_platform::current_platform(false);
        PLATFORM.with(|slot| {
            let _ = slot.set(std::rc::Rc::downgrade(&platform));
        });
        Application::with_platform(platform)
    }
    #[cfg(not(target_os = "linux"))]
    gpui_platform::application()
}

// GPUI exposes cursor hiding on Platform only. Keep a weak reference to the
// application's own connection on the UI thread, without extending its life.
#[cfg(target_os = "linux")]
thread_local! {
    static PLATFORM: std::cell::OnceCell<std::rc::Weak<dyn gpui::Platform>> = const { std::cell::OnceCell::new() };
}

#[cfg(target_os = "linux")]
pub(crate) fn hide_cursor_until_mouse_moves() {
    if let Some(platform) = PLATFORM.with(|slot| slot.get().and_then(std::rc::Weak::upgrade)) {
        platform.hide_cursor_until_mouse_moves();
    }
}
