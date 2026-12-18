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
        let target_id = park_target(&workspaces, &windows_before, origin)
            .ok_or_else(|| io::Error::other("no unused Niri workspace on the player output"))?
            .id;
        move_window(&socket, window.id, target_id)?;
        let parked = Self {
            socket,
            id: window.id,
            origin: origin.id,
            output,
        };
        // The move already succeeded, so a lagging or failed follow-up query
        // must not turn a parked window into an error that loses its handle.
        if let Ok(windows_after) = windows(&parked.socket)
            && !windows_after.iter().any(|window| {
                window.id == parked.id
                    && is_player(window, pid)
                    && window.workspace_id == Some(target_id)
            })
        {
            tracing::debug!(
                window_id = parked.id,
                target_workspace = target_id,
                "Niri did not report the player window on the target workspace after move"
            );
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
        let workspaces = workspaces(&self.socket)?;
        if let Some(target) = restore_target(&workspaces, self.origin, &self.output)
            && Some(target) != current.workspace_id
        {
            move_window(&self.socket, self.id, target)?;
        }
        action(&self.socket, json!({ "FocusWindow": { "id": self.id } }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;
    use std::thread;

    fn workspace(id: u64, output: &str, active: bool, focused: bool) -> Workspace {
        Workspace {
            id,
            output: Some(output.into()),
            is_active: active,
            is_focused: focused,
            active_window_id: None,
        }
    }

    struct MockNiri {
        _dir: tempfile::TempDir,
        socket: PathBuf,
        handle: Option<thread::JoinHandle<Vec<Value>>>,
    }

    impl MockNiri {
        fn start(responses: Vec<Value>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let socket = dir.path().join("niri.sock");
            let listener = UnixListener::bind(&socket).unwrap();
            let handle = thread::spawn(move || {
                let mut requests = Vec::new();
                for response in responses {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut line = String::new();
                    BufReader::new(stream.try_clone().unwrap())
                        .read_line(&mut line)
                        .unwrap();
                    let request: Value = serde_json::from_str(&line).unwrap();
                    requests.push(request);
                    serde_json::to_writer(&mut stream, &response).unwrap();
                    stream.write_all(b"\n").unwrap();
                    stream.flush().unwrap();
                }
                requests
            });
            Self {
                _dir: dir,
                socket,
                handle: Some(handle),
            }
        }

        fn finish(mut self) -> Vec<Value> {
            self.handle.take().unwrap().join().unwrap()
        }
    }

    fn player_windows_reply(windows: &[(u64, Option<u64>)]) -> Value {
        let pid = std::process::id();
        let windows = windows
            .iter()
            .map(|(id, workspace_id)| {
                json!({
                    "id": id,
                    "pid": pid,
                    "app_id": APP_ID,
                    "workspace_id": workspace_id,
                })
            })
            .collect::<Vec<_>>();
        json!({ "Ok": { "Windows": windows } })
    }

    fn workspaces_reply() -> Value {
        json!({
            "Ok": {
                "Workspaces": [
                    {
                        "id": 1,
                        "output": "DP-1",
                        "is_active": true,
                        "is_focused": true,
                        "active_window_id": 10
                    },
                    {
                        "id": 2,
                        "output": "DP-1",
                        "is_active": false,
                        "is_focused": false,
                        "active_window_id": null
                    },
                    {
                        "id": 3,
                        "output": "HDMI-A-1",
                        "is_active": true,
                        "is_focused": false,
                        "active_window_id": null
                    }
                ]
            }
        })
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

    #[test]
    fn hide_returns_parked_window_when_follow_up_query_lags() {
        let mock = MockNiri::start(vec![
            player_windows_reply(&[(10, Some(1))]),
            workspaces_reply(),
            json!({ "Ok": "Handled" }),
            player_windows_reply(&[(10, Some(1))]),
        ]);
        let parked = ParkedWindow::hide(mock.socket.clone())
            .expect("a successful move must still return the parked window");
        assert_eq!(parked.id, 10);
        assert_eq!(parked.origin, 1);
        assert_eq!(parked.output, "DP-1");

        let requests = mock.finish();
        assert_eq!(requests.len(), 4);
        assert_eq!(requests[0], json!("Windows"));
        assert_eq!(requests[1], json!("Workspaces"));
        assert_eq!(
            requests[2],
            json!({
                "Action": {
                    "MoveWindowToWorkspace": {
                        "window_id": 10,
                        "reference": { "Id": 2 },
                        "focus": false
                    }
                }
            })
        );
        assert_eq!(requests[3], json!("Windows"));
    }

    #[test]
    fn hide_fails_when_move_action_is_rejected() {
        let mock = MockNiri::start(vec![
            player_windows_reply(&[(10, Some(1))]),
            workspaces_reply(),
            json!({ "Err": "workspace unavailable" }),
        ]);
        assert!(ParkedWindow::hide(mock.socket.clone()).is_err());
        let requests = mock.finish();
        assert_eq!(requests.len(), 3);
    }

    fn parked_window(socket: PathBuf, origin: u64, output: &str) -> ParkedWindow {
        ParkedWindow {
            socket,
            id: 10,
            origin,
            output: output.into(),
        }
    }

    #[test]
    fn show_moves_window_to_origin_and_focuses_it() {
        let mock = MockNiri::start(vec![
            player_windows_reply(&[(10, Some(2))]),
            workspaces_reply(),
            json!({ "Ok": "Handled" }),
            json!({ "Ok": "Handled" }),
        ]);
        let parked = parked_window(mock.socket.clone(), 1, "DP-1");

        parked
            .show()
            .expect("restoring to the original workspace must succeed");

        assert_eq!(parked.id, 10);
        assert_eq!(parked.origin, 1);
        assert_eq!(parked.output, "DP-1");
        let requests = mock.finish();
        assert_eq!(
            requests,
            vec![
                json!("Windows"),
                json!("Workspaces"),
                json!({
                    "Action": {
                        "MoveWindowToWorkspace": {
                            "window_id": 10,
                            "reference": { "Id": 1 },
                            "focus": false
                        }
                    }
                }),
                json!({ "Action": { "FocusWindow": { "id": 10 } } }),
            ]
        );
    }

    #[test]
    fn show_falls_back_to_active_workspace_when_origin_is_gone() {
        let mock = MockNiri::start(vec![
            player_windows_reply(&[(10, Some(2))]),
            workspaces_reply(),
            json!({ "Ok": "Handled" }),
            json!({ "Ok": "Handled" }),
        ]);
        let parked = parked_window(mock.socket.clone(), 9, "DP-1");

        parked
            .show()
            .expect("restoring to the fallback workspace must succeed");

        let requests = mock.finish();
        assert_eq!(
            requests,
            vec![
                json!("Windows"),
                json!("Workspaces"),
                json!({
                    "Action": {
                        "MoveWindowToWorkspace": {
                            "window_id": 10,
                            "reference": { "Id": 1 },
                            "focus": false
                        }
                    }
                }),
                json!({ "Action": { "FocusWindow": { "id": 10 } } }),
            ]
        );
    }

    #[test]
    fn show_fails_and_skips_focus_when_move_is_rejected() {
        let mock = MockNiri::start(vec![
            player_windows_reply(&[(10, Some(2))]),
            workspaces_reply(),
            json!({ "Err": "workspace unavailable" }),
        ]);
        let parked = parked_window(mock.socket.clone(), 1, "DP-1");

        let err = parked
            .show()
            .expect_err("a rejected move must fail the restore");
        assert!(
            err.to_string().contains("workspace unavailable"),
            "unexpected error: {err}"
        );
        let requests = mock.finish();
        assert_eq!(requests.len(), 3);
        assert_eq!(
            requests[2],
            json!({
                "Action": {
                    "MoveWindowToWorkspace": {
                        "window_id": 10,
                        "reference": { "Id": 1 },
                        "focus": false
                    }
                }
            })
        );
    }

    #[test]
    fn show_fails_when_workspaces_query_is_rejected() {
        let mock = MockNiri::start(vec![
            player_windows_reply(&[(10, Some(2))]),
            json!({ "Err": "workspaces unavailable" }),
        ]);
        let parked = parked_window(mock.socket.clone(), 1, "DP-1");

        let err = parked
            .show()
            .expect_err("a workspaces query failure must fail the restore");
        assert!(
            err.to_string().contains("workspaces unavailable"),
            "unexpected error: {err}"
        );
        let requests = mock.finish();
        assert_eq!(requests, vec![json!("Windows"), json!("Workspaces")]);
    }
}
