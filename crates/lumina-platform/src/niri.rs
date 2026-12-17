//! Keep a tray-hidden window off the active workspace on Niri, where
//! xdg_toplevel.set_minimized does not hide it.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::Deserialize;
use serde_json::{Value, json};

const APP_ID: &str = "io.github.ethanffu.LuminaPlayer";
const IPC_TIMEOUT: Duration = Duration::from_millis(100);
const MAX_REPLY_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
struct WindowInfo {
    id: u64,
    pid: Option<u32>,
    app_id: Option<String>,
    workspace_id: Option<u64>,
}

#[derive(Deserialize)]
struct Workspace {
    id: u64,
    output: Option<String>,
    is_active: bool,
    is_focused: bool,
    active_window_id: Option<u64>,
}

#[derive(Deserialize)]
enum Response {
    Windows(Vec<WindowInfo>),
    Workspaces(Vec<Workspace>),
    Handled,
}

/// A player window parked on a separate workspace by close-to-tray.
pub struct ParkedWindow {
    socket: PathBuf,
    id: u64,
    origin: u64,
    output: String,
}

/// Use the Niri workaround only for a native Wayland window in its session.
pub fn socket_for_window(window: &impl HasWindowHandle) -> Option<PathBuf> {
    if !matches!(
        window.window_handle().ok()?.as_raw(),
        RawWindowHandle::Wayland(_)
    ) {
        return None;
    }
    // A nested compositor can inherit NIRI_SOCKET from its parent.
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok()?;
    if !desktop
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("niri"))
    {
        return None;
    }
    std::env::var_os("NIRI_SOCKET")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

fn request(socket: &Path, message: Value) -> io::Result<Response> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(IPC_TIMEOUT))?;
    stream.set_write_timeout(Some(IPC_TIMEOUT))?;
    serde_json::to_writer(&mut stream, &message)?;
    stream.write_all(b"\n")?;
    stream.shutdown(Shutdown::Write)?;
    let mut line = String::new();
    BufReader::new(stream.take(MAX_REPLY_BYTES)).read_line(&mut line)?;
    serde_json::from_str::<Result<Response, String>>(&line)?.map_err(io::Error::other)
}

fn windows(socket: &Path) -> io::Result<Vec<WindowInfo>> {
    match request(socket, json!("Windows"))? {
        Response::Windows(windows) => Ok(windows),
        _ => Err(io::Error::other("unexpected Niri windows reply")),
    }
}

fn workspaces(socket: &Path) -> io::Result<Vec<Workspace>> {
    match request(socket, json!("Workspaces"))? {
        Response::Workspaces(workspaces) => Ok(workspaces),
        _ => Err(io::Error::other("unexpected Niri workspaces reply")),
    }
}

fn is_player(window: &WindowInfo, pid: u32) -> bool {
    window.pid == Some(pid) && window.app_id.as_deref() == Some(APP_ID)
}

fn park_target<'a>(
    workspaces: &'a [Workspace],
    windows: &[WindowInfo],
    origin: &Workspace,
) -> Option<&'a Workspace> {
    workspaces.iter().find(|workspace| {
        workspace.id != origin.id
            && !workspace.is_active
            && workspace.output == origin.output
            && workspace.active_window_id.is_none()
            && windows
                .iter()
                .all(|window| window.workspace_id != Some(workspace.id))
    })
}

fn restore_target(workspaces: &[Workspace], origin: u64, output: &str) -> Option<u64> {
    workspaces
        .iter()
        .find(|workspace| workspace.id == origin && workspace.output.is_some())
        .or_else(|| {
            workspaces.iter().find(|workspace| {
                workspace.is_active && workspace.output.as_deref() == Some(output)
            })
        })
        .or_else(|| workspaces.iter().find(|workspace| workspace.is_focused))
        .map(|workspace| workspace.id)
}

fn action(socket: &Path, action: Value) -> io::Result<()> {
    match request(socket, json!({ "Action": action }))? {
        Response::Handled => Ok(()),
        _ => Err(io::Error::other("unexpected Niri action reply")),
    }
}

