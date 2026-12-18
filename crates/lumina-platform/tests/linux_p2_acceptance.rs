//! Linux P2 acceptance coverage for subtitle discovery/styling, library
//! scanning and resume, history/saved playlists, appearance/i18n config,
//! and Mini Player/background preferences.
//!
//! These integration tests run on the Linux desktop target only and exercise
//! the public `lumina-core` APIs on real temporary filesystem and SQLite
//! fixtures. GUI-only behavior (compositor Mini Player, rendered subtitle
//! styling, audio output and interactive dialogs) remains covered by the
//! manual checklist in `docs/LINUX_P2_ACCEPTANCE.md`.

#![cfg(all(target_os = "linux", not(target_env = "ohos")))]

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use lumina_core::{
    AccentColor, AppThemeMode, Config, Language, LibraryDb, LibrarySortBy, MediaKind, MediaSource,
    PlaylistItem, bg_opacity_to_mpv_color, decode_subtitle_bytes, discover_external_subtitles,
    format_m3u, load_subtitle_file, parse_m3u, parse_srt, resume_decision, scan_library_folder,
};

fn silent_wav(path: &Path) {
    let sample_rate = 8_000u32;
    let frames = 1_600u32; // 0.2 s mono 16-bit PCM
    let channels = 1u16;
    let bits = 16u16;
    let data_len = frames * channels as u32 * (bits as u32 / 8);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
    bytes.extend_from_slice(&(channels * 2).to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.resize(44 + data_len as usize, 0);
    std::fs::write(path, bytes).unwrap();
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn linux_p2_subtitle_discovery_and_basic_styling_acceptance() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let media = root.join("Movie.2024 电影.mkv");
    std::fs::write(&media, b"placeholder").unwrap();
    for name in [
        "Movie.2024 电影.srt",
        "Movie.2024 电影.en.srt",
        "Movie.2024 电影.zh-hans.ass",
        "Movie.2024 电影.forced.vtt",
        "Movie.2024 电影.txt",
        "Movie.2024.srt",
        "Other.en.srt",
    ] {
        std::fs::write(root.join(name), b"subtitle").unwrap();
    }
    std::fs::create_dir(root.join("Movie.2024 电影.dir.srt")).unwrap();

    let discovered: Vec<String> = discover_external_subtitles(&media)
        .iter()
        .map(|path| file_name(path))
        .collect();
    assert_eq!(
        discovered,
        vec![
            "Movie.2024 电影.en.srt".to_string(),
            "Movie.2024 电影.forced.vtt".to_string(),
            "Movie.2024 电影.srt".to_string(),
            "Movie.2024 电影.zh-hans.ass".to_string(),
        ],
        "Linux sidecar discovery must find exact and fuzzy/language siblings, skip non-subtitles and directories"
    );

    // SRT/ASS parsing and encoding fallback used by the sidecar loader.
    let srt = root.join("Movie.2024 电影.en.srt");
    std::fs::write(
        &srt,
        "1\n00:00:00,500 --> 00:00:02,500\nExternal English cue\n",
    )
    .unwrap();
    let document = load_subtitle_file(&srt, None).unwrap();
    let cues = parse_srt(&decode_subtitle_bytes(&std::fs::read(&srt).unwrap(), None));
    assert_eq!(cues.len(), 1);
    assert_eq!(cues[0].text, "External English cue");
    assert!((cues[0].start_secs - 0.5).abs() < 1e-6);
    assert_eq!(document.cues.len(), 1);

    // Basic subtitle styling persists through the Linux XDG-style config path.
    let config_path = root
        .join("xdg-config")
        .join("lumina-player")
        .join("config.toml");
    let mut config = Config::default();
    config.subtitles.auto_load = true;
    config.subtitles.font = "Noto Sans CJK SC".into();
    config.subtitles.font_size = 44.0;
    config.subtitles.scale = 1.35;
    config.subtitles.pos = 88;
    config.subtitles.color = "#ffe066".into();
    config.subtitles.border_size = 3.2;
    config.subtitles.border_color = "#CC000000".into();
    config.subtitles.bg_opacity = 0.35;
    config.subtitles.bold = true;
    config.subtitles.override_ass = true;
    config.subtitles.preferred_languages = " zh, CHS, zh , sc,en ".into();
    config.validate();
    config.save_to(&config_path).unwrap();

    let loaded = Config::load_from(&config_path).unwrap();
    assert_eq!(loaded.subtitles, config.subtitles);
    assert_eq!(loaded.subtitles.scale, 1.35);
    assert_eq!(loaded.subtitles.pos, 88);
    assert_eq!(loaded.subtitles.color, "#FFE066");
    assert_eq!(loaded.subtitles.border_size, 3.2);
    assert_eq!(loaded.subtitles.bg_opacity, 0.35);
    assert!(loaded.subtitles.bold);
    assert!(loaded.subtitles.override_ass);
    assert_eq!(loaded.subtitles.preferred_languages, "zh,chs,sc,en");
    assert_eq!(
        loaded.subtitles.mpv_back_color(),
        bg_opacity_to_mpv_color(0.35)
    );

    let clamped = Config::from_toml_str(
        "[subtitles]\nscale = 9.0\npos = 250\nborder_size = 99.0\nbg_opacity = 2.0\n\
         color = \"not-a-color\"\npreferred_languages = \" EN, en , zh \"\nauto_load = false\n",
    )
    .unwrap();
    assert_eq!(clamped.subtitles.scale, 2.5);
    assert_eq!(clamped.subtitles.pos, 100);
    assert_eq!(clamped.subtitles.border_size, 6.0);
    assert_eq!(clamped.subtitles.bg_opacity, 0.85);
    assert_eq!(clamped.subtitles.color, "#FFFFFF");
    assert_eq!(clamped.subtitles.preferred_languages, "en,zh");
    assert!(!clamped.subtitles.auto_load);
}

#[test]
fn linux_p2_library_scan_grid_and_resume_acceptance() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join("nested").join("Album")).unwrap();
    std::fs::create_dir_all(root.join(".hidden")).unwrap();
    std::fs::write(root.join("movie.mkv"), b"video").unwrap();
    std::fs::write(root.join("nested").join("Episode.MP4"), b"episode").unwrap();
    silent_wav(&root.join("nested").join("Album").join("song.wav"));
    std::fs::write(root.join(".hidden").join("secret.mp4"), b"hidden").unwrap();
    std::fs::write(root.join(".hidden.mp4"), b"hidden").unwrap();
    std::fs::write(root.join("readme.txt"), b"text").unwrap();

    let scanned = scan_library_folder(&root, &HashMap::new()).unwrap();
    assert_eq!(
        scanned.len(),
        3,
        "hidden and non-media files must be skipped"
    );
    let movie = scanned.iter().find(|item| item.title == "movie").unwrap();
    let episode = scanned.iter().find(|item| item.title == "Episode").unwrap();
    let song = scanned.iter().find(|item| item.title == "song").unwrap();
    assert_eq!(movie.media_kind, MediaKind::Video);
    assert_eq!(episode.media_kind, MediaKind::Video);
    assert_eq!(song.media_kind, MediaKind::Audio);
    assert!(song.duration_secs.unwrap() > 0.0);

    let db_path = root
        .join("xdg-data")
        .join("lumina-player")
        .join("library.db");
    let db = LibraryDb::open(&db_path).unwrap();
    let folder = db.add_library_folder(&root.to_string_lossy()).unwrap();
    db.sync_folder_items(folder.id, &scanned).unwrap();

    let folders = db.list_library_folders().unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].item_count, 3);
    assert!(folders[0].last_scanned_at.is_some());

    let all = db.list_library_items(None, "", 50).unwrap();
    assert_eq!(all.len(), 3);
    let videos = db
        .list_library_items(Some(MediaKind::Video), "", 50)
        .unwrap();
    assert_eq!(videos.len(), 2);
    assert!(
        videos
            .iter()
            .all(|item| item.media_kind == MediaKind::Video)
    );
    let audio = db
        .list_library_items(Some(MediaKind::Audio), "", 50)
        .unwrap();
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].title, "song");
    let searched = db.list_library_items(None, "episode", 50).unwrap();
    assert_eq!(searched.len(), 1);
    assert_eq!(searched[0].title, "Episode");
    let sorted = db
        .list_library_items_sorted(None, "", LibrarySortBy::DurationDesc, 50)
        .unwrap();
    assert_eq!(
        sorted.first().map(|item| item.title.as_str()),
        Some("song"),
        "DurationDesc should place the only known duration first"
    );

    db.save_position(
        &episode.uri,
        &episode.title,
        42.0,
        120.0,
        Some(1),
        Some(2),
        None,
    )
    .unwrap();
    db.save_position(&movie.uri, &movie.title, 3.0, 120.0, None, None, None)
        .unwrap();
    let resume = db.get_resume(&episode.uri).unwrap().expect("resume entry");
    assert_eq!(resume.position_secs, 42.0);
    assert_eq!(resume.audio_track, Some(1));
    assert_eq!(resume.subtitle_track, Some(2));
    assert_eq!(
        resume_decision(resume.position_secs, resume.duration_secs),
        Some(42.0)
    );
    assert_eq!(
        db.resume_position(&movie.uri).unwrap(),
        Some(3.0),
        "the stored position is preserved even though resume is ignored"
    );
    assert_eq!(
        resume_decision(3.0, 120.0),
        None,
        "positions inside the first 5 seconds must not resume"
    );
    let in_progress: Vec<String> = db
        .recent_in_progress(10)
        .unwrap()
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    assert_eq!(in_progress, vec!["Episode".to_string()]);
    let history = db.history(10).unwrap();
    let episode_history = history
        .iter()
        .find(|entry| entry.uri == episode.uri)
        .expect("history entry for the resumed episode");
    assert!((episode_history.progress() - 0.35).abs() < 1e-4);

    // Reopen the database at the same XDG-style path and verify persistence.
    drop(db);
    let reopened = LibraryDb::open(&db_path).unwrap();
    assert_eq!(reopened.list_library_items(None, "", 50).unwrap().len(), 3);
    assert_eq!(
        reopened
            .get_resume(&episode.uri)
            .unwrap()
            .unwrap()
            .position_secs,
        42.0
    );
    assert_eq!(reopened.list_library_folders().unwrap()[0].item_count, 3);
}

