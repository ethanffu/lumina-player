use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lumina_core::{
    ContactSheetGrid, CoreError, ExportError, ExportFormat, ExportRequest, NetworkConfig,
    PlatformCapabilities, detect_ffmpeg_binary, detect_ytdl_binary,
    extract_embedded_subtitle_to_cache, init_platform_capabilities, platform_capabilities,
    resolve_ytdl_playlist, run_contact_sheet_export, run_ffmpeg_export,
};

#[test]
fn injected_platform_capabilities_are_idempotent_and_disable_external_tools() {
    assert_eq!(
        platform_capabilities(),
        PlatformCapabilities::platform_default()
    );

    let mobile = PlatformCapabilities::mobile_disabled();
    assert!(init_platform_capabilities(mobile).is_ok());
    assert!(init_platform_capabilities(mobile).is_ok());
    assert!(matches!(
        init_platform_capabilities(PlatformCapabilities::all_available()),
        Err(CoreError::Config(_))
    ));
    assert_eq!(platform_capabilities(), mobile);

    assert_eq!(detect_ffmpeg_binary(None), None);
    assert_eq!(detect_ytdl_binary(None), None);

    let ytdl_err = resolve_ytdl_playlist(
        std::path::Path::new("/nonexistent/yt-dlp"),
        "https://example.com/list",
        &NetworkConfig::default(),
    )
    .expect_err("capability-disabled yt-dlp resolution must fail");
    assert!(
        matches!(ytdl_err, CoreError::InvalidInput(ref message) if message.contains("unavailable"))
    );

    let subtitle_err = extract_embedded_subtitle_to_cache(
        std::path::Path::new("/nonexistent/ffmpeg"),
        std::path::Path::new("/nonexistent/media.mkv"),
        0,
        std::path::Path::new("/nonexistent/cache"),
        &AtomicBool::new(false),
    )
    .expect_err("capability-disabled subtitle extraction must fail");
    assert!(
        matches!(subtitle_err, CoreError::InvalidInput(ref message) if message.contains("unavailable"))
    );

    let request = ExportRequest {
        input: std::path::PathBuf::from("/nonexistent/input.mkv"),
        output: std::path::PathBuf::from("/nonexistent/output.mkv"),
        start_secs: 0.0,
        end_secs: 1.0,
        format: ExportFormat::CopyVideo,
        burn_subtitle: None,
        burn_secondary_subtitle: None,
        video_crop: None,
        rotation: lumina_core::VideoRotation::Deg0,
    };
    let export_err = run_ffmpeg_export(
        std::path::Path::new("/nonexistent/ffmpeg"),
        &request,
        Duration::from_secs(1),
        &AtomicBool::new(false),
    )
    .expect_err("capability-disabled export must fail");
    assert!(matches!(export_err, ExportError::FfmpegNotFound));

    let contact_err = run_contact_sheet_export(
        std::path::Path::new("/nonexistent/ffmpeg"),
        std::path::Path::new("/nonexistent/input.mkv"),
        std::path::Path::new("/nonexistent/sheet.png"),
        "Sheet",
        10.0,
        ContactSheetGrid::ThreeByThree,
        Duration::from_secs(1),
        &AtomicBool::new(false),
    )
    .expect_err("capability-disabled contact sheet must fail");
    assert!(matches!(contact_err, ExportError::FfmpegNotFound));
}