fn move_window(socket: &Path, id: u64, workspace: u64) -> io::Result<()> {
    action(
        socket,
        json!({
            "MoveWindowToWorkspace": {
                "window_id": id, "reference": { "Id": workspace }, "focus": false
            }
        }),
    )
}

impl ParkedWindow {
    /// Move the single window owned by this player process to an unused
    /// workspace on the same output without following it.
    pub fn hide(socket: PathBuf) -> io::Result<Self> {
        let pid = std::process::id();
        let windows_before = windows(&socket)?;
        let mut candidates = windows_before
            .iter()
            .filter(|window| is_player(window, pid));
        let window = candidates
            .next()
            .filter(|_| candidates.next().is_none())
            .ok_or_else(|| io::Error::other("could not identify a unique Niri player window"))?;
        let workspaces = workspaces(&socket)?;
        let origin = workspaces
            .iter()
            .find(|workspace| Some(workspace.id) == window.workspace_id)
            .ok_or_else(|| io::Error::other("player workspace is unavailable"))?;
        let output = origin
            .output
            .clone()
            .ok_or_else(|| io::Error::other("player workspace is not on an output"))?;
        let target = park_target(&workspaces, &windows_before, origin)
            .ok_or_else(|| io::Error::other("no unused Niri workspace on the player output"))?;
        move_window(&socket, window.id, target.id)?;
        let parked = Self {
            socket,
            id: window.id,
            origin: origin.id,
            output,
        };
        if let Ok(windows_after) = windows(&parked.socket)
            && !windows_after.iter().any(|window| {
                window.id == parked.id
                    && is_player(window, pid)
                    && window.workspace_id == Some(target.id)
            })
        {
            return Err(io::Error::other("Niri did not move the player window"));
        }
        Ok(parked)
    }

    /// Return to the original workspace when it still exists. Niri can
    /// discard an unnamed workspace when its last window moves away.
    pub fn show(&self) -> io::Result<()> {
        let pid = std::process::id();
        let current = windows(&self.socket)?
            .into_iter()
            .find(|window| window.id == self.id && is_player(window, pid))
            .ok_or_else(|| io::Error::other("parked Niri player window is unavailable"))?;
        if let Ok(workspaces) = workspaces(&self.socket)
            && let Some(target) = restore_target(&workspaces, self.origin, &self.output)
            && Some(target) != current.workspace_id
            && let Err(err) = move_window(&self.socket, self.id, target)
        {
            tracing::debug!(%err, "could not return player to the original Niri workspace");
        }
        action(&self.socket, json!({ "FocusWindow": { "id": self.id } }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(id: u64, output: &str, active: bool, focused: bool) -> Workspace {
        Workspace {
            id,
            output: Some(output.into()),
            is_active: active,
            is_focused: focused,
            active_window_id: None,
        }
    }

    #[test]
    fn parking_uses_an_empty_inactive_workspace_on_the_same_output() {
        let workspaces = [
            workspace(1, "left", true, true),
            workspace(2, "right", false, false),
            workspace(3, "left", false, false),
            workspace(4, "left", false, false),
        ];
        let occupied = WindowInfo {
            id: 10,
            pid: Some(100),
            app_id: None,
            workspace_id: Some(3),
        };
        assert_eq!(
            park_target(&workspaces, &[occupied], &workspaces[0])
                .unwrap()
                .id,
            4
        );
    }

    #[test]
    fn restore_prefers_origin_then_active_workspace_on_original_output() {
        let workspaces = [
            workspace(1, "left", false, false),
            workspace(2, "left", true, false),
            workspace(3, "right", true, true),
        ];
        assert_eq!(restore_target(&workspaces, 1, "left"), Some(1));
        assert_eq!(restore_target(&workspaces, 9, "left"), Some(2));
        assert_eq!(restore_target(&workspaces, 9, "missing"), Some(3));
    }
}
