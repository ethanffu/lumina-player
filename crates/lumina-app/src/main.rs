//! Lumina Player desktop entry point.
//!
//! Parses CLI arguments, initializes logging, configuration, storage, the
//! libmpv backend and the GPUI window. Linux single-instance IPC, MPRIS2 and
//! idle inhibition are wired in `lumina-platform`.

use std::path::PathBuf;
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

    /// Hardware decoding mode: auto-safe, vaapi, nvdec, vulkan, off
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

fn parse_source(raw: &str) -> MediaSource {
    if raw.contains("://") {
        MediaSource::Uri(raw.to_string())
    } else {
        let path = PathBuf::from(raw);
        let normalized = std::fs::canonicalize(&path).unwrap_or(path);
        MediaSource::LocalPath(normalized)
    }
}

fn build_controller(cli: &Cli) -> Result<(PlaybackController, Arc<MpvBackend>, Config)> {
    let mut config = match Config::load() {
        Ok(config) => config,
        Err(err) => {
            tracing::warn!(%err, "failed to load config; falling back to defaults");
            Config::default()
        }
    };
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

    let controller = PlaybackController::new(
        backend.clone() as Arc<dyn PlaybackBackend>,
        db,
        config.clone(),
    )
    .with_config_path(config_file_path());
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
    let sources: Vec<MediaSource> = cli.paths.iter().map(|raw| parse_source(raw)).collect();
    if cli.enqueue {
        controller.enqueue_sources(sources);
        return;
    }
    let Some((first, rest)) = sources.split_first() else {
        return;
    };
    match first {
        MediaSource::LocalPath(path) if path.is_file() || path.is_dir() => {
            controller.open_source(first.clone());
            if !rest.is_empty() {
                controller.enqueue_sources(rest.to_vec());
            }
        }
        _ => {
            controller.load_playlist_and_play(sources, 0);
        }
    }
}

fn ipc_disabled() -> bool {
    std::env::var_os("LUMINA_NO_IPC")
        .map(|value| !value.is_empty() && value != "0")
        .unwrap_or(false)
}

fn run(cli: Cli) -> Result<()> {
    // Single-instance guard: forward paths to the already running primary
    // instance before touching the database or spawning an engine.
    if !ipc_disabled() {
        let request = IpcRequest::new(cli.paths.clone(), cli.enqueue);
        match ipc::send_request(&request) {
            Ok(()) => {
                tracing::info!("forwarded media to the running Lumina Player instance");
                return Ok(());
            }
            Err(ipc::IpcError::NotRunning) => {
                // No primary instance yet: become the primary below.
            }
            Err(err) => {
                tracing::warn!(%err, "could not contact a running instance; starting normally");
            }
        }
    }

    let (mut controller, backend, config) = build_controller(&cli)?;
    let _ = controller.restore_saved_queue();
    apply_cli_media(&mut controller, &cli);

    let frames = backend.frames();
    // --- Audio Visuals, Tags & Groups ---
    let analysis = backend.analysis();
    let event_rx = controller.subscribe_backend_events();
    let (initial_width, initial_height) = initial_window_size(&config);
    let ui_config = config;
    // The controller keeps its own Arc to the backend; release our extra handle.
    drop(backend);

    // Desktop integrations: MPRIS2 + idle inhibition, plus the single-instance
    // Unix socket that injects OpenPaths commands into the UI loop.
    let platform = PlatformBridge::start();
    let platform_sender = platform.sender();
    let _ipc_server = if ipc_disabled() {
        None
    } else {
        let sender = platform_sender.clone();
        match IpcServer::bind_with_handler(move |request: IpcRequest| {
            sender
                .send(PlatformCommand::OpenPaths {
                    paths: request.paths,
                    enqueue: request.enqueue,
                })
                .map_err(|_| "Lumina Player UI is shutting down".to_string())
        }) {
            Ok(server) => Some(server),
            Err(ipc::IpcError::AlreadyRunning) => {
                tracing::info!("another Lumina Player instance already owns the IPC socket");
                return Ok(());
            }
            Err(err) => {
                tracing::warn!(%err, "single-instance IPC unavailable; continuing without it");
                None
            }
        }
    };

    application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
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
                app_id: Some("io.github.lumina-player.LuminaPlayer".to_string()),
                // Allow shrinking down to Mini Player dimensions.
                window_min_size: Some(size(px(320.), px(120.))),
                ..Default::default()
            };
            cx.open_window(options, move |window, cx| {
                let view = cx.new(|cx| {
                    PlayerView::new(window, cx, controller, frames, event_rx, Some(platform))
                });
                // --- Audio Visuals, Tags & Groups ---
                view.update(cx, |view, _cx| view.set_audio_analysis(analysis));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}

fn main() -> ExitCode {
    init_logging();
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
}