#[test]
fn linux_p2_history_and_saved_playlists_acceptance() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let db_path = root
        .join("xdg-data")
        .join("lumina-player")
        .join("library.db");
    let local_path = root.join("第一 clip.mkv");
    let first_uri = MediaSource::LocalPath(local_path.clone()).storage_uri();
    let second_uri = MediaSource::Uri("https://radio.example/stream".into()).storage_uri();

    let mut db = LibraryDb::open(&db_path).unwrap();
    db.record_play(&first_uri, "First Clip", 120.0).unwrap();
    db.save_position(
        &first_uri,
        "First Clip",
        42.0,
        120.0,
        Some(1),
        Some(2),
        None,
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(3));
    db.record_play(&second_uri, "Radio Stream", 0.0).unwrap();

    let history = db.history(10).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(
        history
            .iter()
            .map(|entry| entry.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Radio Stream", "First Clip"],
        "history is ordered most recently played first"
    );
    let first = history.iter().find(|entry| entry.uri == first_uri).unwrap();
    assert_eq!(first.position_secs, 42.0);
    assert_eq!(first.audio_track, Some(1));
    assert_eq!(first.subtitle_track, Some(2));
    assert_eq!(first.play_count, 1);
    assert!(first.source() == MediaSource::LocalPath(local_path.clone()));
    let second = history
        .iter()
        .find(|entry| entry.uri == second_uri)
        .unwrap();
    assert!(second.source() == MediaSource::Uri("https://radio.example/stream".into()));
    assert!((first.progress() - 0.35).abs() < 1e-4);

    let (library_hits, history_hits) = db.search_library_and_history("first", 10).unwrap();
    assert!(library_hits.is_empty());
    assert_eq!(history_hits.len(), 1);
    assert_eq!(history_hits[0].title, "First Clip");

    assert!(db.delete_history(&first_uri).unwrap());
    assert!(!db.delete_history(&first_uri).unwrap());
    assert_eq!(db.history(10).unwrap().len(), 1);
    db.clear_history().unwrap();
    assert!(db.history(10).unwrap().is_empty());

    // Saved playlists: create, append, replace, rename, compact remove, delete.
    let playlist_id = db.create_playlist("Road Trip").unwrap();
    assert_eq!(
        db.create_playlist("Road Trip").unwrap(),
        playlist_id,
        "create_playlist must be idempotent for an existing name"
    );
    assert_eq!(
        db.playlist_by_name("Road Trip")
            .unwrap()
            .unwrap()
            .item_count,
        0
    );
    let first_item =
        PlaylistItem::with_title(MediaSource::LocalPath(local_path.clone()), "First Clip");
    let live_item =
        PlaylistItem::with_title(MediaSource::Uri("https://example.com/live".into()), "Live");
    db.add_playlist_item(playlist_id, &first_item).unwrap();
    db.add_playlist_item(playlist_id, &live_item).unwrap();
    assert_eq!(
        db.playlist_items(playlist_id).unwrap(),
        vec![first_item.clone(), live_item.clone()]
    );

    let mut ranged = first_item.clone();
    ranged.duration_secs = Some(120.0);
    ranged.start_secs = Some(30.0);
    ranged.end_secs = Some(90.0);
    let replacement = vec![ranged.clone(), live_item.clone()];
    db.replace_playlist_items(playlist_id, &replacement)
        .unwrap();
    assert_eq!(db.playlist_items(playlist_id).unwrap(), replacement);
    assert!(db.rename_playlist(playlist_id, "Night Drive").unwrap());
    assert!(db.playlist_by_name("Night Drive").unwrap().is_some());
    assert!(db.playlist_by_name("Road Trip").unwrap().is_none());
    assert!(!db.rename_playlist(playlist_id, "   ").unwrap());

    // M3U export/import keeps player order, CUE ranges and network URIs.
    let exported = format_m3u(&replacement);
    let reparsed = parse_m3u(&exported, None);
    assert_eq!(reparsed.len(), 2);
    assert_eq!(reparsed[0].title, "First Clip");
    assert_eq!(reparsed[0].source, ranged.source);
    assert_eq!(reparsed[0].start_secs, Some(30.0));
    assert_eq!(reparsed[0].end_secs, Some(90.0));
    assert_eq!(reparsed[1].source, live_item.source);

    assert!(db.remove_playlist_item(playlist_id, 0).unwrap());
    assert_eq!(
        db.playlist_items(playlist_id).unwrap(),
        vec![live_item.clone()]
    );
    let second_playlist = db.create_playlist("Commute").unwrap();
    let names: Vec<String> = db
        .list_playlists()
        .unwrap()
        .into_iter()
        .map(|record| record.name)
        .collect();
    assert!(names.contains(&"Night Drive".to_string()));
    assert!(names.contains(&"Commute".to_string()));
    assert!(db.delete_playlist(second_playlist).unwrap());
    assert!(db.playlist_by_name("Commute").unwrap().is_none());

    // The internal saved queue must not leak into user playlists.
    db.save_queue(&replacement, Some(1)).unwrap();
    assert_eq!(
        db.list_playlists()
            .unwrap()
            .into_iter()
            .map(|record| record.name)
            .collect::<Vec<_>>(),
        vec!["Night Drive".to_string()]
    );
    let (queue, cursor) = db.load_queue().unwrap();
    assert_eq!(queue.len(), 2);
    assert_eq!(cursor, Some(1));

    drop(db);
    let reopened = LibraryDb::open(&db_path).unwrap();
    assert_eq!(
        reopened.playlist_items(playlist_id).unwrap(),
        vec![live_item]
    );
    let (queue, cursor) = reopened.load_queue().unwrap();
    assert_eq!(queue.len(), 2);
    assert_eq!(cursor, Some(1));
}

