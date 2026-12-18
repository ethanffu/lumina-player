//! Shared serde contract tests for P2/P3 domain models in `lumina-core`.
//!
//! These models are host-facing DTOs: desktop/mobile bridges serialize them to
//! JSON/FFI payloads. The tests lock round-trip behavior and verify that
//! pre-existing payload shapes (missing additive fields) still deserialize with
//! conservative defaults.

use lumina_core::{
    Bookmark, CustomSmartPlaylist, CustomSmartPlaylistDraft, DanmakuConfig, DanmakuRegion,
    ExistingMediaFingerprint, FavoriteEntry, GlobalSearchHit, GlobalSearchKind, HistoryEntry,
    LibraryFolder, LibraryItem, LibrarySortBy, MediaKind, MediaSource, PlaybackProfile,
    PlaybackStatsSummary, PlaylistRecord, ProfileConditions, ProfileMatchContext, ProfileOverrides,
    ResumeEntry, ScannedMediaItem, SmartPlaylistFolderScope, SmartPlaylistMediaKind,
    SmartPlaylistResume, SmartPlaylistSort, SmartPlaylistWatched, SubtitleConfig, TopPlayedItem,
};

fn round_trip<T>(value: &T)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value).unwrap();
    let parsed: T = serde_json::from_str(&json).unwrap();
    assert_eq!(&parsed, value, "round-trip mismatch for JSON: {json}");
}

fn round_trip_toml<T>(value: &T)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let text = toml::to_string(value).unwrap();
    let parsed: T = toml::from_str(&text).unwrap();
    assert_eq!(&parsed, value, "TOML round-trip mismatch: {text}");
}

#[test]
fn library_models_round_trip_and_accept_legacy_payloads() {
    let folder = LibraryFolder {
        id: 7,
        path: "/media/movies".into(),
        added_at: 1_700_000_000_000,
        last_scanned_at: Some(1_700_000_100_000),
        item_count: 3,
    };
    round_trip(&folder);

    let item = LibraryItem {
        id: 12,
        folder_id: 7,
        uri: "file:///media/movies/a.mkv".into(),
        title: "A".into(),
        artist: Some("Artist".into()),
        album: Some("Album".into()),
        media_kind: MediaKind::Video,
        duration_secs: Some(120.0),
        video_width: Some(1920),
        video_height: Some(1080),
        file_size: Some(42),
        modified_at: Some(1_700_000_000_000),
        scanned_at: 1_700_000_100_000,
    };
    round_trip(&item);

    // Payload from before `video_width` / `video_height` existed.
    let legacy: LibraryItem = serde_json::from_str(
        r#"{
            "id": 12,
            "folder_id": 7,
            "uri": "file:///media/movies/a.mkv",
            "title": "A",
            "artist": null,
            "album": null,
            "media_kind": "video",
            "duration_secs": 120.0,
            "file_size": 42,
            "modified_at": 1700000000000,
            "scanned_at": 1700000100000
        }"#,
    )
    .unwrap();
    assert_eq!(legacy.id, 12);
    assert_eq!(legacy.title, "A");
    assert_eq!(legacy.video_width, None);
    assert_eq!(legacy.video_height, None);

    let empty: LibraryItem = serde_json::from_str("{}").unwrap();
    assert_eq!(empty.media_kind, MediaKind::Video);
    assert_eq!(empty.id, 0);

    let scanned = ScannedMediaItem {
        uri: "file:///media/movies/a.mkv".into(),
        title: "A".into(),
        artist: None,
        album: None,
        media_kind: MediaKind::Video,
        duration_secs: Some(120.0),
        file_size: Some(42),
        modified_at: Some(1_700_000_000_000),
    };
    round_trip(&scanned);
    let fingerprint = ExistingMediaFingerprint {
        file_size: Some(42),
        modified_at: Some(1_700_000_000_000),
    };
    round_trip(&fingerprint);
}

