//! Linux P1 acceptance coverage for source opening and persistent settings.
//!
//! These integration tests run on the Linux desktop target only and exercise
//! Linux path/URI resolution plus XDG config/data storage across an application
//! restart. GUI-only behavior (real fullscreen, dialogs, audio output) is
//! covered by the manual checklist in `docs/LINUX_P1_ACCEPTANCE.md`.

#![cfg(all(target_os = "linux", not(target_env = "ohos")))]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use lumina_core::config::database_file_path;
use lumina_core::{
    Config, HwDecMode, Language, LibraryDb, MediaSource, PlaylistItem, config_file_path,
    try_config_dir, try_data_dir,
};
use lumina_platform::source_from_arg;

struct EnvGuard {
    key: &'static str,
    previous: Option<OsString>,
}

impl EnvGuard {
    fn set(key: &'static str, value: &Path) -> Self {
        let previous = std::env::var_os(key);
        // SAFETY: this integration-test binary contains only this test that
        // resolves app directories through the environment, and the variables
        // are restored before the test exits.
        unsafe {
            std::env::set_var(key, value);
        }
        Self { key, previous }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        // SAFETY: see `EnvGuard::set`.
        unsafe {
            match &self.previous {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }
}

#[test]
fn linux_p1_open_file_and_url_source_resolution_acceptance() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let media = root.join("Movie Clip 电影.mkv");
    std::fs::write(&media, b"placeholder").unwrap();
    let canonical = std::fs::canonicalize(&media).unwrap();

    let raw = media.to_string_lossy().into_owned();
    assert_eq!(
        source_from_arg(&raw),
        MediaSource::LocalPath(canonical.clone()),
        "local paths with spaces and non-ASCII bytes must resolve as local media"
    );

    let file_uri = MediaSource::LocalPath(canonical.clone())
        .file_uri()
        .expect("local source has a file:// URI");
    assert!(file_uri.starts_with("file:///"), "{file_uri}");
    assert_eq!(
        source_from_arg(&file_uri),
        MediaSource::LocalPath(canonical),
        "round-tripping the encoded file:// URI must return the local media path"
    );
    assert_eq!(
        source_from_arg("file:///tmp/My%20Movie%20%E7%94%B5%E5%BD%B1.mkv"),
        MediaSource::LocalPath(PathBuf::from("/tmp/My Movie 电影.mkv")),
        "percent-encoded file:// URIs must decode to local paths"
    );

    for url in [
        "https://example.com/live.m3u8",
        "http://127.0.0.1:8080/stream.mkv",
        "rtsp://example.com/stream",
    ] {
        assert_eq!(
            source_from_arg(url),
            MediaSource::Uri(url.to_string()),
            "network URLs must stay URIs"
        );
    }
    assert_eq!(
        source_from_arg("/tmp/a://b.mp3"),
        MediaSource::LocalPath(PathBuf::from("/tmp/a://b.mp3")),
        "scheme-like content inside an absolute path must remain a local path"
    );
}

#[test]
fn linux_p1_settings_and_playlist_persist_across_restart() {
    assert!(
        lumina_core::app_paths().is_none(),
        "test process must rely on XDG/LUMINA env overrides, not injected mobile paths"
    );
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let config_dir = root.join("xdg-config").join("lumina-player");
    let data_dir = root.join("xdg-data").join("lumina-player");
    let _config_env = EnvGuard::set("LUMINA_CONFIG_DIR", &config_dir);
    let _data_env = EnvGuard::set("LUMINA_DATA_DIR", &data_dir);

    assert_eq!(try_config_dir().unwrap(), config_dir);
    assert_eq!(try_data_dir().unwrap(), data_dir);
    assert_eq!(config_file_path(), config_dir.join("config.toml"));
    assert_eq!(database_file_path(), data_dir.join("library.db"));

    let mut config = Config {
        hwdec: HwDecMode::Off,
        volume: 62.5,
        speed: 1.25,
        window_width: Some(1600),
        window_height: Some(900),
        ..Config::default()
    };
    config.subtitles.scale = 1.2;
    config.subtitles.pos = 88;
    config.subtitles.preferred_languages = "eng,spa".into();
    config.audio.preferred_languages = "jpn,eng".into();
    config.appearance.language = Language::ZhCn;
    config.network.cache_max_mib = 128;
    config.network.readahead_secs = 45;
    config.save().unwrap();

    let config_path = config_file_path();
    assert!(config_path.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&config_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "Linux config.toml must be owner-only");
    }
    let loaded = Config::load().unwrap();
    assert_eq!(loaded, config);
    assert_eq!(loaded.window_width, Some(1600));
    assert_eq!(loaded.window_height, Some(900));
    assert_eq!(loaded.volume, 62.5);
    assert_eq!(loaded.speed, 1.25);
    assert_eq!(loaded.subtitles.scale, 1.2);
    assert_eq!(loaded.subtitles.pos, 88);
    assert_eq!(loaded.subtitles.preferred_languages, "eng,spa");
    assert_eq!(loaded.audio.preferred_languages, "jpn,eng");
    assert_eq!(loaded.appearance.language, Language::ZhCn);
    assert_eq!(loaded.network.cache_max_mib, 128);
    assert_eq!(loaded.network.readahead_secs, 45);

    let first_path = root.join("第一 clip.mkv");
    let items = vec![
        PlaylistItem::with_title(MediaSource::LocalPath(first_path.clone()), "First Clip"),
        PlaylistItem::new(MediaSource::Uri("https://example.com/live".into())),
    ];
    let db_path = database_file_path();
    {
        let mut db = LibraryDb::open(&db_path).unwrap();
        db.save_queue(&items, Some(1)).unwrap();
        let first_uri = MediaSource::LocalPath(first_path.clone()).storage_uri();
        db.save_position(
            &first_uri,
            "First Clip",
            42.0,
            120.0,
            Some(2),
            Some(1),
            None,
        )
        .unwrap();
    }
    assert!(db_path.is_file());

    let db = LibraryDb::open(&db_path).unwrap();
    let (queue, cursor) = db.load_queue().unwrap();
    assert_eq!(queue.len(), 2);
    assert_eq!(cursor, Some(1));
    assert_eq!(queue[0].title, "First Clip");
    assert_eq!(queue[0].source, MediaSource::LocalPath(first_path.clone()));
    assert_eq!(queue[1].source, items[1].source);

    let first_uri = MediaSource::LocalPath(first_path).storage_uri();
    let history = db.history(10).unwrap();
    let entry = history
        .iter()
        .find(|entry| entry.uri == first_uri)
        .expect("saved playback history entry");
    assert_eq!(entry.position_secs, 42.0);
    assert_eq!(entry.audio_track, Some(2));
    assert_eq!(entry.subtitle_track, Some(1));
    assert_eq!(entry.secondary_subtitle_track, None);
}
