//! The clipboard on Wayland. It is reached through the connection of a window the user is working in,
//! so it is set up when the window opens and dropped when it closes, before that connection is gone.

use freya_winit::plugins::{FreyaPlugin, PluginEvent, PluginHandle};
use freya_winit::reexports::winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

pub struct WaylandClipboardPlugin;

impl FreyaPlugin for WaylandClipboardPlugin {
    fn plugin_id(&self) -> &'static str {
        "wayland-clipboard"
    }

    fn on_event(&mut self, event: &mut PluginEvent, _handle: PluginHandle) {
        match event {
            PluginEvent::WindowCreated { window, .. } => {
                let Ok(handle) = window.display_handle() else {
                    return;
                };
                if let RawDisplayHandle::Wayland(wayland) = handle.as_raw() {
                    // Safety: the display lives as long as the window, and is let go of in WindowClosed.
                    unsafe { flipflop::platform::set_wayland_display(Some(wayland.display)) };
                }
            }
            PluginEvent::WindowClosed { .. } => unsafe {
                flipflop::platform::set_wayland_display(None)
            },
            _ => {}
        }
    }
}
