use std::collections::HashMap;

use vf_core::AppId;
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1::{
    self, ZwlrForeignToplevelHandleV1,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1::{
    self, ZwlrForeignToplevelManagerV1,
};

#[derive(Default)]
struct Toplevel {
    app_id: Option<String>,
    activated: bool,
}

#[derive(Default)]
struct St {
    toplevels: HashMap<ObjectId, Toplevel>,
}

/// The activated toplevel's app id through `zwlr_foreign_toplevel_manager_v1`.
pub(crate) fn focused() -> Option<AppId> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<St>(&conn).ok()?;
    let qh = queue.handle();
    let manager: ZwlrForeignToplevelManagerV1 = globals.bind(&qh, 1..=3, ()).ok()?;
    let mut st = St::default();
    queue.roundtrip(&mut st).ok()?;
    queue.roundtrip(&mut st).ok()?;
    manager.stop();
    let _ = conn.flush();
    active_app(st.toplevels.values())
}

fn active_app<'a>(toplevels: impl IntoIterator<Item = &'a Toplevel>) -> Option<AppId> {
    toplevels.into_iter().find(|t| t.activated).and_then(|t| t.app_id.clone()).map(AppId)
}

fn is_activated(state: &[u8]) -> bool {
    let activated = zwlr_foreign_toplevel_handle_v1::State::Activated as u32;
    state.as_chunks::<4>().0.iter().any(|c| u32::from_ne_bytes(*c) == activated)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut St,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for St {
    fn event(
        st: &mut St,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } = event {
            st.toplevels.insert(toplevel.id(), Toplevel::default());
        }
    }

    event_created_child!(St, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for St {
    fn event(
        st: &mut St,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
        let t = st.toplevels.entry(handle.id()).or_default();
        match event {
            zwlr_foreign_toplevel_handle_v1::Event::AppId { app_id } => t.app_id = Some(app_id),
            zwlr_foreign_toplevel_handle_v1::Event::State { state } => t.activated = is_activated(&state),
            zwlr_foreign_toplevel_handle_v1::Event::Closed => {
                st.toplevels.remove(&handle.id());
                handle.destroy();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_activated_toplevel() {
        let state: Vec<u8> = [1u32, 2].iter().flat_map(|v| v.to_ne_bytes()).collect();
        assert!(is_activated(&state));
        assert!(!is_activated(&1u32.to_ne_bytes()));
        let tops = [
            Toplevel { app_id: Some("firefox".into()), activated: false },
            Toplevel { app_id: Some("foot".into()), activated: true },
        ];
        assert_eq!(active_app(&tops), Some(AppId("foot".into())));
        assert_eq!(active_app(&tops[..1]), None);
    }
}