#[test]
fn linux_p2_theme_and_i18n_config_acceptance() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let config_path = root
        .join("xdg-config")
        .join("lumina-player")
        .join("config.toml");

    let mut config = Config::default();
    config.appearance.language = Language::ZhCn;
    config.appearance.theme_mode = AppThemeMode::Dark;
    config.appearance.accent_color = AccentColor::Coral;
    config.appearance.hud_opacity = 0.75;
    config.appearance.hud_auto_hide_secs = 4.0;
    config.validate();
    config.save_to(&config_path).unwrap();
    let loaded = Config::load_from(&config_path).unwrap();
    assert_eq!(loaded.appearance, config.appearance);

    let toml = config.to_toml_string().unwrap();
    assert!(toml.contains("language = \"zh_cn\""));
    assert!(toml.contains("theme_mode = \"dark\""));
    assert!(toml.contains("accent_color = \"coral\""));
    assert_eq!(Config::from_toml_str(&toml).unwrap(), config);

    let legacy = Config::from_toml_str("[appearance]\naccent_color = \"rose\"\n").unwrap();
    assert_eq!(legacy.appearance.language, Language::System);
    assert_eq!(legacy.appearance.theme_mode, AppThemeMode::System);
    assert_eq!(legacy.appearance.accent_color, AccentColor::Rose);
    assert_eq!(legacy.appearance.hud_opacity, 0.85);
    assert_eq!(legacy.appearance.hud_auto_hide_secs, 2.5);

    let clamped = Config::from_toml_str(
        "[appearance]\nhud_opacity = 5.0\nhud_auto_hide_secs = 0.1\naccent_color = \"emerald\"\n",
    )
    .unwrap();
    assert_eq!(clamped.appearance.hud_opacity, 0.98);
    assert_eq!(clamped.appearance.hud_auto_hide_secs, 1.0);
    assert_eq!(clamped.appearance.accent_color, AccentColor::Emerald);

    // All theme/accent variants round-trip through config text.
    for mode in AppThemeMode::ALL {
        let mut variant = Config::default();
        variant.appearance.theme_mode = mode;
        let text = variant.to_toml_string().unwrap();
        assert_eq!(
            Config::from_toml_str(&text).unwrap().appearance.theme_mode,
            mode
        );
    }
    for accent in AccentColor::ALL {
        let mut variant = Config::default();
        variant.appearance.accent_color = accent;
        let text = variant.to_toml_string().unwrap();
        assert_eq!(
            Config::from_toml_str(&text)
                .unwrap()
                .appearance
                .accent_color,
            accent
        );
    }

    // Locale resolution follows LC_ALL > LC_MESSAGES > LANG without relying on
    // the test process environment.
    assert_eq!(
        Language::resolve_from_env(Some("zh_CN.UTF-8"), None, Some("en_US.UTF-8")),
        Language::ZhCn
    );
    assert_eq!(
        Language::resolve_from_env(None, Some("zh_TW.UTF-8"), Some("en_US.UTF-8")),
        Language::ZhCn
    );
    assert_eq!(
        Language::resolve_from_env(Some("  "), Some(""), Some("en_US.UTF-8")),
        Language::En
    );
    assert_eq!(
        Language::resolve_from_env(None, None, Some("en_GB.UTF-8")),
        Language::En
    );
    assert_eq!(Language::resolve_from_env(None, None, None), Language::En);
}