#[test]
fn history_and_resume_models_round_trip_and_accept_legacy_payloads() {
    let history = HistoryEntry {
        uri: "file:///media/a.mkv".into(),
        title: "A".into(),
        duration_secs: 120.0,
        position_secs: 30.0,
        audio_track: Some(1),
        subtitle_track: Some(2),
        secondary_subtitle_track: Some(3),
        play_count: 4,
        updated_at: 1_700_000_000_000,
    };
    round_trip(&history);

    // Pre-P2 history payloads only carried primary tracks.
    let legacy: HistoryEntry = serde_json::from_str(
        r#"{
            "uri": "file:///media/a.mkv",
            "title": "A",
            "duration_secs": 120.0,
            "position_secs": 30.0,
            "audio_track": 1,
            "subtitle_track": 2,
            "play_count": 4,
            "updated_at": 1700000000000
        }"#,
    )
    .unwrap();
    assert_eq!(legacy.uri, history.uri);
    assert_eq!(legacy.secondary_subtitle_track, None);
    assert_eq!(legacy.play_count, 4);

    let empty: HistoryEntry = serde_json::from_str("{}").unwrap();
    assert_eq!(empty.play_count, 0);
    assert!(empty.progress() == 0.0);

    let resume = ResumeEntry {
        uri: "file:///media/a.mkv".into(),
        title: "A".into(),
        duration_secs: 120.0,
        position_secs: 30.0,
        audio_track: Some(1),
        subtitle_track: Some(2),
        secondary_subtitle_track: Some(3),
    };
    round_trip(&resume);
    let legacy_resume: ResumeEntry = serde_json::from_str(
        r#"{"uri":"file:///media/a.mkv","title":"A","duration_secs":120.0,"position_secs":30.0}"#,
    )
    .unwrap();
    assert_eq!(legacy_resume.secondary_subtitle_track, None);
    assert_eq!(legacy_resume.position_secs, 30.0);
}

#[test]
fn playlists_favorites_and_search_models_round_trip() {
    let record = PlaylistRecord {
        id: 3,
        name: "Favorites Mix".into(),
        item_count: 5,
        updated_at: 1_700_000_000_000,
    };
    round_trip(&record);

    let draft = CustomSmartPlaylistDraft {
        name: "Recently Added".into(),
        media_kind: SmartPlaylistMediaKind::Video,
        query: "anime".into(),
        tag: "4K".into(),
        excluded_tags: "cam".into(),
        require_all_tags: true,
        watched: SmartPlaylistWatched::Unwatched,
        resume: SmartPlaylistResume::InProgress,
        min_play_count: Some(1),
        min_duration_secs: Some(60),
        max_duration_secs: Some(3600),
        added_within_days: Some(30),
        sort: SmartPlaylistSort::RecentlyAdded,
        limit: 25,
        folder_ids: vec![1, 2],
        folder_scope: SmartPlaylistFolderScope::Any,
    };
    round_trip(&draft);
    // Legacy payload missing newer rule fields falls back to draft defaults.
    let legacy_draft: CustomSmartPlaylistDraft = serde_json::from_str(
        r#"{"name":"Old","media_kind":"any","query":"","tag":"","excluded_tags":"","require_all_tags":true,"watched":"any","resume":"any","min_play_count":null,"min_duration_secs":null,"max_duration_secs":null,"added_within_days":null,"sort":"recently_added","limit":50}"#,
    )
    .unwrap();
    assert_eq!(legacy_draft.name, "Old");
    assert!(legacy_draft.folder_ids.is_empty());
    assert_eq!(legacy_draft.folder_scope, SmartPlaylistFolderScope::Any);
    let empty_draft: CustomSmartPlaylistDraft = serde_json::from_str("{}").unwrap();
    assert_eq!(empty_draft.limit, 50);

    let saved = CustomSmartPlaylist {
        id: 9,
        name: "Saved".into(),
        media_kind: SmartPlaylistMediaKind::Any,
        query: String::new(),
        tag: String::new(),
        excluded_tags: String::new(),
        require_all_tags: true,
        watched: SmartPlaylistWatched::Any,
        resume: SmartPlaylistResume::Any,
        min_play_count: None,
        min_duration_secs: None,
        max_duration_secs: None,
        added_within_days: None,
        sort: SmartPlaylistSort::Title,
        limit: 50,
        folder_ids: Vec::new(),
        folder_scope: SmartPlaylistFolderScope::All,
        created_at: 1,
        updated_at: 2,
    };
    round_trip(&saved);

    let favorite = FavoriteEntry {
        uri: "file:///media/a.mkv".into(),
        title: "A".into(),
        media_kind: MediaKind::Video,
        added_at: 1_700_000_000_000,
    };
    round_trip(&favorite);

    let hit = GlobalSearchHit {
        kind: GlobalSearchKind::Library,
        title: "A".into(),
        uri: "file:///media/a.mkv".into(),
        subtitle: "Video".into(),
        source: Some(MediaSource::Uri("file:///media/a.mkv".into())),
        playlist_id: Some(3),
        media_kind: Some(MediaKind::Video),
        duration_secs: Some(120.0),
    };
    round_trip(&hit);
    for (kind, expected) in [
        (GlobalSearchKind::Queue, "\"queue\""),
        (GlobalSearchKind::Library, "\"library\""),
        (GlobalSearchKind::Favorite, "\"favorite\""),
        (GlobalSearchKind::History, "\"history\""),
        (GlobalSearchKind::SavedPlaylist, "\"saved_playlist\""),
    ] {
        assert_eq!(serde_json::to_string(&kind).unwrap(), expected);
        let parsed: GlobalSearchKind = serde_json::from_str(expected).unwrap();
        assert_eq!(parsed, kind);
    }
    let legacy_hit: GlobalSearchHit = serde_json::from_str(
        r#"{"kind":"history","title":"A","uri":"file:///media/a.mkv","subtitle":"","source":null}"#,
    )
    .unwrap();
    assert_eq!(legacy_hit.kind, GlobalSearchKind::History);
    assert_eq!(legacy_hit.playlist_id, None);
    assert_eq!(legacy_hit.media_kind, None);
}

