use vf_core::Result;

/// Bottom margin of the overlay pill, in logical pixels.
pub const MARGIN_BOTTOM: i32 = 100;

/// Layer-shell overlay layer, `KeyboardMode::None`, anchored bottom with margin 100, empty input region, on the
/// monitor under the cursor (research 03 §9.5–7). Must run before the window is first shown. `None` leaves the
/// output to the compositor, which picks the one the user last interacted with. The window keeps the size it has
/// now, as a size request.
#[cfg(target_os = "linux")]
pub fn style_linux(window: &gtk::ApplicationWindow, monitor: Option<&gtk::gdk::Monitor>) -> Result<()> {
    #[cfg(feature = "layer-shell")]
    {
        layer_shell::style(window, monitor)
    }
    #[cfg(not(feature = "layer-shell"))]
    {
        let _ = (window, monitor);
        anyhow::bail!("vf-platform was built without the `layer-shell` feature; no layer-shell overlay")
    }
}

#[cfg(all(target_os = "linux", feature = "layer-shell"))]
mod layer_shell {
    use gtk::glib::translate::ToGlibPtr;
    use gtk::prelude::*;
    use std::ffi::{c_char, c_int};

    type Window = *mut gtk::ffi::GtkWindow;
    const LAYER_OVERLAY: c_int = 3;
    const KEYBOARD_MODE_NONE: c_int = 0;
    const EDGE_BOTTOM: c_int = 3;

    #[link(name = "gtk-layer-shell")]
    unsafe extern "C" {
        fn gtk_layer_is_supported() -> gtk::glib::ffi::gboolean;
        fn gtk_layer_init_for_window(window: Window);
        fn gtk_layer_set_namespace(window: Window, name_space: *const c_char);
        fn gtk_layer_set_layer(window: Window, layer: c_int);
        fn gtk_layer_set_keyboard_mode(window: Window, mode: c_int);
        fn gtk_layer_set_anchor(window: Window, edge: c_int, anchor_to_edge: gtk::glib::ffi::gboolean);
        fn gtk_layer_set_margin(window: Window, edge: c_int, margin_size: c_int);
        fn gtk_layer_set_monitor(window: Window, monitor: *mut gtk::gdk::ffi::GdkMonitor);
    }

    pub fn style(window: &gtk::ApplicationWindow, monitor: Option<&gtk::gdk::Monitor>) -> vf_core::Result<()> {
        // SAFETY: gtk_layer_is_supported only inspects the default GDK display.
        if unsafe { gtk_layer_is_supported() } == 0 {
            anyhow::bail!("the compositor does not support wlr-layer-shell");
        }
        if window.is_visible() {
            anyhow::bail!("style_linux must run before the overlay window is first shown");
        }
        let (width, height) = window.size();
        let w: Window = window.upcast_ref::<gtk::Window>().to_glib_none().0;
        // SAFETY: `w` is a live, unshown GtkWindow for the whole block, and the monitor pointer outlives the call.
        unsafe {
            gtk_layer_init_for_window(w);
            gtk_layer_set_namespace(w, c"voiceflow-overlay".as_ptr());
            gtk_layer_set_layer(w, LAYER_OVERLAY);
            gtk_layer_set_keyboard_mode(w, KEYBOARD_MODE_NONE);
            gtk_layer_set_anchor(w, EDGE_BOTTOM, 1);
            gtk_layer_set_margin(w, EDGE_BOTTOM, super::MARGIN_BOTTOM);
            if let Some(m) = monitor {
                gtk_layer_set_monitor(w, m.to_glib_none().0);
            }
        }
        window.input_shape_combine_region(Some(&gtk::cairo::Region::create()));
        window.set_size_request(width, height);
        window.resize(1, 1);
        Ok(())
    }
}

/// Non-activating panel at all levels.
pub fn style_macos(ns_window: *mut std::ffi::c_void) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2::runtime::{AnyClass, AnyObject};

        const NON_ACTIVATING_PANEL: usize = 1 << 7;
        const SCREEN_SAVER_LEVEL: isize = 1000;
        const CAN_JOIN_ALL_SPACES: usize = 1 << 0;
        const STATIONARY: usize = 1 << 4;
        const IGNORES_CYCLE: usize = 1 << 6;
        const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
        const BEHAVIOR: usize = CAN_JOIN_ALL_SPACES | STATIONARY | IGNORES_CYCLE | FULL_SCREEN_AUXILIARY;

        anyhow::ensure!(!ns_window.is_null(), "null NSWindow");
        let panel = AnyClass::get(c"NSPanel").ok_or_else(|| anyhow::anyhow!("NSPanel class missing"))?;
        let window = ns_window.cast::<AnyObject>();
        // SAFETY: `ns_window` is a live NSWindow owned by the caller; NSPanel is an NSWindow subclass without extra
        // ivars, so swapping the class keeps the object layout. Every message below is an NSWindow/NSPanel setter.
        unsafe {
            objc2::ffi::object_setClass(window, panel);
            let mask: usize = msg_send![window, styleMask];
            let mask = mask | NON_ACTIVATING_PANEL;
            let _: () = msg_send![window, setStyleMask: mask];
            let _: () = msg_send![window, setFloatingPanel: true];
            let _: () = msg_send![window, setBecomesKeyOnlyIfNeeded: true];
            let _: () = msg_send![window, setHidesOnDeactivate: false];
            let _: () = msg_send![window, setLevel: SCREEN_SAVER_LEVEL];
            let _: () = msg_send![window, setCollectionBehavior: BEHAVIOR];
            let _: () = msg_send![window, setIgnoresMouseEvents: true];
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ns_window;
        anyhow::bail!("style_macos runs only on macOS")
    }
}

/// `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT`.
pub fn style_windows(hwnd: isize) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetWindowLongPtrW, SetWindowPos, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        };

        anyhow::ensure!(hwnd != 0, "null HWND");
        let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
        // SAFETY: `hwnd` is a live window handle owned by the caller.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT) as isize);
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            anyhow::ensure!(SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags) != 0, "SetWindowPos failed");
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd;
        anyhow::bail!("style_windows runs only on Windows")
    }
}