#[test]
fn linux_p2_mini_player_and_background_config_acceptance() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let config_path = root
        .join("xdg-config")
        .join("lumina-player")
        .join("config.toml");

    let defaults = Config::default();
    assert!(defaults.appearance.mini_player_always_on_top);
    assert!(!defaults.appearance.close_to_tray);
    assert!(defaults.library_auto_watch);
    assert!(!defaults.desktop_notifications);
    assert_eq!(defaults.window_width, None);
    assert_eq!(defaults.window_height, None);

    let mut config = Config::default();
    config.appearance.mini_player_always_on_top = false;
    config.appearance.close_to_tray = true;
    config.library_auto_watch = false;
    config.desktop_notifications = true;
    config.window_width = Some(1440);
    config.window_height = Some(900);
    config.validate();
    config.save_to(&config_path).unwrap();
    let loaded = Config::load_from(&config_path).unwrap();
    assert!(!loaded.appearance.mini_player_always_on_top);
    assert!(loaded.appearance.close_to_tray);
    assert!(!loaded.library_auto_watch);
    assert!(loaded.desktop_notifications);
    assert_eq!(loaded.window_width, Some(1440));
    assert_eq!(loaded.window_height, Some(900));

    let legacy = Config::from_toml_str("[appearance]\naccent_color = \"rose\"\n").unwrap();
    assert!(legacy.appearance.mini_player_always_on_top);
    assert!(!legacy.appearance.close_to_tray);
    assert!(legacy.library_auto_watch);
    assert!(!legacy.desktop_notifications);
    assert_eq!(legacy.window_width, None);
    assert_eq!(legacy.window_height, None);
}
