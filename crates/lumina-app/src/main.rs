//! Lumina Player desktop entry point.
//!
//! Parses CLI arguments, initializes logging, configuration, storage, the
//! libmpv backend and the GPUI window. Linux single-instance IPC, MPRIS2 and
//! idle inhibition are wired in `lumina-platform`.

// Hide the console window for double-clicked release builds on Windows.
// Debug builds keep the console for logs and CLI diagnostics.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use clap::Parser;
use gpui::prelude::*;
use gpui::{
    Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowOptions, px, size,
};
use gpui_component::Root;
use gpui_platform::application;
use lumina_backend_mpv::{EngineConfig, MpvBackend};
use lumina_core::config::{config_file_path, database_file_path};
use lumina_core::{Config, HwDecMode, LibraryDb, MediaSource, PlaybackBackend, PlaybackController};
use lumina_platform::ipc::{self, IpcRequest, IpcServer};
use lumina_platform::{PlatformBridge, PlatformCommand};
use lumina_ui::{PlayerView, keymap};
use tracing_subscriber::EnvFilter;

#[cfg(target_os = "macos")]
mod macos;

/// Lumina Player — a fast, native cross-platform media player.
#[derive(Debug, Parser)]
#[command(
    name = "lumina-player",
    version,
    about = "Lumina Player — a fast, native media player built with GPUI and libmpv",
    long_about = None
)]
struct Cli {
    /// Media files, folders or URLs to open
    #[arg(value_name = "MEDIA")]
    paths: Vec<String>,

    /// Append media to the existing queue instead of replacing it
    #[arg(long)]
    enqueue: bool,

    /// Hardware decoding mode: auto-safe, vaapi, nvdec, vulkan, videotoolbox, d3d11va, off
    #[arg(long, value_name = "MODE")]
    hwdec: Option<String>,

    /// Force the software video renderer (same as LUMINA_RENDERER=sw)
    #[arg(long)]
    software_render: bool,
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(
            "warn,lumina_app=info,lumina_ui=info,lumina_backend_mpv=info,lumina_platform=info,lumina_core=info",
        )
    });
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .with_writer(std::io::stderr)
        .try_init();
}

#[cfg(unix)]
fn configure_numeric_locale() {
    // SAFETY: `C` is a valid NUL-terminated static string and setlocale has no
    // other preconditions. libmpv requires the C numeric locale.
    let result = unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
    if result.is_null() {
        tracing::warn!("LC_NUMERIC=C could not be set; libmpv may reject initialization");
    }
}

#[cfg(windows)]
fn configure_numeric_locale() {
    // MSVC/UCRT `LC_NUMERIC` category id; libmpv requires the C numeric locale.
    const LC_NUMERIC: i32 = 4;
    unsafe extern "C" {
        fn setlocale(category: i32, locale: *const u8) -> *mut u8;
    }
    // SAFETY: `C` is a valid NUL-terminated static string and setlocale has no
    // other preconditions. The Windows CRT is linked by the Rust target.
    let result = unsafe { setlocale(LC_NUMERIC, c"C".as_ptr().cast()) };
    if result.is_null() {
        tracing::warn!("LC_NUMERIC=C could not be set; libmpv may reject initialization");
    }
}

#[cfg(all(not(unix), not(windows)))]
fn configure_numeric_locale() {}

fn resolve_cli_arg(raw: &str, cwd: &std::path::Path) -> String {
    if raw.contains("://") {
        return raw.to_string();
    }
    let path = std::path::Path::new(raw);
    if path.is_absolute() {
        raw.to_string()
    } else {
        cwd.join(path).to_string_lossy().into_owned()
    }
}

fn resolve_cli_paths(paths: &mut [String]) {
    let Ok(cwd) = std::env::current_dir() else {
        return;
    };
    for raw in paths {
        *raw = resolve_cli_arg(raw, &cwd);
    }
}

fn load_config_for_path(path: &std::path::Path) -> (Config, Option<std::path::PathBuf>) {
    match Config::load_from(path) {
        Ok(config) => (config, Some(path.to_path_buf())),
        Err(err) => {
            tracing::warn!(
                %err,
                path = %path.display(),
                "failed to load config; using defaults without overwriting the existing file"
            );
            (Config::default(), None)
        }
    }
}

