use vf_core::OverlayMethod;

/// Bottom margin of the overlay pill, in logical pixels.
pub const MARGIN_BOTTOM: i32 = 100;

/// Layer-shell overlay layer, `KeyboardMode::None`, anchored bottom with margin 100, empty input region, on the
/// monitor under the cursor (research 03 §9.5–7). Must run before the window is first shown. `None` leaves the
/// output to the compositor, which picks the one the user last interacted with. The window keeps the size it has
/// now, as a size request.
#[cfg(target_os = "linux")]
pub fn style_linux(window: &gtk::ApplicationWindow, monitor: Option<&gtk::gdk::Monitor>) -> vf_core::Result<()> {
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

/// What macOS needs beyond Tauri's own window settings: the pill stays above every window, on every space and beside a
/// full-screen app, and comes to the front without making VoiceFlow the active app. Call it after the window is shown.
///
/// The window stays the class tao made. tao keeps two fields of its own in it (`WindowState` in tao's
/// `macos/window.rs`), so turning it into an `NSPanel` would leave them to a class that doesn't know them. A window that
/// can't become key and ignores the mouse has nothing left to activate.
#[cfg(target_os = "macos")]
pub fn style_macos(ns_window: *mut std::ffi::c_void) -> vf_core::Result<()> {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    const SCREEN_SAVER_LEVEL: isize = 1000;
    const CAN_JOIN_ALL_SPACES: usize = 1 << 0;
    const STATIONARY: usize = 1 << 4;
    const IGNORES_CYCLE: usize = 1 << 6;
    const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
    const BEHAVIOR: usize = CAN_JOIN_ALL_SPACES | STATIONARY | IGNORES_CYCLE | FULL_SCREEN_AUXILIARY;

    anyhow::ensure!(!ns_window.is_null(), "null NSWindow");
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: `ns_window` is a live NSWindow owned by the caller, on the main thread. All three are NSWindow methods.
    unsafe {
        let _: () = msg_send![window, setLevel: SCREEN_SAVER_LEVEL];
        let _: () = msg_send![window, setCollectionBehavior: BEHAVIOR];
        let _: () = msg_send![window, orderFrontRegardless];
    }
    Ok(())
}

/// The unit one system counts its whole desktop in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// macOS: points. A screen's scale changes nothing about where it is.
    Points,
    /// Windows: pixels. A window is `scale` times as large on a scaled screen.
    Pixels,
}

