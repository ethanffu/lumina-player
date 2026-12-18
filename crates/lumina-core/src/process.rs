//! Bounded subprocess pipe readers and process-tree termination helpers.

use std::collections::VecDeque;
use std::io::Read;
use std::process::{Child, Command};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::Duration;

/// Maximum bytes retained from a stderr stream (kept from the tail).
pub(crate) const STDERR_CAPTURE_LIMIT: usize = 1024 * 1024;
/// Time allowed for reader threads to finish after the child exits normally.
pub(crate) const PIPE_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
/// Time allowed for reader threads to finish after killing the child tree.
pub(crate) const PIPE_KILLED_DRAIN_TIMEOUT: Duration = Duration::from_millis(500);

pub(crate) struct BoundedPipe {
    receiver: Receiver<Vec<u8>>,
    handle: JoinHandle<()>,
}

impl BoundedPipe {
    /// Wait up to `timeout` for the reader to finish and return its buffer.
    pub(crate) fn finish(self, timeout: Duration) -> Vec<u8> {
        match self.receiver.recv_timeout(timeout) {
            Ok(bytes) => {
                let _ = self.handle.join();
                bytes
            }
            Err(_) => {
                // The reader is blocked on a pipe that will never close; detach
                // instead of hanging the caller forever.
                drop(self.handle);
                Vec::new()
            }
        }
    }
}

/// Drain `pipe` on a background thread, keeping at most `limit` bytes.
///
/// When `keep_tail` is true the most recent `limit` bytes are retained (for
/// stderr summaries); otherwise the first `limit` bytes are retained.
pub(crate) fn spawn_bounded_reader<R>(mut pipe: R, limit: usize, keep_tail: bool) -> BoundedPipe
where
    R: Read + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut tail = VecDeque::new();
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if limit == 0 {
                        continue;
                    }
                    if keep_tail {
                        tail.extend(&chunk[..n]);
                        if tail.len() > limit {
                            let excess = tail.len() - limit;
                            tail.drain(..excess);
                        }
                    } else if buffer.len() < limit {
                        let take = n.min(limit - buffer.len());
                        buffer.extend_from_slice(&chunk[..take]);
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let result = if keep_tail {
            tail.into_iter().collect()
        } else {
            buffer
        };
        let _ = tx.send(result);
    });
    BoundedPipe {
        receiver: rx,
        handle,
    }
}

/// Place the child in its own process group on Unix so descendants can be
/// terminated together with it.
///
/// On Windows this is a no-op at spawn time: `std::process::Command` provides
/// no post-spawn hook to assign the process to a Job Object before it can
/// spawn descendants. [`kill_process_tree`] therefore performs Windows
/// Job Object assignment and process-tree enumeration at termination time.
pub(crate) fn isolate_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = command;
    }
}