#[test]
fn bookmark_and_watch_stats_models_round_trip_and_accept_legacy_payloads() {
    let bookmark = Bookmark {
        id: 4,
        uri: "file:///media/a.mkv".into(),
        position_secs: 42.5,
        label: "Scene".into(),
        created_at: 1_700_000_000_000,
        end_secs: Some(50.0),
        note: "review".into(),
    };
    round_trip(&bookmark);
    // Pre-subtitle-study bookmark payload had no end_secs/note.
    let legacy: Bookmark = serde_json::from_str(
        r#"{"id":4,"uri":"file:///media/a.mkv","position_secs":42.5,"label":"Scene","created_at":1700000000000}"#,
    )
    .unwrap();
    assert_eq!(legacy.end_secs, None);
    assert_eq!(legacy.note, "");
    assert_eq!(legacy.position_secs, 42.5);

    let stats = PlaybackStatsSummary {
        total_watch_secs: 3600.5,
        total_plays: 12,
        unique_items: 8,
        library_videos: 4,
        library_audios: 2,
        favorite_count: 3,
        bookmark_count: 1,
        top_played: vec![TopPlayedItem {
            uri: "file:///media/a.mkv".into(),
            title: "A".into(),
            play_count: 3,
            total_watch_secs: 300.0,
            duration_secs: 120.0,
        }],
    };
    round_trip(&stats);
    let legacy_stats: PlaybackStatsSummary =
        serde_json::from_str(r#"{"total_watch_secs":10.0,"total_plays":2,"unique_items":1}"#)
            .unwrap();
    assert_eq!(legacy_stats.total_watch_secs, 10.0);
    assert!(legacy_stats.top_played.is_empty());
}

#[test]
fn profiles_and_danmaku_config_remain_serde_stable() {
    let profile = PlaybackProfile {
        name: "Anime".into(),
        conditions: ProfileConditions {
            media_kind: Some(MediaKind::Video),
            path_patterns: vec!["*.mkv".into()],
            min_height: Some(1080),
            hdr_only: false,
            network_only: false,
        },
        overrides: ProfileOverrides {
            speed: Some(1.25),
            deband: Some(true),
            ..ProfileOverrides::default()
        },
    };
    round_trip(&profile);
    // `PlaybackProfile` also lives in config.toml; lock TOML round-trip.
    round_trip_toml(&profile);

    let context = ProfileMatchContext {
        media_kind: Some(MediaKind::Audio),
        path: "/media/a.flac".into(),
        height: Some(0),
        hdr: false,
        network: false,
    };
    round_trip(&context);
    let legacy_context: ProfileMatchContext =
        serde_json::from_str(r#"{"media_kind":"audio","path":"/media/a.flac"}"#).unwrap();
    assert_eq!(legacy_context.media_kind, Some(MediaKind::Audio));
    assert!(!legacy_context.hdr);

    let danmaku = DanmakuConfig {
        enabled: true,
        auto_discover: false,
        opacity: 0.7,
        font_scale: 1.2,
        region: DanmakuRegion::TopThird,
        scroll_duration_secs: 6.0,
        blocked_keywords: vec!["spoiler".into()],
    };
    round_trip(&danmaku);
    round_trip_toml(&danmaku);
    let legacy_danmaku: DanmakuConfig = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
    assert!(legacy_danmaku.enabled);
    assert!(legacy_danmaku.auto_discover);
    assert_eq!(legacy_danmaku.region, DanmakuRegion::Half);

    let subtitles = SubtitleConfig::default();
    round_trip(&subtitles);
    let legacy_subtitles: SubtitleConfig =
        serde_json::from_str(r#"{"font_size":40.0,"secondary_font_size":30.0}"#).unwrap();
    assert_eq!(legacy_subtitles.font_size, 40.0);
    assert_eq!(legacy_subtitles.secondary_color, "#FFFFFF");

    // LibrarySortBy is part of the library query DTO surface.
    let sort: LibrarySortBy = serde_json::from_str("\"recently_added\"").unwrap();
    assert_eq!(sort, LibrarySortBy::RecentlyAdded);
    round_trip(&sort);
}
