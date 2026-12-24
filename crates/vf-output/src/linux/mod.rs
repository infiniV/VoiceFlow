mod atspi;
mod bus;
mod clip;
#[cfg(test)]
mod compositor;
mod hypr;
mod keys;
mod kwin;
mod layout;
mod remote;
mod toplevel;
mod uinput;
mod vkbd;
mod wtype;
mod x11;

use std::sync::Arc;

use vf_core::{Capabilities, ClipboardMethod, Compositor, InjectMethod, Session};

use self::bus::Bus;
use crate::arboard_clip::ArboardClipboard;
use crate::pipeline::{ClipboardSink, Desktop, Injector};
use crate::{PasteMemory, Window};

/// What an injector may need to know. Making one starts nothing.
struct Setup {
    kde: bool,
    memory: Arc<dyn PasteMemory>,
}

/// The injector of `method`, or `None` if there is none here. The app may only promise what this returns.
fn injector(method: InjectMethod, setup: &Setup) -> Option<Arc<dyn Injector>> {
    let kde = setup.kde;
    let look: layout::Look = Arc::new(move || layout::here(|| if kde { kwin::layout(&Bus::default()) } else { None }));
    Some(match method {
        InjectMethod::VirtualKeyboard => Arc::new(vkbd::VirtualKeyboard::new()),
        InjectMethod::Uinput => Arc::new(uinput::Uinput::new(look)),
        InjectMethod::RemoteDesktop => Arc::new(remote::Remote::new(Bus::default(), setup.memory.clone(), look)),
        InjectMethod::XTest => Arc::new(x11::XTest::new()),
        InjectMethod::WtypeBin => Arc::new(wtype::Wtype),
        _ => return None,
    })
}

pub(crate) fn built(method: InjectMethod) -> bool {
    injector(method, &Setup { kde: false, memory: Arc::new(crate::Forgets) }).is_some()
}

pub(crate) fn parts(caps: &Capabilities, memory: Arc<dyn PasteMemory>) -> crate::Parts {
    let wayland = matches!(caps.session, Session::Wayland { .. });
    let clipboard: Arc<dyn ClipboardSink> = if wayland && caps.clipboard.contains(&ClipboardMethod::DataControl) {
        Arc::new(clip::DataControlClipboard::new())
    } else {
        Arc::new(ArboardClipboard::new())
    };
    let on = |c: Compositor| caps.session == Session::Wayland { compositor: c };
    let setup = Setup { kde: on(Compositor::Kde), memory };
    let injectors = caps.inject.iter().filter_map(|&m| {
        let injector = injector(m, &setup);
        if injector.is_none() {
            log::error!("no injector for {m:?}");
        }
        injector
    });
    let injectors = injectors.collect();
    let desktop: Arc<dyn Desktop> = if on(Compositor::Kde) {
        Arc::new(kwin::Kwin::start(Bus::default()))
    } else if on(Compositor::Gnome) {
        Arc::new(atspi::Atspi::new(Bus::default()))
    } else {
        match hypr::Hyprland::find() {
            Some(h) if wayland => Arc::new(h),
            _ => Arc::new(AnyDesktop),
        }
    };
    (clipboard, desktop, injectors)
}

/// The other desktops.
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
