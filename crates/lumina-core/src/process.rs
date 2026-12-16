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

/// Kill the child and its process group (on Unix) and reap it.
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
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor, Read};
    use std::sync::mpsc;
    use std::time::Duration;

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
}
