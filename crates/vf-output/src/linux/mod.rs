mod clip;
#[cfg(test)]
mod compositor;
mod hypr;
mod keys;
mod toplevel;
mod uinput;
mod vkbd;
mod wtype;
mod x11;

use std::sync::Arc;

use vf_core::{Capabilities, ClipboardMethod, InjectMethod, Session};

use crate::Window;
use crate::arboard_clip::ArboardClipboard;
use crate::pipeline::{ClipboardSink, Desktop, Injector};

pub(crate) fn parts(caps: &Capabilities) -> crate::Parts {
    let wayland = matches!(caps.session, Session::Wayland { .. });
    let clipboard: Arc<dyn ClipboardSink> = if wayland && caps.clipboard.contains(&ClipboardMethod::DataControl) {
        Arc::new(clip::DataControlClipboard::new())
    } else {
        Arc::new(ArboardClipboard::new())
    };
    let mut injectors: Vec<Arc<dyn Injector>> = Vec::new();
    for method in &caps.inject {
        match method {
            InjectMethod::VirtualKeyboard => injectors.push(Arc::new(vkbd::VirtualKeyboard::new())),
            InjectMethod::Uinput => injectors.push(Arc::new(uinput::Uinput::new())),
            InjectMethod::XTest => injectors.push(Arc::new(x11::XTest::new())),
            InjectMethod::WtypeBin => injectors.push(Arc::new(wtype::Wtype)),
            other => log::info!("paste injector {other:?} is not built into vf-output; skipping"),
        }
    }
    if caps.inject.contains(&InjectMethod::VirtualKeyboard)
        && !caps.inject.contains(&InjectMethod::WtypeBin)
        && wtype::Wtype::available()
    {
        injectors.push(Arc::new(wtype::Wtype));
    }
    let desktop: Arc<dyn Desktop> = match hypr::Hyprland::find() {
        Some(h) if wayland => Arc::new(h),
        _ => Arc::new(AnyDesktop),
    };
    (clipboard, desktop, injectors)
}

/// Every desktop without a way to send keys to one window.
struct AnyDesktop;

impl Desktop for AnyDesktop {
    fn focused(&self) -> Option<Window> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            // The protocol has no name for a window that lasts, and titles change while a program runs.
            toplevel::focused().map(|app| Window { id: app.0.clone(), app: Some(app), pid: None })
        } else if std::env::var_os("DISPLAY").is_some() {
            x11::focused()
        } else {
            None
        }
    }
}
