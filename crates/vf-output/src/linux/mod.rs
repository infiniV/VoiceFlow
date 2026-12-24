mod clip;
mod keys;
mod toplevel;
pub(crate) mod typing;
mod uinput;
mod vkbd;
mod wtype;
mod x11;

use std::sync::Arc;

use vf_core::{AppId, Capabilities, ClipboardMethod, InjectMethod, Session};

use crate::arboard_clip::ArboardClipboard;
use crate::pipeline::{ClipboardSink, Injector};

/// PRIMARY as text; Wayland data-control only for now.
pub(crate) fn read_primary(timeout: std::time::Duration) -> Option<String> {
    std::env::var_os("WAYLAND_DISPLAY")?;
    clip::read_primary(timeout)
}

pub(crate) fn parts(caps: &Capabilities) -> (Arc<dyn ClipboardSink>, Vec<Arc<dyn Injector>>) {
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
    (clipboard, injectors)
}

pub(crate) fn focused_app() -> Option<AppId> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        toplevel::focused()
    } else if std::env::var_os("DISPLAY").is_some() {
        x11::focused_class()
    } else {
        None
    }
}
