//! Decoupled PCM analysis worker for the real-time audio visualizer.
//!
//! A dedicated, muted auxiliary libmpv instance decodes the current audio-only
//! source to raw 48 kHz stereo s16 PCM through a small FIFO. The FIFO is
//! drained at playback pace by this worker, and its kernel back-pressure paces
//! the auxiliary decoder; the main playback audio output is never touched or
//! blocked. If FIFO creation, libmpv initialization or decoding fails the
//! worker simply idles and the [`AudioAnalysisExchange`] stays inactive.

#[cfg(unix)]
mod imp {
    use std::ffi::CString;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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
    const PIPE_SIZE: i32 = 4096;

    static FIFO_COUNTER: AtomicU64 = AtomicU64::new(0);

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

    struct Fifo {
        path: PathBuf,
        fd: i32,
    }

    impl Fifo {
        fn create() -> Result<Self, String> {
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

        fn path_string(&self) -> String {
            self.path.to_string_lossy().into_owned()
        }

        fn read_available(&self, budget: usize, out: &mut Vec<u8>) -> usize {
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

        fn drain(&self) {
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
        fn with_drain<R>(&self, command: impl FnOnce() -> R) -> R {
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

    struct AnalyzerSession {
        // `mpv` must be destroyed while the FIFO reader is still open; the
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
    }
}

#[cfg(not(unix))]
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
