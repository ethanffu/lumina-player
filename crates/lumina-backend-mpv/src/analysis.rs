//! Decoupled PCM analysis worker for the real-time audio visualizer.
//!
//! A dedicated, muted auxiliary libmpv instance decodes the current audio-only
//! source to raw 48 kHz stereo s16 PCM through a small FIFO. The FIFO is
//! drained at playback pace by this worker, and its kernel back-pressure paces
//! the auxiliary decoder; the main playback audio output is never touched or
//! blocked. If FIFO creation, libmpv initialization or decoding fails the
//! worker simply idles and the [`AudioAnalysisExchange`] stays inactive.
//!
//! Unix targets use a POSIX FIFO (`mkfifo`). Windows targets use a byte-mode
//! named pipe (`\\.\pipe\lumina-vis-...`) with the same pacing and command
//! surface, exposed through [`crate::engine::PcmAnalysisHook`]. Remaining
//! targets keep the inert no-op `AnalysisControl`. Windows named-pipe runtime
//! behavior is compile-checked in CI but verified only on a Windows host.

#[cfg(any(target_os = "windows", test))]
fn windows_pipe_name(pid: u32, unique: u64) -> String {
    format!(r"\\.\pipe\lumina-vis-{pid}-{unique}")
}

#[cfg(any(unix, windows))]
mod imp {
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use crossbeam_channel::{Receiver, Sender, unbounded};
    use libmpv2::Mpv;
    use lumina_core::{AudioAnalysisExchange, AudioAnalyzer};

    const SAMPLE_RATE: u32 = 48_000;
    const CHANNELS: usize = 2;
    const BYTES_PER_FRAME: usize = CHANNELS * 2;
    const TICK: Duration = Duration::from_millis(16);
    const MAX_CREDIT_FRAMES: f32 = SAMPLE_RATE as f32 / 4.0;
    const MAX_READ_BYTES: usize = 16 * 1024;

    #[cfg(unix)]
    use unix_fifo as fifo_impl;
    #[cfg(windows)]
    use windows_fifo as fifo_impl;

    use fifo_impl::Fifo;

    pub(crate) enum AnalysisCommand {
        Load {
            path: String,
            start_secs: f64,
            paused: bool,
        },
        SetPaused(bool),
        SeekAbsolute(f64),
        SeekRelative(f64),
        SetSpeed(f64),
        Stop,
        Shutdown,
    }

    /// Handle used by the engine thread to steer the auxiliary analyzer.
    ///
    /// The inherent methods below mirror [`crate::engine::PcmAnalysisHook`],
    /// which is implemented for this type in `engine/hooks.rs`; both the Unix
    /// FIFO worker and the Windows named-pipe worker share this control
    /// surface.
    pub(crate) struct AnalysisControl {
        tx: Sender<AnalysisCommand>,
        thread: Option<JoinHandle<()>>,
    }

    impl AnalysisControl {
        pub(crate) fn spawn(exchange: AudioAnalysisExchange) -> Self {
            let (tx, rx) = unbounded();
            let thread = thread::Builder::new()
                .name("lumina-vis".to_string())
                .spawn(move || worker_loop(rx, exchange))
                .ok();
            Self { tx, thread }
        }

        #[cfg(test)]
        pub(crate) fn recording() -> (Self, Receiver<AnalysisCommand>) {
            let (tx, rx) = unbounded();
            (Self { tx, thread: None }, rx)
        }

        pub(crate) fn load(&self, path: &str, start_secs: f64, paused: bool) {
            let _ = self.tx.send(AnalysisCommand::Load {
                path: path.to_string(),
                start_secs: if start_secs.is_finite() {
                    start_secs.max(0.0)
                } else {
                    0.0
                },
                paused,
            });
        }

        pub(crate) fn set_paused(&self, paused: bool) {
            let _ = self.tx.send(AnalysisCommand::SetPaused(paused));
        }

        pub(crate) fn seek_absolute(&self, seconds: f64) {
            if seconds.is_finite() {
                let _ = self
                    .tx
                    .send(AnalysisCommand::SeekAbsolute(seconds.max(0.0)));
            }
        }

        pub(crate) fn seek_relative(&self, delta: f64) {
            if delta.is_finite() {
                let _ = self.tx.send(AnalysisCommand::SeekRelative(delta));
            }
        }

        pub(crate) fn set_speed(&self, speed: f64) {
            if speed.is_finite() && speed > 0.0 {
                let _ = self.tx.send(AnalysisCommand::SetSpeed(speed));
            }
        }

        pub(crate) fn stop(&self) {
            let _ = self.tx.send(AnalysisCommand::Stop);
        }
    }

