//! Window-level desktop integration.
//!
//! Always-on-top is implemented with an EWMH `_NET_WM_STATE` ClientMessage on
//! X11. Wayland deliberately has no client-side always-on-top request, so the
//! compositor-owned window menu is reported back to the UI instead.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask};

/// Result of attempting to toggle always-on-top for a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlwaysOnTopOutcome {
    /// X11 accepted the EWMH state change (`true` = pinned on top).
    Applied(bool),
    /// Wayland windows are managed by the compositor; use `show_window_menu`.
    WaylandCompositorManaged,
    /// The windowing system or connection could not apply the request.
    Unsupported(String),
}

/// Request always-on-top (`enabled = true`) or normal stacking for `window`.
pub fn set_always_on_top<W: HasWindowHandle + HasDisplayHandle>(
    window: &W,
    enabled: bool,
) -> AlwaysOnTopOutcome {
    let handle = match window.window_handle() {
        Ok(handle) => handle,
        Err(err) => {
            return AlwaysOnTopOutcome::Unsupported(format!("window handle unavailable: {err}"));
        }
    };
    match handle.as_raw() {
        RawWindowHandle::Wayland(_) => AlwaysOnTopOutcome::WaylandCompositorManaged,
        RawWindowHandle::Xcb(handle) => apply_x11(handle.window.get(), enabled),
        RawWindowHandle::Xlib(handle) => {
            if handle.window == 0 {
                AlwaysOnTopOutcome::Unsupported("invalid X11 window handle".to_string())
            } else {
                apply_x11(handle.window as u32, enabled)
            }
        }
        other => AlwaysOnTopOutcome::Unsupported(format!(
            "always-on-top is not supported on this windowing system ({other:?})"
        )),
    }
}

fn apply_x11(window_id: u32, enabled: bool) -> AlwaysOnTopOutcome {
    let (connection, screen_num) = match x11rb::connect(None) {
        Ok(connection) => connection,
        Err(err) => {
            return AlwaysOnTopOutcome::Unsupported(format!(
                "failed to connect to the X11 display: {err}"
            ));
        }
    };
    let Some(screen) = connection.setup().roots.get(screen_num) else {
        return AlwaysOnTopOutcome::Unsupported("X11 screen is unavailable".to_string());
    };
    let root = screen.root;

    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let state_atom = connection
            .intern_atom(false, b"_NET_WM_STATE")?
            .reply()?
            .atom;
        let above_atom = connection
            .intern_atom(false, b"_NET_WM_STATE_ABOVE")?
            .reply()?
            .atom;
        let action = if enabled {
            1u32 // _NET_WM_STATE_ADD
        } else {
            0u32 // _NET_WM_STATE_REMOVE
        };
        let data = [action, above_atom, 0, 1, 0];
        let event = ClientMessageEvent::new(32, window_id, state_atom, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        connection.send_event(false, root, mask, event)?;
        connection.flush()?;
        Ok(())
    })();

    match result {
        Ok(()) => AlwaysOnTopOutcome::Applied(enabled),
        Err(err) => {
            AlwaysOnTopOutcome::Unsupported(format!("failed to update _NET_WM_STATE: {err}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use raw_window_handle::{
        DisplayHandle, DrmWindowHandle, HandleError, RawDisplayHandle, WaylandDisplayHandle,
        WaylandWindowHandle, WindowHandle, XlibWindowHandle,
    };

    use super::*;

    struct DummyWindow {
        window: Option<RawWindowHandle>,
    }

    impl HasWindowHandle for DummyWindow {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            match &self.window {
                Some(raw) => Ok(unsafe { WindowHandle::borrow_raw(*raw) }),
                None => Err(HandleError::Unavailable),
            }
        }
    }

    impl HasDisplayHandle for DummyWindow {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            let pointer = NonNull::new(&mut 0u8 as *mut u8 as *mut c_void).unwrap();
            let raw = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(pointer));
            Ok(unsafe { DisplayHandle::borrow_raw(raw) })
        }
    }

    #[test]
    fn wayland_is_compositor_managed() {
        let pointer = NonNull::<c_void>::dangling();
        let window = DummyWindow {
            window: Some(RawWindowHandle::Wayland(WaylandWindowHandle::new(pointer))),
        };
        assert_eq!(
            set_always_on_top(&window, true),
            AlwaysOnTopOutcome::WaylandCompositorManaged
        );
    }

    #[test]
    fn unavailable_handle_is_unsupported() {
        let window = DummyWindow { window: None };
        assert!(matches!(
            set_always_on_top(&window, true),
            AlwaysOnTopOutcome::Unsupported(_)
        ));
    }

    #[test]
    fn non_x11_handle_is_unsupported() {
        let window = DummyWindow {
            window: Some(RawWindowHandle::Drm(DrmWindowHandle::new(1))),
        };
        assert!(matches!(
            set_always_on_top(&window, false),
            AlwaysOnTopOutcome::Unsupported(_)
        ));
    }

    #[test]
    fn invalid_xlib_window_is_unsupported_without_connecting() {
        let window = DummyWindow {
            window: Some(RawWindowHandle::Xlib(XlibWindowHandle::new(0))),
        };
        assert!(matches!(
            set_always_on_top(&window, true),
            AlwaysOnTopOutcome::Unsupported(message) if message.contains("invalid X11")
        ));
    }
}