/// The unit for an overlay that VoiceFlow places itself. The others are placed by the desktop.
pub fn unit(method: OverlayMethod) -> Option<Unit> {
    match method {
        OverlayMethod::MacPanel => Some(Unit::Points),
        OverlayMethod::WinTopmost => Some(Unit::Pixels),
        OverlayMethod::LayerShell | OverlayMethod::X11OverrideRedirect | OverlayMethod::None => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// One screen the way Tauri reports it: every number times the screen's own `scale`, on macOS too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub area: Rect,
    /// `area` without the taskbar, or without the menu bar and the Dock.
    pub work: Rect,
    pub scale: f64,
}

impl Rect {
    fn over(self, by: f64) -> Rect {
        Rect { x: self.x / by, y: self.y / by, w: self.w / by, h: self.h / by }
    }

    /// Squared; 0 inside.
    fn distance(&self, (x, y): (f64, f64)) -> f64 {
        let off = |at: f64, from: f64, len: f64| (from - at).max(at - (from + len)).max(0.0);
        off(x, self.x, self.w).powi(2) + off(y, self.y, self.h).powi(2)
    }
}

/// The top left corner for a pill of `size` (logical pixels), in `unit`: at the bottom centre of the screen the cursor is
/// on, or of the nearest one. Tauri gives the cursor times the main screen's scale, which is `main_scale`.
pub fn spot(
    unit: Unit,
    cursor: (f64, f64),
    main_scale: f64,
    screens: &[Screen],
    size: (f64, f64),
) -> Option<(f64, f64)> {
    let (cursor, screens): (_, Vec<Screen>) = match unit {
        Unit::Pixels => (cursor, screens.to_vec()),
        Unit::Points => {
            let points = |s: &Screen| Screen { area: s.area.over(s.scale), work: s.work.over(s.scale), scale: 1.0 };
            ((cursor.0 / main_scale, cursor.1 / main_scale), screens.iter().map(points).collect())
        }
    };
    let on = screens.iter().min_by(|a, b| a.area.distance(cursor).total_cmp(&b.area.distance(cursor)))?;
    let (w, h) = (size.0 * on.scale, size.1 * on.scale);
    let x = on.work.x + (on.work.w - w) / 2.0;
    let y = on.work.y + on.work.h - f64::from(MARGIN_BOTTOM) * on.scale - h;
    // On a screen too low for the margin the pill keeps to the top edge.
    Some((x.round(), y.max(on.work.y).round()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PILL: (f64, f64) = (400.0, 104.0);

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// Windows: a 1920x1080 main screen with a 48 pixel taskbar, and a 4K one at 150% to the left of it.
    fn windows() -> [Screen; 2] {
        [
            Screen { area: rect(0.0, 0.0, 1920.0, 1080.0), work: rect(0.0, 0.0, 1920.0, 1032.0), scale: 1.0 },
            Screen { area: rect(-3840.0, 0.0, 3840.0, 2160.0), work: rect(-3840.0, 0.0, 3840.0, 2088.0), scale: 1.5 },
        ]
    }

    /// macOS: a 1512x982 laptop at scale 2, and a 1920x1080 screen at scale 1 to the right. In points they touch at 1512.
    fn mac() -> [Screen; 2] {
        [
            Screen { area: rect(0.0, 0.0, 3024.0, 1964.0), work: rect(0.0, 76.0, 3024.0, 1748.0), scale: 2.0 },
            Screen { area: rect(1512.0, 0.0, 1920.0, 1080.0), work: rect(1512.0, 25.0, 1920.0, 1055.0), scale: 1.0 },
        ]
    }

    #[test]
    fn windows_puts_it_on_the_cursors_screen_at_that_screens_scale() {
        let at = |cursor| spot(Unit::Pixels, cursor, 1.0, &windows(), PILL).unwrap();
        assert_eq!(at((960.0, 500.0)), (760.0, 828.0));
        // 600 x 156 pixels there, 150 above the taskbar.
        assert_eq!(at((-100.0, 500.0)), (-2220.0, 1782.0));
    }

    #[test]
    fn macos_counts_in_points_whatever_the_scales() {
        let at = |cursor| spot(Unit::Points, cursor, 2.0, &mac(), PILL).unwrap();
        assert_eq!(at((1000.0, 1000.0)), (556.0, 708.0));
        // At 1000 points, on the laptop. Read as 2000 it would be on the second screen.
        assert_eq!(at((2000.0, 1000.0)), (556.0, 708.0));
        // The cursor is at 1600 points, on the second screen, and arrives as 3200.
        assert_eq!(at((3200.0, 800.0)), (2272.0, 876.0));
    }

    #[test]
    fn a_cursor_between_screens_gets_the_nearest_and_no_screen_gets_nothing() {
        let far = spot(Unit::Pixels, (5000.0, 5000.0), 1.0, &windows(), PILL);
        assert_eq!(far, Some((760.0, 828.0)));
        assert_eq!(spot(Unit::Pixels, (0.0, 0.0), 1.0, &[], PILL), None);
    }

    #[test]
    fn it_never_starts_above_the_screen() {
        let low = Screen { area: rect(0.0, 0.0, 800.0, 150.0), work: rect(0.0, 20.0, 800.0, 130.0), scale: 1.0 };
        assert_eq!(spot(Unit::Pixels, (1.0, 1.0), 1.0, &[low], PILL), Some((200.0, 20.0)));
    }

    #[test]
    fn only_macos_and_windows_leave_the_place_to_us() {
        assert_eq!(unit(OverlayMethod::MacPanel), Some(Unit::Points));
        assert_eq!(unit(OverlayMethod::WinTopmost), Some(Unit::Pixels));
        for m in [OverlayMethod::LayerShell, OverlayMethod::X11OverrideRedirect, OverlayMethod::None] {
            assert_eq!(unit(m), None, "{m:?}");
        }
    }
}