fn build_controller(cli: &Cli) -> Result<(PlaybackController, Arc<MpvBackend>, Config)> {
    let (mut config, config_path) = load_config_for_path(&config_file_path());
    if let Some(raw) = &cli.hwdec {
        config.hwdec = raw
            .parse::<HwDecMode>()
            .map_err(|message| anyhow::anyhow!(message))?;
    }

    let db = match LibraryDb::open(database_file_path()) {
        Ok(db) => db,
        Err(err) => {
            tracing::warn!(%err, "failed to open library database; using in-memory storage");
            LibraryDb::open_in_memory()?
        }
    };

    let mut engine_config = EngineConfig::from_config(&config);
    engine_config.force_software_renderer |= cli.software_render;

    let backend = Arc::new(
        MpvBackend::spawn(engine_config.clone()).context("failed to start the libmpv backend")?,
    );
    tracing::info!(
        renderer = backend.renderer_kind().label(),
        hwdec = config.hwdec.as_str(),
        "Lumina Player starting"
    );

    let mut controller = PlaybackController::new(
        backend.clone() as Arc<dyn PlaybackBackend>,
        db,
        config.clone(),
    );
    if let Some(path) = config_path {
        controller = controller.with_config_path(path);
    }
    Ok((controller, backend, config))
}

/// Restore the last non-fullscreen logical window size, clamped to sane bounds.
fn initial_window_size(config: &Config) -> (f32, f32) {
    let width = config.window_width.unwrap_or(1280).clamp(720, 3840) as f32;
    let height = config.window_height.unwrap_or(760).clamp(440, 2160) as f32;
    (width, height)
}

fn apply_cli_media(controller: &mut PlaybackController, cli: &Cli) {
    if cli.paths.is_empty() {
        return;
    }
    let sources: Vec<MediaSource> = cli
        .paths
        .iter()
        .map(|raw| lumina_platform::source_from_arg(raw))
        .collect();
    if cli.enqueue {
        controller.enqueue_sources(sources);
    } else {
        controller.open_sources(sources);
    }
}