    impl Drop for AnalysisControl {
        fn drop(&mut self) {
            let _ = self.tx.send(AnalysisCommand::Shutdown);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    struct AnalyzerSession {
        // `mpv` must be destroyed while the pipe reader is still open; the
        // explicit Drop impl below uses `Fifo::with_drain` to do so.
        mpv: Option<Mpv>,
        fifo: Option<Fifo>,
        loaded: bool,
        playing: bool,
        speed: f64,
        analyzer: AudioAnalyzer,
        pending: Vec<u8>,
        credit_frames: f32,
        last_tick: Instant,
    }

    impl Drop for AnalyzerSession {
        fn drop(&mut self) {
            if let Some(mpv) = self.mpv.take() {
                if let Some(fifo) = &self.fifo {
                    fifo.with_drain(|| drop(mpv));
                } else {
                    drop(mpv);
                }
            }
        }
    }

    impl AnalyzerSession {
        fn new() -> Self {
            Self {
                mpv: None,
                fifo: None,
                loaded: false,
                playing: false,
                speed: 1.0,
                analyzer: AudioAnalyzer::new(SAMPLE_RATE),
                pending: Vec::new(),
                credit_frames: 0.0,
                last_tick: Instant::now(),
            }
        }

        fn ensure_backend(&mut self) -> bool {
            if self.mpv.is_some() {
                return true;
            }
            let fifo = match Fifo::create() {
                Ok(fifo) => fifo,
                Err(err) => {
                    tracing::debug!(%err, "audio visualizer FIFO unavailable; idling");
                    return false;
                }
            };
            let api_file = fifo.path_string();
            let mpv = Mpv::with_initializer(|init| {
                let options: [(&str, String); 17] = [
                    ("config", "no".to_string()),
                    ("vo", "null".to_string()),
                    ("vid", "no".to_string()),
                    ("ao", "pcm".to_string()),
                    ("ao-pcm-file", api_file.clone()),
                    ("ao-pcm-waveheader", "no".to_string()),
                    ("audio-format", "s16".to_string()),
                    ("audio-samplerate", SAMPLE_RATE.to_string()),
                    ("audio-channels", "stereo".to_string()),
                    ("audio-display", "no".to_string()),
                    ("audio-pitch-correction", "no".to_string()),
                    ("cache", "no".to_string()),
                    ("demuxer-readahead-secs", "0".to_string()),
                    ("idle", "yes".to_string()),
                    ("pause", "yes".to_string()),
                    ("terminal", "no".to_string()),
                    ("msg-level", "all=no".to_string()),
                ];
                for (name, value) in &options {
                    let _ = init.set_option(name, value.as_str());
                }
                Ok(())
            });
            match mpv {
                Ok(mpv) => {
                    self.fifo = Some(fifo);
                    self.mpv = Some(mpv);
                    true
                }
                Err(err) => {
                    tracing::debug!(%err, "audio visualizer decoder unavailable; idling");
                    false
                }
            }
        }

        fn reset_analysis(&mut self, exchange: &AudioAnalysisExchange) {
            self.analyzer.reset();
            self.pending.clear();
            self.credit_frames = 0.0;
            self.last_tick = Instant::now();
            exchange.reset();
        }

        fn drain_fifo(&mut self) {
            if let Some(fifo) = &self.fifo {
                fifo.drain();
            }
            self.pending.clear();
        }

        fn run_aux_command(&self, command: impl FnOnce(&Mpv)) {
            let Some(mpv) = &self.mpv else {
                return;
            };
            if let Some(fifo) = &self.fifo {
                fifo.with_drain(|| command(mpv));
            } else {
                command(mpv);
            }
        }

        fn stop(&mut self, exchange: &AudioAnalysisExchange) {
            self.run_aux_command(|mpv| {
                let _ = mpv.command("stop", &[]);
            });
            self.loaded = false;
            self.playing = false;
            self.drain_fifo();
            self.reset_analysis(exchange);
        }

        fn handle_command(&mut self, command: AnalysisCommand, exchange: &AudioAnalysisExchange) {
            match command {
                AnalysisCommand::Load {
                    path,
                    start_secs,
                    paused,
                } => {
                    self.stop(exchange);
                    if !self.ensure_backend() {
                        return;
                    }
                    // On Windows this re-arms the named-pipe listener before
                    // libmpv opens `ao-pcm-file` for the new source. Unix uses
                    // a persistent O_RDWR FIFO descriptor and does nothing.
                    if let Some(fifo) = &self.fifo {
                        fifo.prepare_for_load();
                    }
                    let start_arg = (start_secs > 0.05).then(|| format!("start=+{start_secs:.3}"));
                    let mut load_failed = false;
                    self.run_aux_command(|mpv| {
                        let result =
                            crate::loadfile_replace(mpv, path.as_str(), start_arg.as_deref());
                        if let Err(err) = result {
                            tracing::debug!(%err, "audio visualizer load failed");
                            load_failed = true;
                            return;
                        }
                        let _ = mpv.set_property("pause", paused);
                        let _ = mpv.set_property("speed", self.speed);
                    });
                    if load_failed {
                        return;
                    }
                    self.loaded = true;
                    self.playing = !paused;
                    self.reset_analysis(exchange);
                }
                AnalysisCommand::SetPaused(paused) => {
                    if !self.loaded {
                        return;
                    }
                    self.run_aux_command(|mpv| {
                        let _ = mpv.set_property("pause", paused);
                    });
                    let desired_playing = !paused;
                    if self.playing == desired_playing {
                        return;
                    }
                    if paused {
                        self.playing = false;
                        // Freeze the spectrum; no further frames are published.
                        self.drain_fifo();
                        self.reset_analysis(exchange);
                    } else {
                        self.playing = true;
                        self.last_tick = Instant::now();
                        self.credit_frames = 0.0;
                    }
                }
                AnalysisCommand::SeekAbsolute(seconds) => {
                    if !self.loaded {
                        return;
                    }
                    let target = format!("{seconds:.3}");
                    self.run_aux_command(|mpv| {
                        let _ = mpv.command("seek", &[&target, "absolute+exact"]);
                    });
                    self.drain_fifo();
                    self.reset_analysis(exchange);
                }
                AnalysisCommand::SeekRelative(delta) => {
                    if !self.loaded {
                        return;
                    }
                    let delta = format!("{delta:.3}");
                    self.run_aux_command(|mpv| {
                        let _ = mpv.command("seek", &[&delta, "relative"]);
                    });
                    self.drain_fifo();
                    self.reset_analysis(exchange);
                }
                AnalysisCommand::SetSpeed(speed) => {
                    self.speed = speed.clamp(0.25, 4.0);
                    let speed = self.speed;
                    self.run_aux_command(|mpv| {
                        let _ = mpv.set_property("speed", speed);
                    });
                    self.last_tick = Instant::now();
                }
                AnalysisCommand::Stop => self.stop(exchange),
                AnalysisCommand::Shutdown => {
                    self.stop(exchange);
                }
            }
        }

        fn tick(&mut self, exchange: &AudioAnalysisExchange) {
            if !self.loaded || !self.playing {
                return;
            }
            let Some(fifo) = &self.fifo else {
                return;
            };
            let now = Instant::now();
            let elapsed = now
                .duration_since(self.last_tick)
                .as_secs_f32()
                .clamp(0.0, 0.1);
            self.last_tick = now;
            self.credit_frames = advance_credit_frames(self.credit_frames, elapsed);
            let available_frames = self.credit_frames.floor().max(0.0) as usize;
            if available_frames == 0 {
                return;
            }
            let budget = (available_frames * BYTES_PER_FRAME).min(MAX_READ_BYTES);
            let read = fifo.read_available(budget, &mut self.pending);
            if read > 0 {
                self.credit_frames =
                    (self.credit_frames - (read as f32 / BYTES_PER_FRAME as f32)).max(0.0);
            }
            let complete = self.pending.len() / BYTES_PER_FRAME * BYTES_PER_FRAME;
            if complete == 0 {
                return;
            }
            let frame =
                self.analyzer
                    .process_s16le_bytes(&self.pending[..complete], CHANNELS, SAMPLE_RATE);
            self.pending.drain(..complete);
            exchange.publish_frame(frame);
        }
    }

    /// Advance the output-frame read credit by one tick. The auxiliary mpv
    /// decoder always emits 48 kHz PCM in wall-clock time, even when its
    /// `speed` property is not 1.0, so playback speed must not be applied here.
    fn advance_credit_frames(credit_frames: f32, elapsed_secs: f32) -> f32 {
        (credit_frames + elapsed_secs * SAMPLE_RATE as f32).min(MAX_CREDIT_FRAMES)
    }

    fn worker_loop(rx: Receiver<AnalysisCommand>, exchange: AudioAnalysisExchange) {
        let mut session = AnalyzerSession::new();
        loop {
            if session.loaded && session.playing {
                match rx.recv_timeout(TICK) {
                    Ok(AnalysisCommand::Shutdown) => {
                        session.handle_command(AnalysisCommand::Shutdown, &exchange);
                        break;
                    }
                    Ok(command) => {
                        session.handle_command(command, &exchange);
                        while let Ok(command) = rx.try_recv() {
                            match command {
                                AnalysisCommand::Shutdown => {
                                    session.handle_command(command, &exchange);
                                    return;
                                }
                                command => session.handle_command(command, &exchange),
                            }
                        }
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                        session.stop(&exchange);
                        break;
                    }
                }
                session.tick(&exchange);
            } else {
                // Paused / stopped / idle: block without polling.
                match rx.recv() {
                    Ok(AnalysisCommand::Shutdown) => {
                        session.handle_command(AnalysisCommand::Shutdown, &exchange);
                        break;
                    }
                    Ok(command) => {
                        session.handle_command(command, &exchange);
                        while let Ok(command) = rx.try_recv() {
                            match command {
                                AnalysisCommand::Shutdown => {
                                    session.handle_command(command, &exchange);
                                    return;
                                }
                                command => session.handle_command(command, &exchange),
                            }
                        }
                    }
                    Err(_) => {
                        session.stop(&exchange);
                        break;
                    }
                }
            }
        }
    }

    /// Unix FIFO transport: a named pipe created with `mkfifo` and held open
    /// `O_RDWR | O_NONBLOCK` so libmpv can reopen it across loads without the
    /// reader observing EOF, while reads drain only at playback pace.
    #[cfg(unix)]
    mod unix_fifo {
        use std::ffi::CString;
        use std::path::PathBuf;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        use std::thread::{self, JoinHandle};
        use std::time::Duration;

        const PIPE_SIZE: i32 = 4096;

        static FIFO_COUNTER: AtomicU64 = AtomicU64::new(0);

        pub(super) struct Fifo {
            path: PathBuf,
            fd: i32,
        }

        impl Fifo {
            pub(super) fn create() -> Result<Self, String> {
                let unique = FIFO_COUNTER.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir()
                    .join(format!("lumina-vis-{}-{unique}.fifo", std::process::id()));
                let _ = std::fs::remove_file(&path);
                let c_path = CString::new(path.to_string_lossy().as_bytes())
                    .map_err(|_| "FIFO path contains NUL".to_string())?;
                // SAFETY: valid NUL-terminated path string.
                let result = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
                if result != 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                // O_RDWR keeps a writer reference so the helper mpv never blocks on
                // open and reads become EAGAIN instead of EOF. O_CLOEXEC prevents
                // the descriptor leaking into child processes.
                // SAFETY: valid path string and flags.
                let fd = unsafe {
                    libc::open(
                        c_path.as_ptr(),
                        libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC,
                    )
                };
                if fd < 0 {
                    let err = std::io::Error::last_os_error().to_string();
                    let _ = std::fs::remove_file(&path);
                    return Err(err);
                }
                #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
                {
                    // Small pipe buffer keeps visualizer latency low (~21 ms).
                    // SAFETY: valid fd and F_SETPIPE_SZ accepts an int.
                    unsafe {
                        libc::fcntl(fd, libc::F_SETPIPE_SZ, PIPE_SIZE);
                    }
                }
                Ok(Self { path, fd })
            }

            pub(super) fn path_string(&self) -> String {
                self.path.to_string_lossy().into_owned()
            }

            pub(super) fn prepare_for_load(&self) {}

            pub(super) fn read_available(&self, budget: usize, out: &mut Vec<u8>) -> usize {
                if budget == 0 {
                    return 0;
                }
                let mut read_total = 0usize;
                let mut scratch = [0u8; 4096];
                while read_total < budget {
                    let want = (budget - read_total).min(scratch.len());
                    // SAFETY: valid fd, buffer pointer and length.
                    let n = unsafe {
                        libc::read(self.fd, scratch.as_mut_ptr().cast::<libc::c_void>(), want)
                    };
                    if n > 0 {
                        let n = n as usize;
                        out.extend_from_slice(&scratch[..n]);
                        read_total += n;
                    } else {
                        // EOF, EAGAIN (aux decoder has not produced data yet) or
                        // EINTR: stop this non-blocking read for the current tick.
                        break;
                    }
                }
                read_total
            }

            pub(super) fn drain(&self) {
                let mut scratch = [0u8; 4096];
                loop {
                    // SAFETY: valid fd, buffer pointer and length.
                    let n = unsafe {
                        libc::read(
                            self.fd,
                            scratch.as_mut_ptr().cast::<libc::c_void>(),
                            scratch.len(),
                        )
                    };
                    if n <= 0 {
                        break;
                    }
                }
            }

            /// Run a synchronous auxiliary libmpv command while a helper thread
            /// continuously drains the FIFO. The auxiliary decoder may be blocked
            /// writing to a full FIFO; draining lets its core process the command
            /// instead of deadlocking. Any buffered audio is discarded afterwards
            /// by the caller as part of the control transition.
            pub(super) fn with_drain<R>(&self, command: impl FnOnce() -> R) -> R {
                struct DrainGuard {
                    stop: Arc<AtomicBool>,
                    handle: Option<JoinHandle<()>>,
                }

                impl Drop for DrainGuard {
                    fn drop(&mut self) {
                        self.stop.store(true, Ordering::Relaxed);
                        if let Some(handle) = self.handle.take() {
                            let _ = handle.join();
                        }
                    }
                }

                let stop = Arc::new(AtomicBool::new(false));
                let stop_drain = stop.clone();
                let fd = self.fd;
                let drainer = thread::spawn(move || {
                    let mut scratch = [0u8; 4096];
                    while !stop_drain.load(Ordering::Relaxed) {
                        // SAFETY: valid fd, buffer pointer and length.
                        let n = unsafe {
                            libc::read(
                                fd,
                                scratch.as_mut_ptr().cast::<libc::c_void>(),
                                scratch.len(),
                            )
                        };
                        if n <= 0 {
                            thread::sleep(Duration::from_micros(250));
                        }
                    }
                });
                let guard = DrainGuard {
                    stop,
                    handle: Some(drainer),
                };
                let result = command();
                drop(guard);
                result
            }
        }

        impl Drop for Fifo {
            fn drop(&mut self) {
                // SAFETY: fd opened by this struct.
                unsafe {
                    libc::close(self.fd);
                }
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }

    /// Windows named-pipe transport. libmpv's `ao=pcm` output is pointed at a
    /// byte-mode `\\.\pipe\...` path created here as an overlapped server
    /// instance; `PeekNamedPipe` plus bounded `ReadFile` calls drain available
    /// PCM without blocking, and the pipe buffer back-pressures the auxiliary
    /// decoder exactly like the Unix FIFO. Disconnects are detected and the
    /// listener is re-armed for the next `loadfile` without tearing down the
    /// worker.
    #[cfg(windows)]
    mod windows_fifo {
        use std::ffi::{OsStr, c_void};
        use std::os::windows::ffi::OsStrExt;
        use std::ptr;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        use std::thread::{self, JoinHandle};
        use std::time::Duration;

        use parking_lot::Mutex;

        const PIPE_SIZE: u32 = 4096;
        const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
        const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
        const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
        const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
        const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
        const PIPE_WAIT: u32 = 0x0000_0000;
        const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
        const ERROR_IO_PENDING: i32 = 997;
        const ERROR_IO_INCOMPLETE: i32 = 996;
        const ERROR_PIPE_CONNECTED: i32 = 535;
        const ERROR_BROKEN_PIPE: i32 = 109;
        const ERROR_NO_DATA: i32 = 232;
        const ERROR_PIPE_NOT_CONNECTED: i32 = 233;

        static PIPE_COUNTER: AtomicU64 = AtomicU64::new(0);

        fn last_error_code() -> i32 {
            std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or_default()
        }

        fn is_disconnect_error(code: i32) -> bool {
            matches!(
                code,
                ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED
            )
        }

        #[repr(C)]
        struct Overlapped {
            internal: usize,
            internal_high: usize,
            offset: u32,
            offset_high: u32,
            h_event: isize,
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateNamedPipeW(
                lp_name: *const u16,
                dw_open_mode: u32,
                dw_pipe_mode: u32,
                n_max_instances: u32,
                n_out_buffer_size: u32,
                n_in_buffer_size: u32,
                n_default_time_out: u32,
                lp_security_attributes: *mut c_void,
            ) -> *mut c_void;
            fn ConnectNamedPipe(h_named_pipe: *mut c_void, lp_overlapped: *mut Overlapped) -> i32;
            fn DisconnectNamedPipe(h_named_pipe: *mut c_void) -> i32;
            fn PeekNamedPipe(
                h_named_pipe: *mut c_void,
                lp_buffer: *mut c_void,
                n_buffer_size: u32,
                lp_bytes_read: *mut u32,
                lp_total_bytes_avail: *mut u32,
                lp_bytes_left_this_message: *mut u32,
            ) -> i32;
            fn ReadFile(
                h_file: *mut c_void,
                lp_buffer: *mut c_void,
                n_number_of_bytes_to_read: u32,
                lp_number_of_bytes_read: *mut u32,
                lp_overlapped: *mut Overlapped,
            ) -> i32;
            fn GetOverlappedResult(
                h_file: *mut c_void,
                lp_overlapped: *mut Overlapped,
                lp_number_of_bytes_transferred: *mut u32,
                b_wait: i32,
            ) -> i32;
            fn CancelIoEx(h_file: *mut c_void, lp_overlapped: *mut Overlapped) -> i32;
            fn CreateEventW(
                lp_event_attributes: *mut c_void,
                b_manual_reset: i32,
                b_initial_state: i32,
                lp_name: *const u16,
            ) -> *mut c_void;
            fn ResetEvent(h_event: *mut c_void) -> i32;
            fn CloseHandle(h_object: *mut c_void) -> i32;
        }

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum ConnectState {
            Disconnected,
            Pending,
            Connected,
        }

        struct PipeInner {
            handle: isize,
            event: isize,
            overlapped: Overlapped,
            state: ConnectState,
        }

        impl PipeInner {
            fn handle(&self) -> *mut c_void {
                self.handle as *mut c_void
            }

            fn event(&self) -> *mut c_void {
                self.event as *mut c_void
            }

            fn reset_overlapped(&mut self) {
                self.overlapped = Overlapped {
                    internal: 0,
                    internal_high: 0,
                    offset: 0,
                    offset_high: 0,
                    h_event: self.event,
                };
                // SAFETY: `event` is a valid auto/manual-reset event handle.
                unsafe {
                    ResetEvent(self.event());
                }
            }

            fn start_connect(&mut self) {
                self.reset_overlapped();
                // SAFETY: valid pipe handle and initialized OVERLAPPED.
                let ok = unsafe { ConnectNamedPipe(self.handle(), &mut self.overlapped) };
                if ok != 0 {
                    self.state = ConnectState::Connected;
                    return;
                }
                let err = last_error_code();
                if err == ERROR_IO_PENDING {
                    self.state = ConnectState::Pending;
                } else if err == ERROR_PIPE_CONNECTED {
                    self.state = ConnectState::Connected;
                } else {
                    self.state = ConnectState::Disconnected;
                }
            }

            fn disconnect_and_rearm(&mut self) {
                // SAFETY: valid pipe handle. DisconnectNamedPipe detaches any
                // closed client so the single instance can accept a new one.
                unsafe {
                    DisconnectNamedPipe(self.handle());
                }
                self.state = ConnectState::Disconnected;
                self.start_connect();
            }

            fn poll_connect(&mut self) {
                match self.state {
                    ConnectState::Connected => {}
                    ConnectState::Disconnected => self.start_connect(),
                    ConnectState::Pending => {
                        let mut transferred = 0u32;
                        // SAFETY: valid pipe handle and OVERLAPPED from ConnectNamedPipe.
                        let ok = unsafe {
                            GetOverlappedResult(
                                self.handle(),
                                &mut self.overlapped,
                                &mut transferred,
                                0,
                            )
                        };
                        if ok != 0 {
                            self.state = ConnectState::Connected;
                        } else if last_error_code() != ERROR_IO_INCOMPLETE {
                            self.disconnect_and_rearm();
                        }
                    }
                }
            }

            fn prepare_for_load(&mut self) {
                match self.state {
                    ConnectState::Pending => {}
                    ConnectState::Connected => {
                        // Detach the previous decoder's pipe client, if any,
                        // and listen for the next `loadfile` open.
                        self.disconnect_and_rearm();
                    }
                    ConnectState::Disconnected => self.start_connect(),
                }
            }

            fn drain_into(&mut self, budget: usize, out: &mut Vec<u8>) -> usize {
                if budget == 0 {
                    return 0;
                }
                self.poll_connect();
                if self.state != ConnectState::Connected {
                    return 0;
                }
                let mut read_total = 0usize;
                let mut scratch = [0u8; 4096];
                while read_total < budget {
                    let mut available = 0u32;
                    // SAFETY: valid pipe handle; zero-sized query with no buffer.
                    let peek_ok = unsafe {
                        PeekNamedPipe(
                            self.handle(),
                            ptr::null_mut(),
                            0,
                            ptr::null_mut(),
                            &mut available,
                            ptr::null_mut(),
                        )
                    };
                    if peek_ok == 0 {
                        let err = last_error_code();
                        if is_disconnect_error(err) {
                            self.disconnect_and_rearm();
                        }
                        break;
                    }
                    if available == 0 {
                        break;
                    }
                    let want = (budget - read_total)
                        .min(scratch.len())
                        .min(available as usize);
                    self.reset_overlapped();
                    // SAFETY: valid pipe handle, scratch buffer and OVERLAPPED.
                    let read_ok = unsafe {
                        ReadFile(
                            self.handle(),
                            scratch.as_mut_ptr().cast::<c_void>(),
                            want as u32,
                            ptr::null_mut(),
                            &mut self.overlapped,
                        )
                    };
                    let mut transferred = 0u32;
                    let ok = if read_ok != 0 {
                        // SAFETY: overlapped read completed synchronously;
                        // Query the byte count recorded in OVERLAPPED.
                        unsafe {
                            GetOverlappedResult(
                                self.handle(),
                                &mut self.overlapped,
                                &mut transferred,
                                0,
                            )
                        }
                    } else {
                        let err = last_error_code();
                        if err != ERROR_IO_PENDING {
                            if is_disconnect_error(err) {
                                self.disconnect_and_rearm();
                            }
                            break;
                        }
                        // SAFETY: overlapped read is pending; wait for completion.
                        unsafe {
                            GetOverlappedResult(
                                self.handle(),
                                &mut self.overlapped,
                                &mut transferred,
                                1,
                            )
                        }
                    };
                    if ok == 0 {
                        let err = last_error_code();
                        if is_disconnect_error(err) {
                            self.disconnect_and_rearm();
                        }
                        break;
                    }
                    if transferred == 0 {
                        break;
                    }
                    let n = transferred as usize;
                    out.extend_from_slice(&scratch[..n]);
                    read_total += n;
                }
                read_total
            }
        }

        impl Drop for PipeInner {
            fn drop(&mut self) {
                // SAFETY: cancel any pending overlapped connect and wait for
                // its completion before releasing the OVERLAPPED storage.
                unsafe {
                    if self.state == ConnectState::Pending {
                        CancelIoEx(self.handle(), &mut self.overlapped);
                        let mut transferred = 0u32;
                        GetOverlappedResult(
                            self.handle(),
                            &mut self.overlapped,
                            &mut transferred,
                            1,
                        );
                    }
                    CloseHandle(self.handle());
                    CloseHandle(self.event());
                }
            }
        }

        struct Pipe {
            inner: Mutex<PipeInner>,
        }

        impl Pipe {
            fn read_available(&self, budget: usize, out: &mut Vec<u8>) -> usize {
                self.inner.lock().drain_into(budget, out)
            }

            fn prepare_for_load(&self) {
                self.inner.lock().prepare_for_load();
            }
        }

        pub(super) struct Fifo {
            pipe: Arc<Pipe>,
            name: String,
        }

        impl Fifo {
            pub(super) fn create() -> Result<Self, String> {
                let unique = PIPE_COUNTER.fetch_add(1, Ordering::Relaxed);
                let name = super::super::windows_pipe_name(std::process::id(), unique);
                let wide: Vec<u16> = OsStr::new(&name)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                // SAFETY: valid NUL-terminated UTF-16 name and null security attrs.
                let raw_handle = unsafe {
                    CreateNamedPipeW(
                        wide.as_ptr(),
                        PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                        PIPE_TYPE_BYTE
                            | PIPE_READMODE_BYTE
                            | PIPE_WAIT
                            | PIPE_REJECT_REMOTE_CLIENTS,
                        1,
                        PIPE_SIZE,
                        PIPE_SIZE,
                        0,
                        ptr::null_mut(),
                    )
                };
                if raw_handle.is_null() || raw_handle as isize == -1 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                // SAFETY: unnamed manual-reset event, initially non-signaled.
                let raw_event = unsafe { CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) };
                if raw_event.is_null() {
                    let err = std::io::Error::last_os_error().to_string();
                    // SAFETY: handle created above.
                    unsafe {
                        CloseHandle(raw_handle);
                    }
                    return Err(err);
                }
                let inner = PipeInner {
                    handle: raw_handle as isize,
                    event: raw_event as isize,
                    overlapped: Overlapped {
                        internal: 0,
                        internal_high: 0,
                        offset: 0,
                        offset_high: 0,
                        h_event: raw_event as isize,
                    },
                    state: ConnectState::Disconnected,
                };
                Ok(Self {
                    pipe: Arc::new(Pipe {
                        inner: Mutex::new(inner),
                    }),
                    name,
                })
            }

            pub(super) fn path_string(&self) -> String {
                self.name.clone()
            }

            pub(super) fn prepare_for_load(&self) {
                self.pipe.prepare_for_load();
            }

            pub(super) fn read_available(&self, budget: usize, out: &mut Vec<u8>) -> usize {
                self.pipe.read_available(budget, out)
            }

            pub(super) fn drain(&self) {
                let mut sink = Vec::new();
                loop {
                    sink.clear();
                    if self.pipe.read_available(PIPE_SIZE as usize, &mut sink) == 0 {
                        break;
                    }
                }
            }

            pub(super) fn with_drain<R>(&self, command: impl FnOnce() -> R) -> R {
                struct DrainGuard {
                    stop: Arc<AtomicBool>,
                    handle: Option<JoinHandle<()>>,
                }

                impl Drop for DrainGuard {
                    fn drop(&mut self) {
                        self.stop.store(true, Ordering::Relaxed);
                        if let Some(handle) = self.handle.take() {
                            let _ = handle.join();
                        }
                    }
                }

                let stop = Arc::new(AtomicBool::new(false));
                let stop_drain = stop.clone();
                let pipe = Arc::clone(&self.pipe);
                let drainer = thread::spawn(move || {
                    let mut sink = Vec::with_capacity(PIPE_SIZE as usize);
                    while !stop_drain.load(Ordering::Relaxed) {
                        sink.clear();
                        if pipe.read_available(PIPE_SIZE as usize, &mut sink) == 0 {
                            thread::sleep(Duration::from_micros(250));
                        }
                    }
                });
                let guard = DrainGuard {
                    stop,
                    handle: Some(drainer),
                };
                let result = command();
                drop(guard);
                result
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn credit_advances_at_output_sample_rate_without_speed_multiplier() {
            let credit = advance_credit_frames(0.0, 0.01);
            assert!((credit - 480.0).abs() < 0.001);
            let capped = advance_credit_frames(0.0, 1.0);
            assert_eq!(capped, MAX_CREDIT_FRAMES);
        }

        #[test]
        fn drain_guard_joins_worker_on_panic() {
            let fifo = Fifo::create().expect("create FIFO");
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fifo.with_drain(|| panic!("simulated command panic"));
            }));
            assert!(result.is_err());
            drop(fifo);
        }

        #[test]
        fn pcm_analysis_hook_surface_sanitizes_commands() {
            use crate::engine::PcmAnalysisHook;

            fn assert_hook<T: PcmAnalysisHook>() {}
            assert_hook::<AnalysisControl>();

            let (control, commands) = AnalysisControl::recording();
            PcmAnalysisHook::load(&control, "file:///music/track%201.flac", -2.0, false);
            match commands.try_recv().expect("sanitized load command") {
                AnalysisCommand::Load {
                    path,
                    start_secs,
                    paused,
                } => {
                    assert_eq!(path, "file:///music/track%201.flac");
                    assert_eq!(start_secs, 0.0);
                    assert!(!paused);
                }
                _ => panic!("expected Load"),
            }

            PcmAnalysisHook::load(&control, "file:///music/track.flac", f64::NAN, true);
            match commands.try_recv().expect("NaN load command") {
                AnalysisCommand::Load {
                    start_secs, paused, ..
                } => {
                    assert_eq!(start_secs, 0.0);
                    assert!(paused);
                }
                _ => panic!("expected Load"),
            }

            PcmAnalysisHook::set_paused(&control, true);
            assert!(matches!(
                commands.try_recv().expect("pause command"),
                AnalysisCommand::SetPaused(true)
            ));

            PcmAnalysisHook::seek_absolute(&control, f64::NAN);
            assert!(commands.try_recv().is_err());
            PcmAnalysisHook::seek_absolute(&control, -3.5);
            match commands.try_recv().expect("absolute seek command") {
                AnalysisCommand::SeekAbsolute(seconds) => assert_eq!(seconds, 0.0),
                _ => panic!("expected SeekAbsolute"),
            }

            PcmAnalysisHook::seek_relative(&control, f64::INFINITY);
            assert!(commands.try_recv().is_err());
            PcmAnalysisHook::seek_relative(&control, -1.25);
            match commands.try_recv().expect("relative seek command") {
                AnalysisCommand::SeekRelative(delta) => assert!((delta + 1.25).abs() < 1e-9),
                _ => panic!("expected SeekRelative"),
            }

            PcmAnalysisHook::set_speed(&control, f64::NAN);
            PcmAnalysisHook::set_speed(&control, 0.0);
            PcmAnalysisHook::set_speed(&control, -1.0);
            assert!(commands.try_recv().is_err());
            PcmAnalysisHook::set_speed(&control, 1.5);
            match commands.try_recv().expect("speed command") {
                AnalysisCommand::SetSpeed(speed) => assert!((speed - 1.5).abs() < 1e-9),
                _ => panic!("expected SetSpeed"),
            }

            PcmAnalysisHook::stop(&control);
            assert!(matches!(
                commands.try_recv().expect("stop command"),
                AnalysisCommand::Stop
            ));
        }

        #[cfg(windows)]
        #[test]
        fn windows_named_pipe_delivers_pcm_and_rearms_across_loads() {
            use std::fs::OpenOptions;
            use std::io::Write;

            let fifo = Fifo::create().expect("create named pipe");
            assert!(fifo.path_string().starts_with(r"\\.\pipe\lumina-vis-"));
            fifo.prepare_for_load();

            for round in 0..2u8 {
                let path = fifo.path_string();
                let payload: Vec<u8> = (0..64u8).map(|value| value ^ round).collect();
                let expected = payload.clone();
                let writer = thread::spawn(move || {
                    let mut file = OpenOptions::new()
                        .write(true)
                        .open(&path)
                        .expect("open named pipe client");
                    file.write_all(&payload).expect("write PCM to named pipe");
                });

                let mut collected = Vec::new();
                let deadline = Instant::now() + Duration::from_secs(5);
                while collected.len() < expected.len() && Instant::now() < deadline {
                    let before = collected.len();
                    let read = fifo.read_available(4096, &mut collected);
                    assert_eq!(read, collected.len() - before);
                    if read == 0 {
                        thread::sleep(Duration::from_millis(5));
                    }
                }
                writer.join().expect("join named pipe writer");
                assert_eq!(collected, expected, "round {round} PCM bytes");

                // Re-arm the single pipe instance for the next decoder open.
                fifo.prepare_for_load();
                assert_eq!(fifo.read_available(4096, &mut Vec::new()), 0);
            }
        }
    }
}

#[cfg(all(test, any(unix, windows)))]
mod platform_tests {
    use super::windows_pipe_name;

    #[test]
    fn windows_pipe_name_is_namespaced_and_unique() {
        let first = windows_pipe_name(4242, 0);
        let second = windows_pipe_name(4242, 1);
        assert_eq!(first, r"\\.\pipe\lumina-vis-4242-0");
        assert_ne!(first, second);
        assert!(first.starts_with(r"\\.\pipe\lumina-vis-"));
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    use lumina_core::AudioAnalysisExchange;

    pub(crate) struct AnalysisControl;

    impl AnalysisControl {
        pub(crate) fn spawn(_exchange: AudioAnalysisExchange) -> Self {
            Self
        }

        pub(crate) fn load(&self, _path: &str, _start_secs: f64, _paused: bool) {}
        pub(crate) fn set_paused(&self, _paused: bool) {}
        pub(crate) fn seek_absolute(&self, _seconds: f64) {}
        pub(crate) fn seek_relative(&self, _delta: f64) {}
        pub(crate) fn set_speed(&self, _speed: f64) {}
        pub(crate) fn stop(&self) {}
    }
}

#[cfg(all(test, unix))]
pub(crate) use imp::AnalysisCommand;
pub(crate) use imp::AnalysisControl;
