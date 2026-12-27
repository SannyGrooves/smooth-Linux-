//! The list of open windows, as wlroots compositors and their relatives offer it.
use crate::app::Shell;
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::reexports::client::backend::ObjectData;
use smithay_client_toolkit::reexports::client::protocol::wl_output::WlOutput;
use smithay_client_toolkit::reexports::client::{Connection, Proxy, QueueHandle};
use smithay_client_toolkit::reexports::protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1 as handle;
pub use smithay_client_toolkit::reexports::protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1 as Handle;
use smithay_client_toolkit::reexports::protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1 as Manager};
use std::sync::Arc;

pub struct Tops;

#[derive(Default)]
pub struct Top {
    pub id: u32,
    pub handle: Option<Handle>,
    /// What has been told since the last `done`, which is when it counts.
    pub next: Facts,
    pub now: Facts,
    /// Some windows, such as those that are only a splash screen, never get this far.
    pub known: bool,
}
#[derive(Clone, Default, PartialEq)]
pub struct Facts {
    pub app: String,
    pub title: String,
    pub active: bool,
    pub minimised: bool,
    pub outputs: Vec<WlOutput>,
}

/// `state` is a list of numbers in the byte order of this computer.
pub fn states(raw: &[u8]) -> (bool, bool) {
    let has = |s: handle::State| raw.as_chunks().0.iter().any(|c| u32::from_ne_bytes(*c) == s as u32);
    (has(handle::State::Activated), has(handle::State::Minimized))
}

impl Dispatch2<Manager, Shell> for Tops {
    fn event(&self, app: &mut Shell, _: &Manager, event: manager::Event, _: &Connection, _: &QueueHandle<Shell>) {
        if let manager::Event::Toplevel { toplevel } = event {
            app.top_id += 1;
            app.tops.push(Top { id: app.top_id, handle: Some(toplevel), ..Top::default() });
        }
    }
    fn event_created_child(_: u16, qh: &QueueHandle<Shell>) -> Arc<dyn ObjectData> {
        qh.make_data::<Handle, Tops>(Tops)
    }
}

impl Dispatch2<Handle, Shell> for Tops {
    fn event(&self, app: &mut Shell, h: &Handle, event: handle::Event, _: &Connection, _: &QueueHandle<Shell>) {
        let Some(i) = app.tops.iter().position(|t| t.handle.as_ref().is_some_and(|o| o.id() == h.id())) else { return };
        let t = &mut app.tops[i];
        match event {
            handle::Event::Title { title } => t.next.title = title,
            handle::Event::AppId { app_id } => t.next.app = app_id,
            handle::Event::State { state } => (t.next.active, t.next.minimised) = states(&state),
            handle::Event::OutputEnter { output } => t.next.outputs.push(output),
            handle::Event::OutputLeave { output } => t.next.outputs.retain(|o| *o != output),
            handle::Event::Done => {
                if !t.known || t.now != t.next {
                    t.known = true;
                    t.now = t.next.clone();
                    app.windows_changed();
                }
            }
            handle::Event::Closed => {
                h.destroy();
                app.tops.remove(i);
                app.windows_changed();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_read() {
        let raw = |v: &[u32]| v.iter().flat_map(|n| n.to_ne_bytes()).collect::<Vec<u8>>();
        assert_eq!((states(&raw(&[0, 2])), states(&raw(&[1])), states(&[])), ((true, false), (false, true), (false, false)));
    }
}