fn ipc_disabled() -> bool {
    std::env::var_os("LUMINA_NO_IPC")
        .map(|value| !value.is_empty() && value != "0")
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ForwardOutcome {
    Forwarded,
    NoPrimary,
}

fn classify_forward_result(result: Result<(), ipc::IpcError>) -> Result<ForwardOutcome> {
    match result {
        Ok(()) => Ok(ForwardOutcome::Forwarded),
        Err(ipc::IpcError::NotRunning) => Ok(ForwardOutcome::NoPrimary),
        Err(err) => Err(anyhow::anyhow!(
            "failed to forward request to the running Lumina Player instance: {err}"
        )),
    }
}

fn build_ipc_request(cli: &Cli) -> IpcRequest {
    IpcRequest::new(cli.paths.clone(), cli.enqueue)
        .with_launch_flags(cli.hwdec.clone(), cli.software_render)
}

/// Startup-only CLI flags cannot be applied to an already running instance;
/// report them explicitly instead of silently dropping them while forwarding.
fn launch_flags_rejection(request: &IpcRequest) -> Option<String> {
    if !request.has_launch_flags() {
        return None;
    }
    let mut flags = Vec::new();
    if request.hwdec.is_some() {
        flags.push("--hwdec");
    }
    if request.software_render {
        flags.push("--software-render");
    }
    Some(format!(
        "cannot apply {} while another Lumina Player instance is running; quit it and start lumina-player with the flag again",
        flags.join(" and ")
    ))
}

fn run(mut cli: Cli) -> Result<()> {
    // Resolve relative CLI paths against this invocation's working directory
    // before they are forwarded to a primary instance.
    resolve_cli_paths(&mut cli.paths);

    // Single-instance guard: forward paths to the already running primary
    // instance before touching the database or spawning an engine.
    if !ipc_disabled() {
        let request = build_ipc_request(&cli);
        if let Some(rejection) = launch_flags_rejection(&request) {
            if ipc::is_running() {
                return Err(anyhow::anyhow!(rejection));
            }
            // No primary detected: become the primary so the flags apply.
        } else {
            match classify_forward_result(ipc::send_request(&request))? {
                ForwardOutcome::Forwarded => {
                    tracing::info!("forwarded media to the running Lumina Player instance");
                    return Ok(());
                }
                ForwardOutcome::NoPrimary => {
                    // No primary instance yet: become the primary below.
                }
            }
        }
    }

    // Create the platform command channel before binding IPC so requests that
    // arrive during initialization are buffered instead of dropped.
    let (platform_sender, platform_commands) = crossbeam_channel::unbounded::<PlatformCommand>();
    #[cfg(target_os = "macos")]
    let macos_platform_sender = platform_sender.clone();
    let request = build_ipc_request(&cli);
    let _ipc_server = if ipc_disabled() {
        None
    } else {
        let sender = platform_sender.clone();
        match IpcServer::bind_with_handler(move |request: IpcRequest| {
            if let Some(rejection) = launch_flags_rejection(&request) {
                return Err(rejection);
            }
            if !request.paths.is_empty() {
                sender
                    .send(PlatformCommand::OpenPaths {
                        paths: request.paths,
                        enqueue: request.enqueue,
                    })
                    .map_err(|_| "Lumina Player UI is shutting down".to_string())?;
            }
            sender
                .send(PlatformCommand::Raise)
                .map_err(|_| "Lumina Player UI is shutting down".to_string())?;
            Ok(())
        }) {
            Ok(server) => Some(server),
            Err(ipc::IpcError::AlreadyRunning) => {
                tracing::info!("another Lumina Player instance already owns the IPC socket");
                if let Some(rejection) = launch_flags_rejection(&request) {
                    return Err(anyhow::anyhow!(rejection));
                }
                return match classify_forward_result(ipc::send_request(&request))? {
                    ForwardOutcome::Forwarded => {
                        tracing::info!("forwarded media to the running Lumina Player instance");
                        Ok(())
                    }
                    ForwardOutcome::NoPrimary => Err(anyhow::anyhow!(
                        "another Lumina Player instance owns the IPC socket but is no longer reachable"
                    )),
                };
            }
            Err(err) => {
                tracing::warn!(%err, "single-instance IPC unavailable; continuing without it");
                None
            }
        }
    };

    let (mut controller, backend, config) = build_controller(&cli)?;
    // Subscribe before any CLI playback command can trigger backend events.
    let event_rx = controller.subscribe_backend_events();
    let _ = controller.restore_saved_queue();
    apply_cli_media(&mut controller, &cli);

    let frames = backend.frames();
    // --- Audio Visuals, Tags & Groups ---
    let analysis = backend.analysis();
    let (initial_width, initial_height) = initial_window_size(&config);
    let ui_config = config;
    // The controller keeps its own Arc to the backend; release our extra handle.
    drop(backend);

    // Desktop integrations: MPRIS2 + idle inhibition; the IPC listener above
    // already feeds this shared command channel.
    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut platform = PlatformBridge::start_with_channel(platform_sender, platform_commands);

    let app = application().with_assets(gpui_kit_assets::AllAssets);
    #[cfg(target_os = "macos")]
    macos::install(&app, macos_platform_sender);
    app.run(move |cx| {
        gpui_component::init(cx);
        keymap::register(cx, &ui_config);

        let bounds = Bounds::centered(None, size(px(initial_width), px(initial_height)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Lumina Player".into()),
                ..Default::default()
            }),
            // Borderless client-side decorations: the UI draws its own
            // IINA-style title bar and drag region.
            window_decorations: Some(WindowDecorations::Client),
            window_background: WindowBackgroundAppearance::Opaque,
            app_id: Some("io.github.ethanffu.LuminaPlayer".to_string()),
            // Allow shrinking down to Mini Player dimensions.
            window_min_size: Some(size(px(320.), px(120.))),
            ..Default::default()
        };
        let open_task = cx.open_window(options, move |window, cx| {
            #[cfg(target_os = "windows")]
            platform.attach_window(&*window);
            let view = cx.new(|cx| {
                PlayerView::new(window, cx, controller, frames, event_rx, Some(platform))
            });
            // --- Audio Visuals, Tags & Groups ---
            view.update(cx, |view, _cx| view.set_audio_analysis(analysis));
            cx.new(|cx| Root::new(view, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(err) = open_task.await {
                tracing::error!(%err, "failed to open the Lumina Player window");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}

fn main() -> ExitCode {
    init_logging();
    configure_numeric_locale();
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("lumina-player: {err:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_size_defaults_and_clamps() {
        let mut config = Config::default();
        assert_eq!(initial_window_size(&config), (1280.0, 760.0));
        config.window_width = Some(100);
        config.window_height = Some(9999);
        assert_eq!(initial_window_size(&config), (720.0, 2160.0));
        config.window_width = Some(1920);
        config.window_height = Some(1080);
        assert_eq!(initial_window_size(&config), (1920.0, 1080.0));
    }

    #[test]
    fn relative_cli_paths_resolve_against_invocation_cwd() {
        let cwd = std::path::Path::new("/mnt/videos");
        assert_eq!(resolve_cli_arg("movie.mkv", cwd), "/mnt/videos/movie.mkv");
        assert_eq!(
            resolve_cli_arg("./sub/clip.mp4", cwd),
            "/mnt/videos/./sub/clip.mp4"
        );
        assert_eq!(resolve_cli_arg("/abs/movie.mkv", cwd), "/abs/movie.mkv");
        assert_eq!(
            resolve_cli_arg("https://example.com/video.mp4", cwd),
            "https://example.com/video.mp4"
        );
        assert_eq!(
            resolve_cli_arg("file:///tmp/My%20Movie.mp4", cwd),
            "file:///tmp/My%20Movie.mp4"
        );

        let mut paths = vec!["movie.mkv".to_string(), "/abs/a.mp4".to_string()];
        resolve_cli_paths(&mut paths);
        let resolved_cwd = std::env::current_dir().unwrap();
        assert_eq!(
            paths[0],
            resolved_cwd
                .join("movie.mkv")
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(paths[1], "/abs/a.mp4");
    }

    #[test]
    fn invalid_or_unreadable_config_disables_persistence_path() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "lumina-config-load-test-{}-{nonce}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let valid = dir.join("valid.toml");
        Config {
            volume: 42.0,
            ..Config::default()
        }
        .save_to(&valid)
        .unwrap();
        let (loaded, path) = load_config_for_path(&valid);
        assert_eq!(loaded.volume, 42.0);
        assert_eq!(path.as_deref(), Some(valid.as_path()));

        let missing = dir.join("missing.toml");
        let (defaults, path) = load_config_for_path(&missing);
        assert_eq!(defaults, Config::default());
        assert_eq!(path.as_deref(), Some(missing.as_path()));

        let invalid = dir.join("invalid.toml");
        std::fs::write(&invalid, "not valid = [toml").unwrap();
        let (fallback, path) = load_config_for_path(&invalid);
        assert_eq!(fallback, Config::default());
        assert_eq!(path, None);
        assert_eq!(
            std::fs::read_to_string(&invalid).unwrap(),
            "not valid = [toml"
        );

        // Reading a directory fails like an unreadable config file and also
        // leaves autosave disabled.
        let (fallback, path) = load_config_for_path(&dir);
        assert_eq!(fallback, Config::default());
        assert_eq!(path, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_duplicate_profile_config_keeps_persistence_path() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "lumina-legacy-profile-load-test-{}-{nonce}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let legacy = dir.join("legacy.toml");
        std::fs::write(
            &legacy,
            r#"
                [[profiles]]
                name = "Änime"

                [[profiles]]
                name = "änime"

                [[profiles]]
                name = "  "
            "#,
        )
        .unwrap();
        let (mut loaded, path) = load_config_for_path(&legacy);
        assert_eq!(path.as_deref(), Some(legacy.as_path()));
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.profiles[0].name, "Änime");

        loaded.volume = 33.0;
        loaded.save_to(&legacy).unwrap();
        let reloaded = Config::load_from(&legacy).unwrap();
        assert_eq!(reloaded.volume, 33.0);
        assert_eq!(reloaded.profiles.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ipc_forward_failures_are_reported() {
        assert_eq!(
            classify_forward_result(Ok(())).unwrap(),
            ForwardOutcome::Forwarded
        );
        assert_eq!(
            classify_forward_result(Err(ipc::IpcError::NotRunning)).unwrap(),
            ForwardOutcome::NoPrimary
        );
        for error in [
            ipc::IpcError::AlreadyRunning,
            ipc::IpcError::Protocol("bad reply".into()),
            ipc::IpcError::Rejected("rejected".into()),
            ipc::IpcError::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "denied",
            )),
        ] {
            assert!(classify_forward_result(Err(error)).is_err());
        }
    }

    #[test]
    fn ipc_request_carries_cli_launch_flags_and_reports_unsupported_forwarding() {
        let cli = Cli {
            paths: vec!["/tmp/movie.mkv".into()],
            enqueue: true,
            hwdec: Some("vaapi".into()),
            software_render: true,
        };
        let request = build_ipc_request(&cli);
        assert_eq!(request.paths, vec!["/tmp/movie.mkv".to_string()]);
        assert!(request.enqueue);
        assert_eq!(request.hwdec.as_deref(), Some("vaapi"));
        assert!(request.software_render);

        let rejection = launch_flags_rejection(&request).expect("flags rejected");
        assert!(rejection.contains("--hwdec"));
        assert!(rejection.contains("--software-render"));
        assert!(rejection.contains("running"));
        assert!(launch_flags_rejection(&IpcRequest::new(vec![], false)).is_none());

        let software_only = IpcRequest::new(vec![], false).with_launch_flags(None, true);
        let rejection = launch_flags_rejection(&software_only).expect("flag rejected");
        assert!(rejection.contains("--software-render"));
        assert!(!rejection.contains("--hwdec"));

        let hwdec_only =
            IpcRequest::new(vec![], false).with_launch_flags(Some("off".into()), false);
        let rejection = launch_flags_rejection(&hwdec_only).expect("flag rejected");
        assert!(rejection.contains("--hwdec"));
        assert!(!rejection.contains("--software-render"));
    }
}