/// Kill the child and its process group (on Unix) or process tree (on Windows)
/// and reap it.
///
/// On Windows the child and all discovered descendants are assigned to an
/// unnamed Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and
/// terminated with `TerminateJobObject`, with direct `TerminateProcess` and
/// `Child::kill` fallbacks. Because assignment happens at kill time rather
/// than immediately after spawn, the process tree is discovered from a
/// Toolhelp snapshot; descendants spawned after an ancestor is assigned
/// inherit the job automatically, but a descendant that detaches before the
/// snapshot can still escape (a spawn-time helper returning a job handle would
/// remove that race but requires changing this contract and its call sites).
pub(crate) fn kill_process_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        if let Ok(pid) = i32::try_from(child.id()) {
            // SAFETY: the child was spawned with `process_group(0)`, so its
            // process group id equals its pid. A negative pid targets the group.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
    #[cfg(windows)]
    {
        windows::terminate_job_tree(child);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Add process ids from `snapshot` whose parent is already in `seen` to `seen`
/// and return the newly discovered pids.
#[cfg(any(windows, test))]
fn collect_new_descendants(
    snapshot: &[(u32, u32)],
    seen: &mut std::collections::HashSet<u32>,
) -> Vec<u32> {
    let mut added = Vec::new();
    loop {
        let mut progressed = false;
        for &(pid, parent) in snapshot {
            if pid != parent && seen.contains(&parent) && seen.insert(pid) {
                added.push(pid);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    added
}

#[cfg(windows)]
mod windows {
    use std::mem::size_of;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE, TerminateProcess,
    };

    struct OwnedHandle(HANDLE);

    impl OwnedHandle {
        fn new(handle: HANDLE) -> Option<Self> {
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                None
            } else {
                Some(Self(handle))
            }
        }
    }

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            // SAFETY: OwnedHandle only wraps valid Win32 handles and closes
            // each one exactly once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    fn create_kill_on_close_job() -> Option<OwnedHandle> {
        // SAFETY: null attributes/name request an unnamed job with default
        // security; the returned handle is wrapped in OwnedHandle.
        let job =
            OwnedHandle::new(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) })?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` is an initialized structure of the exact size passed
        // for JobObjectExtendedLimitInformation.
        let configured = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const core::ffi::c_void,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        (configured != 0).then_some(job)
    }

    fn snapshot_processes() -> Vec<(u32, u32)> {
        // SAFETY: TH32CS_SNAPPROCESS with pid 0 snapshots all processes; an
        // invalid handle is rejected by OwnedHandle.
        let Some(snapshot) =
            OwnedHandle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })
        else {
            return Vec::new();
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..PROCESSENTRY32W::default()
        };
        let mut processes = Vec::new();
        // SAFETY: snapshot is live and entry is a valid PROCESSENTRY32W with
        // dwSize initialized.
        if unsafe { Process32FirstW(snapshot.0, &mut entry) } == 0 {
            return processes;
        }
        loop {
            processes.push((entry.th32ProcessID, entry.th32ParentProcessID));
            // SAFETY: snapshot is live and entry was initialized above.
            if unsafe { Process32NextW(snapshot.0, &mut entry) } == 0 {
                break;
            }
        }
        processes
    }

    pub(super) fn terminate_job_tree(child: &Child) {
        let Some(job) = create_kill_on_close_job() else {
            return;
        };
        // Assign the direct child first so descendants it spawns from now on
        // inherit the job automatically.
        // SAFETY: `child` is alive for this borrow and its process handle is
        // valid; `job` owns a valid job handle.
        let _ = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) };

        let mut seen = std::collections::HashSet::new();
        seen.insert(child.id());

        // Descendants that already existed when the child was assigned are not
        // in the job; discover and assign them. Repeat until a snapshot yields
        // no new pids because newly spawned children of assigned processes
        // enter the job automatically.
        for _ in 0..16 {
            let snapshot = snapshot_processes();
            let new_pids = super::collect_new_descendants(&snapshot, &mut seen);
            if new_pids.is_empty() {
                break;
            }
            for pid in new_pids {
                // SAFETY: requests only the rights needed to assign/terminate;
                // failure returns null and is skipped.
                let Some(process) = OwnedHandle::new(unsafe {
                    OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid)
                }) else {
                    continue;
                };
                // SAFETY: both handles are valid. If assigning fails (for
                // example an incompatible nested job), terminate the process
                // directly as a fallback.
                let assigned = unsafe { AssignProcessToJobObject(job.0, process.0) } != 0;
                if !assigned {
                    // SAFETY: `process` was opened with PROCESS_TERMINATE.
                    unsafe {
                        TerminateProcess(process.0, 1);
                    }
                }
            }
        }
        // SAFETY: `job` owns a valid job handle; terminates all assigned
        // processes. Dropping `job` afterwards also triggers
        // KILL_ON_JOB_CLOSE for any stragglers.
        unsafe {
            TerminateJobObject(job.0, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor, Read};
    use std::sync::mpsc;
    use std::time::Duration;

    #[cfg(any(windows, test))]
    use super::collect_new_descendants;
    #[cfg(windows)]
    use super::kill_process_tree;
    use super::spawn_bounded_reader;
    #[cfg(unix)]
    use super::{isolate_process_group, kill_process_tree};

    fn read_bounded(data: &[u8], limit: usize, keep_tail: bool) -> Vec<u8> {
        spawn_bounded_reader(Cursor::new(data.to_vec()), limit, keep_tail)
            .finish(Duration::from_secs(10))
    }

    #[test]
    fn bounded_reader_keeps_head_or_tail_at_exact_limit() {
        let data = b"0123456789";

        assert_eq!(read_bounded(data, data.len(), false), data.as_slice());
        assert_eq!(read_bounded(data, data.len(), true), data.as_slice());
        assert_eq!(read_bounded(data, 4, false), b"0123".as_slice());
        assert_eq!(read_bounded(data, 4, true), b"6789".as_slice());
        assert_eq!(read_bounded(data, 0, false), b"".as_slice());
        assert_eq!(read_bounded(data, 0, true), b"".as_slice());
    }

    #[test]
    fn bounded_reader_truncates_across_chunk_boundary() {
        let data: Vec<u8> = (0..(8192 + 16)).map(|i| (i % 251) as u8).collect();
        let limit = 8190;

        assert_eq!(read_bounded(&data, limit, false).as_slice(), &data[..limit]);
        assert_eq!(
            read_bounded(&data, limit, true).as_slice(),
            &data[data.len() - limit..]
        );
    }

    #[derive(Debug, PartialEq, Eq)]
    enum ReadOutcome {
        Released,
        TimedOut,
    }

    struct BlockingReader {
        release: mpsc::Receiver<()>,
        outcome: mpsc::Sender<ReadOutcome>,
        done: Option<mpsc::Sender<()>>,
    }

    impl Read for BlockingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            let outcome = match self.release.recv_timeout(Duration::from_secs(5)) {
                Ok(()) => ReadOutcome::Released,
                Err(mpsc::RecvTimeoutError::Timeout)
                | Err(mpsc::RecvTimeoutError::Disconnected) => ReadOutcome::TimedOut,
            };
            let _ = self.outcome.send(outcome);
            Ok(0)
        }
    }

    impl Drop for BlockingReader {
        fn drop(&mut self) {
            if let Some(done) = self.done.take() {
                let _ = done.send(());
            }
        }
    }

    #[test]
    fn bounded_pipe_finish_times_out_and_detaches() {
        let (release_tx, release_rx) = mpsc::channel();
        let (outcome_tx, outcome_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let reader = BlockingReader {
            release: release_rx,
            outcome: outcome_tx,
            done: Some(done_tx),
        };
        let pipe = spawn_bounded_reader(reader, 8, false);

        assert!(pipe.finish(Duration::ZERO).is_empty());

        let release_result = release_tx.send(());
        let outcome = outcome_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("reader reports outcome after release");
        done_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("detached reader exits after release");
        assert_eq!(outcome, ReadOutcome::Released);
        release_result.expect("reader accepted release");
    }

    #[cfg(unix)]
    #[test]
    fn isolate_process_group_sets_child_process_group() {
        use std::process::{Command, Stdio};

        let mut command = Command::new("sh");
        command
            .args(["-c", "exec cat >/dev/null"])
            .stdin(Stdio::piped());
        isolate_process_group(&mut command);
        let mut child = command.spawn().expect("spawn isolated child");
        let pid = i32::try_from(child.id()).expect("child pid fits i32");

        // SAFETY: getpgid only reads metadata for the live child pid.
        let pgid = unsafe { libc::getpgid(pid) };
        kill_process_tree(&mut child);

        assert_eq!(pgid, pid);
    }

    #[cfg(unix)]
    #[test]
    fn kill_process_tree_terminates_child_and_descendants() {
        use std::io::{BufRead, BufReader};
        use std::os::unix::process::ExitStatusExt;
        use std::process::{Command, Stdio};

        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 60 & echo $!; wait"])
            .stdout(Stdio::piped());
        isolate_process_group(&mut command);
        let mut child = command.spawn().expect("spawn process tree");
        let child_pid = i32::try_from(child.id()).expect("child pid fits i32");
        let stdout = child.stdout.take().expect("piped stdout");
        let mut reader = BufReader::new(stdout);

        let mut line = String::new();
        reader
            .read_line(&mut line)
            .expect("read descendant pid from child");
        let descendant_pid: i32 = line.trim().parse().expect("descendant pid");
        // SAFETY: getpgid only reads metadata for the live descendant pid.
        let descendant_pgid = unsafe { libc::getpgid(descendant_pid) };

        kill_process_tree(&mut child);
        let status = child
            .try_wait()
            .expect("query reaped child")
            .expect("child was reaped");

        assert_eq!(descendant_pgid, child_pid);
        assert_eq!(status.signal(), Some(libc::SIGKILL));

        let (tx, rx) = mpsc::channel();
        let reader_thread = std::thread::spawn(move || {
            let mut rest = Vec::new();
            let result = reader.read_to_end(&mut rest);
            let _ = tx.send(result.map(|_| rest));
        });
        let rest = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("descendant kept stdout open after kill")
            .expect("read remaining stdout");
        assert!(rest.is_empty(), "unexpected trailing output: {rest:?}");
        reader_thread.join().expect("reader thread");
    }

    #[test]
    fn windows_descendant_collection_walks_process_tree() {
        let mut seen = std::collections::HashSet::from([10]);
        let snapshot = vec![(10, 1), (11, 10), (12, 11), (13, 1), (10, 10)];
        let added = collect_new_descendants(&snapshot, &mut seen);
        assert_eq!(added, vec![11, 12]);
        assert!(seen.contains(&11));
        assert!(seen.contains(&12));
        assert!(!seen.contains(&13));

        // A process discovered on a later snapshot (for example a descendant
        // spawned while the first pass was running) is still found.
        let next_snapshot = vec![(11, 10), (14, 12), (15, 14)];
        let added = collect_new_descendants(&next_snapshot, &mut seen);
        assert_eq!(added, vec![14, 15]);
    }

    #[cfg(windows)]
    #[test]
    fn kill_process_tree_terminates_child_on_windows() {
        use std::process::{Command, Stdio};

        let mut command = Command::new("cmd.exe");
        command
            .args(["/C", "ping -n 60 127.0.0.1 > NUL"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command.spawn().expect("spawn child");
        kill_process_tree(&mut child);
        assert!(!child.wait().expect("reap child").success());
    }
}
