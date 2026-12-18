use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lumina_core::{
    AppPaths, Config, CoreError, EmbeddedSubtitleFormat, NetworkConfig, app_paths,
    artwork_cache_dir, cache_dir, config_file_path, default_export_dir, default_screenshot_dir,
    extract_embedded_subtitle_for_export_with_format, extracted_subtitle_cache_dir, init_app_paths,
    lyrics_cache_dir, shaders_dir, temp_dir, thumb_cache_dir, try_cache_dir, try_config_dir,
    try_data_dir,
};

#[test]
fn injected_app_paths_are_idempotent_and_drive_derived_paths() {
    assert!(app_paths().is_none());

    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let data = root.path().join("data");
    let cache = root.path().join("cache");
    let temp = root.path().join("tmp");
    let paths = AppPaths::new(&config, &data, &cache, &temp);

    paths.validate().unwrap();
    assert!(!config.exists());
    assert!(!data.exists());
    assert!(!cache.exists());
    assert!(!temp.exists());

    assert!(init_app_paths(paths.clone()).is_ok());
    assert!(init_app_paths(paths.clone()).is_ok());
    let conflicting = AppPaths::new(root.path().join("other-config"), &data, &cache, &temp);
    assert!(matches!(
        init_app_paths(conflicting),
        Err(CoreError::Config(_))
    ));
    assert_eq!(app_paths(), Some(&paths));

    assert_eq!(try_config_dir().unwrap(), config);
    assert_eq!(try_data_dir().unwrap(), data);
    assert_eq!(try_cache_dir().unwrap(), cache);
    assert_eq!(config_file_path(), config.join("config.toml"));
    assert_eq!(
        lumina_core::config::database_file_path(),
        data.join("library.db")
    );
    assert_eq!(cache_dir(), cache);
    assert_eq!(temp_dir(), temp);
    assert_eq!(artwork_cache_dir(), cache.join("artwork-cache"));
    assert_eq!(thumb_cache_dir(), cache.join("thumb-cache"));
    assert_eq!(
        extracted_subtitle_cache_dir(),
        cache.join("subtitles").join("extracted")
    );
    assert_eq!(shaders_dir(), config.join("shaders"));
    assert_eq!(lyrics_cache_dir(), cache.join("lyrics-cache"));
    assert_eq!(default_screenshot_dir(), data.join("screenshots"));
    assert_eq!(default_export_dir(), data.join("exports"));

    let config_obj = Config::default();
    config_obj.save().unwrap();
    assert!(config.join("config.toml").is_file());
    assert_eq!(Config::load().unwrap(), config_obj);

    let mut network = NetworkConfig::default();
    network
        .headers
        .insert("X-Test".to_string(), "1".to_string());
    let ytdl_config = lumina_core::stream::YtdlConfigFile::prepare(&network)
        .unwrap()
        .expect("header must produce a temp config file");
    assert!(
        ytdl_config.path().starts_with(&temp),
        "yt-dlp temp config must live under injected temp_dir: {}",
        ytdl_config.path().display()
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let script = root.path().join("fake-extract.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nprev=''\nout=''\nfor arg in \"$@\"; do\n\
             prev=\"$arg\"\nout=\"$arg\"\ndone\n\
             printf '1\\n00:00:00,000 --> 00:00:01,000\\nExtracted\\n' > \"${out#file:}\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let extracted = extract_embedded_subtitle_for_export_with_format(
            &script,
            &root.path().join("muxed.mkv"),
            0,
            EmbeddedSubtitleFormat::Srt,
            Duration::from_secs(5),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(
            extracted.path().starts_with(&temp),
            "export subtitle temp file must live under injected temp_dir: {}",
            extracted.path().display()
        );
    }
}
