//! Linux-runnable tests for the pure logic of the Windows System Media
//! Transport Controls provider (`crates/lumina-platform/src/windows/smtc_logic.rs`).

#[path = "../src/windows/smtc_logic.rs"]
mod smtc_logic;

use lumina_core::PlaybackStatus;

// `smtc_logic.rs` refers to `crate::PlatformCommand`; in this integration test
// crate the library enum is re-exported at the crate root to match.
pub use lumina_platform::{LoopStatus, PlatformCommand};

use smtc_logic::{
    SmtcButton, SmtcErrorKind, SmtcMetadata, SmtcPlaybackStatus, SmtcState, SmtcTimeline,
};

fn state() -> SmtcState {
    SmtcState {
        title: "Track".into(),
        artist: Some("Artist".into()),
        album: Some("Album".into()),
        playback_status: SmtcPlaybackStatus::Playing,
        position_secs: 42.5,
        duration_secs: 120.0,
        rate: 1.0,
    }
}

#[test]
fn playback_status_maps_from_shared_enum_and_labels() {
    assert_eq!(
        SmtcPlaybackStatus::from(PlaybackStatus::Playing),
        SmtcPlaybackStatus::Playing
    );
    assert_eq!(
        SmtcPlaybackStatus::from(PlaybackStatus::Paused),
        SmtcPlaybackStatus::Paused
    );
    for status in [
        PlaybackStatus::Stopped,
        PlaybackStatus::Idle,
        PlaybackStatus::Loading,
    ] {
        assert_eq!(
            SmtcPlaybackStatus::from(status),
            SmtcPlaybackStatus::Stopped,
            "{status:?}"
        );
    }

    for label in ["playing", "Playing", " PLAYING ", "playing\n"] {
        assert_eq!(
            SmtcPlaybackStatus::from_label(label),
            SmtcPlaybackStatus::Playing,
            "{label:?}"
        );
    }
    for label in ["paused", "PAUSED", " paused\t"] {
        assert_eq!(
            SmtcPlaybackStatus::from_label(label),
            SmtcPlaybackStatus::Paused,
            "{label:?}"
        );
    }
    for label in [
        "stopped", "Stopped", "idle", "loading", "", "   ", "unknown",
    ] {
        assert_eq!(
            SmtcPlaybackStatus::from_label(label),
            SmtcPlaybackStatus::Stopped,
            "{label:?}"
        );
    }
    assert_eq!(
        SmtcPlaybackStatus::from("paused"),
        SmtcPlaybackStatus::Paused
    );
    assert_eq!(SmtcPlaybackStatus::default(), SmtcPlaybackStatus::Stopped);
    assert_eq!(SmtcPlaybackStatus::Playing.as_label(), "playing");
    assert_eq!(SmtcPlaybackStatus::Paused.as_label(), "paused");
    assert_eq!(SmtcPlaybackStatus::Stopped.as_label(), "stopped");
}

#[test]
fn button_ids_map_to_platform_commands() {
    assert_eq!(smtc_logic::BUTTON_ID_PLAY, 0);
    assert_eq!(smtc_logic::BUTTON_ID_PAUSE, 1);
    assert_eq!(smtc_logic::BUTTON_ID_STOP, 2);
    assert_eq!(smtc_logic::BUTTON_ID_NEXT, 6);
    assert_eq!(smtc_logic::BUTTON_ID_PREVIOUS, 7);

    assert_eq!(
        smtc_logic::command_for_button_id(0),
        Some(PlatformCommand::Play)
    );
    assert_eq!(
        smtc_logic::command_for_button_id(1),
        Some(PlatformCommand::Pause)
    );
    assert_eq!(
        smtc_logic::command_for_button_id(2),
        Some(PlatformCommand::Stop)
    );
    assert_eq!(
        smtc_logic::command_for_button_id(6),
        Some(PlatformCommand::Next)
    );
    assert_eq!(
        smtc_logic::command_for_button_id(7),
        Some(PlatformCommand::Previous)
    );

    assert_eq!(SmtcButton::from_raw_id(0), Some(SmtcButton::Play));
    assert_eq!(SmtcButton::from_raw_id(1), Some(SmtcButton::Pause));
    assert_eq!(SmtcButton::from_raw_id(2), Some(SmtcButton::Stop));
    assert_eq!(SmtcButton::from_raw_id(6), Some(SmtcButton::Next));
    assert_eq!(SmtcButton::from_raw_id(7), Some(SmtcButton::Previous));
    assert_eq!(
        smtc_logic::command_for_button(SmtcButton::TogglePlayPause),
        PlatformCommand::TogglePlayPause
    );

    // Record (3), FastForward (4), Rewind (5), ChannelUp (8), ChannelDown (9)
    // and unknown ids are intentionally unmapped.
    for unsupported in [3, 4, 5, 8, 9, -1, 100] {
        assert_eq!(
            smtc_logic::command_for_button_id(unsupported),
            None,
            "button id {unsupported}"
        );
        assert_eq!(SmtcButton::from_raw_id(unsupported), None);
    }
}

#[test]
fn metadata_is_trimmed_sanitized_and_has_title_fallback() {
    let empty = smtc_logic::sanitize_metadata("", None, None);
    assert_eq!(empty.title, smtc_logic::DEFAULT_TITLE);
    assert_eq!(empty.title, "Lumina Player");
    assert_eq!(empty.artist, None);
    assert_eq!(empty.album, None);

    let whitespace = smtc_logic::sanitize_metadata(" \t\n ", Some("  "), Some("\r\n"));
    assert_eq!(whitespace.title, "Lumina Player");
    assert_eq!(whitespace.artist, None);
    assert_eq!(whitespace.album, None);

    let trimmed =
        smtc_logic::sanitize_metadata("  My Song  ", Some("  Artist  "), Some("  Album  "));
    assert_eq!(
        trimmed,
        SmtcMetadata {
            title: "My Song".into(),
            artist: Some("Artist".into()),
            album: Some("Album".into()),
        }
    );

    // Control characters are replaced with spaces and non-ASCII text survives.
    let sanitized =
        smtc_logic::sanitize_metadata("电\u{0}影\nPart 2", Some("歌手\u{1}"), Some("专辑\t"));
    assert_eq!(sanitized.title, "电 影 Part 2");
    assert_eq!(sanitized.artist.as_deref(), Some("歌手"));
    assert_eq!(sanitized.album.as_deref(), Some("专辑"));

    assert_eq!(smtc_logic::sanitize_text("\u{0}\u{1}\n"), None);
    assert_eq!(
        smtc_logic::sanitize_text("  Hello  ").as_deref(),
        Some("Hello")
    );

    let normalized = SmtcState {
        title: String::new(),
        artist: Some(" ".into()),
        album: None,
        ..SmtcState::default()
    }
    .normalized();
    assert_eq!(normalized.title, "Lumina Player");
    assert_eq!(normalized.artist, None);
    assert_eq!(normalized.album, None);
}

#[test]
fn timeline_converts_and_clamps_position_duration_and_rate() {
    assert_eq!(smtc_logic::TIMESPAN_TICKS_PER_SECOND, 10_000_000);
    assert_eq!(smtc_logic::secs_to_ticks(1.5), 15_000_000);
    assert_eq!(smtc_logic::secs_to_ticks(0.0), 0);
    assert_eq!(smtc_logic::secs_to_ticks(-3.0), 0);
    assert_eq!(smtc_logic::secs_to_ticks(f64::NAN), 0);
    assert_eq!(smtc_logic::secs_to_ticks(f64::INFINITY), 0);
    assert_eq!(smtc_logic::secs_to_ticks(f64::NEG_INFINITY), 0);
    assert_eq!(smtc_logic::secs_to_ticks(f64::MAX), i64::MAX);

    let timeline = smtc_logic::timeline_from(42.5, 120.0);
    assert_eq!(
        timeline,
        SmtcTimeline {
            start_ticks: 0,
            end_ticks: 1_200_000_000,
            min_seek_ticks: 0,
            max_seek_ticks: 1_200_000_000,
            position_ticks: 425_000_000,
        }
    );

    // Position before zero clamps to zero.
    assert_eq!(smtc_logic::timeline_from(-5.0, 120.0).position_ticks, 0);
    // Position past the end clamps to the duration.
    let clamped = smtc_logic::timeline_from(999.0, 120.0);
    assert_eq!(clamped.position_ticks, clamped.end_ticks);
    // Unknown/non-finite/non-positive durations yield an all-zero timeline and
    // zero position.
    for duration in [0.0, -10.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let timeline = smtc_logic::timeline_from(30.0, duration);
        assert_eq!(timeline, SmtcTimeline::default(), "duration {duration:?}");
    }
    // Non-finite positions become zero.
    for position in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            smtc_logic::timeline_from(position, 120.0).position_ticks,
            0,
            "position {position:?}"
        );
    }

    assert_eq!(smtc_logic::sanitize_duration_secs(0.0), 0.0);
    assert_eq!(smtc_logic::sanitize_duration_secs(-1.0), 0.0);
    assert_eq!(smtc_logic::sanitize_duration_secs(f64::NAN), 0.0);
    assert_eq!(smtc_logic::sanitize_duration_secs(120.0), 120.0);
    assert_eq!(smtc_logic::sanitize_position_secs(50.0, 120.0), 50.0);
    assert_eq!(smtc_logic::sanitize_position_secs(500.0, 120.0), 120.0);
    assert_eq!(smtc_logic::sanitize_position_secs(-5.0, 120.0), 0.0);
    assert_eq!(smtc_logic::sanitize_position_secs(5.0, f64::NAN), 0.0);

    assert_eq!(smtc_logic::MIN_PLAYBACK_RATE, 0.25);
    assert_eq!(smtc_logic::MAX_PLAYBACK_RATE, 4.0);
    assert_eq!(smtc_logic::sanitize_rate(1.0), 1.0);
    assert_eq!(smtc_logic::sanitize_rate(1.25), 1.25);
    assert_eq!(smtc_logic::sanitize_rate(0.5), 0.5);
    assert_eq!(smtc_logic::sanitize_rate(0.1), 0.25);
    assert_eq!(smtc_logic::sanitize_rate(10.0), 4.0);
    for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(smtc_logic::sanitize_rate(invalid), 1.0, "{invalid:?}");
    }
}

#[test]
fn state_helpers_normalize_metadata_timeline_and_rate() {
    let unnormalized = SmtcState {
        title: "  ".into(),
        artist: Some("".into()),
        album: Some(" Album ".into()),
        playback_status: SmtcPlaybackStatus::Paused,
        position_secs: 500.0,
        duration_secs: 100.0,
        rate: f64::NAN,
    };
    let normalized = unnormalized.normalized();
    assert_eq!(normalized.title, "Lumina Player");
    assert_eq!(normalized.artist, None);
    assert_eq!(normalized.album.as_deref(), Some("Album"));
    assert_eq!(normalized.position_secs, 100.0);
    assert_eq!(normalized.duration_secs, 100.0);
    assert_eq!(normalized.rate, 1.0);

    let metadata = unnormalized.metadata();
    assert_eq!(metadata.title, "Lumina Player");
    assert_eq!(metadata.album.as_deref(), Some("Album"));
    let timeline = unnormalized.timeline();
    assert_eq!(timeline.end_ticks, 1_000_000_000);
    assert_eq!(timeline.position_ticks, timeline.end_ticks);
}

#[test]
fn artwork_sanitization_normalizes_and_rejects_invalid_values() {
    // Absent, empty, whitespace-only and control-character values are rejected.
    assert_eq!(smtc_logic::sanitize_artwork_url(None), None);
    assert_eq!(smtc_logic::sanitize_artwork_url(Some("")), None);
    assert_eq!(smtc_logic::sanitize_artwork_url(Some("   \t\n")), None);
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("file:///C:/a\n.png")),
        None
    );
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("file:///C:/a b.png")),
        None
    );
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("javascript:alert(1)")),
        None
    );
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("relative\\cover.jpg")),
        None
    );
    let overlong = format!(
        "file:///C:/{}.png",
        "a".repeat(smtc_logic::MAX_ARTWORK_URL_LEN)
    );
    assert_eq!(smtc_logic::sanitize_artwork_url(Some(&overlong)), None);

    // Accepted URIs are trimmed and preserved.
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("  file:///C:/Music/cover%20art.jpg  ")).as_deref(),
        Some("file:///C:/Music/cover%20art.jpg")
    );
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("https://example.com/cover.png")).as_deref(),
        Some("https://example.com/cover.png")
    );
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("HTTP://example.com/cover.png")).as_deref(),
        Some("HTTP://example.com/cover.png")
    );

    // Local Windows drive, UNC and POSIX paths normalize to file:// URIs and
    // are idempotent once normalized.
    let drive =
        smtc_logic::sanitize_artwork_url(Some("C:\\Music\\专辑 #1.png")).expect("drive path");
    assert_eq!(drive, "file:///C:/Music/%E4%B8%93%E8%BE%91%20%231.png");
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some(&drive)).as_deref(),
        Some(drive.as_str())
    );
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("D:/covers/front.jpg")).as_deref(),
        Some("file:///D:/covers/front.jpg")
    );
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("\\\\server\\share\\cover art.jpg")).as_deref(),
        Some("file://server/share/cover%20art.jpg")
    );
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("//server/share/front.jpg")).as_deref(),
        Some("file://server/share/front.jpg")
    );
    assert_eq!(smtc_logic::sanitize_artwork_url(Some("\\\\")), None);
    assert_eq!(
        smtc_logic::sanitize_artwork_url(Some("/home/user/cover art.png")).as_deref(),
        Some("file:///home/user/cover%20art.png")
    );
}

#[test]
fn artwork_change_detection_matches_sanitized_values() {
    assert!(smtc_logic::same_artwork(None, None));
    assert!(smtc_logic::same_artwork(None, Some("")));
    assert!(smtc_logic::same_artwork(None, Some("   \t\n")));
    // Invalid/relative values normalize to None and equal no artwork.
    assert!(smtc_logic::same_artwork(Some(" "), Some("relative.jpg")));
    assert!(smtc_logic::same_artwork(Some("javascript:alert(1)"), None));

    // Setting, changing, or clearing valid artwork is a metadata refresh.
    assert!(!smtc_logic::same_artwork(
        None,
        Some("file:///C:/Music/cover.jpg")
    ));
    assert!(!smtc_logic::same_artwork(
        Some("file:///C:/Music/a.jpg"),
        Some("file:///C:/Music/b.jpg")
    ));
    assert!(!smtc_logic::same_artwork(
        Some("C:\\Music\\cover.jpg"),
        None
    ));

    // Representation-only changes normalize to the same artwork URI.
    assert!(smtc_logic::same_artwork(
        Some("file:///C:/Music/cover.jpg"),
        Some("  file:///C:/Music/cover.jpg  ")
    ));
    assert!(smtc_logic::same_artwork(
        Some("C:\\Music\\cover.jpg"),
        Some("file:///C:/Music/cover.jpg")
    ));
    let normalized = smtc_logic::sanitize_artwork_url(Some("C:\\Music\\cover.jpg"));
    assert!(smtc_logic::same_artwork(
        normalized.as_deref(),
        Some("file:///C:/Music/cover.jpg")
    ));
}

#[test]
fn significant_change_detection_skips_redundant_updates() {
    let base = state();
    assert!(base.same_significant(&base.clone()));

    // Sub-second position drift and small duration/rate jitter are redundant.
    let mut drifted = base.clone();
    drifted.position_secs += 0.5;
    assert!(base.same_significant(&drifted));
    let mut at_threshold = base.clone();
    at_threshold.position_secs += smtc_logic::POSITION_REFRESH_SECS;
    assert!(base.same_significant(&at_threshold));
    let mut duration_jitter = base.clone();
    duration_jitter.duration_secs += 0.0005;
    assert!(base.same_significant(&duration_jitter));
    let mut rate_jitter = base.clone();
    rate_jitter.rate += 0.0005;
    assert!(base.same_significant(&rate_jitter));

    // Seek/forward jumps beyond the refresh threshold are significant.
    let mut seeked = base.clone();
    seeked.position_secs += 1.5;
    assert!(!base.same_significant(&seeked));
    // Metadata, status, duration and meaningful rate changes are significant.
    let mut title = base.clone();
    title.title = "Next Track".into();
    assert!(!base.same_significant(&title));
    let mut artist = base.clone();
    artist.artist = Some("Other Artist".into());
    assert!(!base.same_significant(&artist));
    let mut album_cleared = base.clone();
    album_cleared.album = None;
    assert!(!base.same_significant(&album_cleared));
    let mut paused = base.clone();
    paused.playback_status = SmtcPlaybackStatus::Paused;
    assert!(!base.same_significant(&paused));
    let mut stopped = base.clone();
    stopped.playback_status = SmtcPlaybackStatus::Stopped;
    assert!(!base.same_significant(&stopped));
    let mut duration_changed = base.clone();
    duration_changed.duration_secs += 5.0;
    assert!(!base.same_significant(&duration_changed));
    let mut rate_changed = base.clone();
    rate_changed.rate = 1.5;
    assert!(!base.same_significant(&rate_changed));

    // Sanitization-equivalent states are not significant changes.
    let mut equivalent = base.clone();
    equivalent.title = "  Track  ".into();
    equivalent.artist = Some(" Artist ".into());
    equivalent.album = Some(" Album ".into());
    assert!(base.same_significant(&equivalent));

    let mut empty_artist = base.clone();
    empty_artist.artist = Some("  ".into());
    let mut none_artist = base.clone();
    none_artist.artist = None;
    assert!(empty_artist.same_significant(&none_artist));

    // Unknown/non-finite timeline values normalize to the same state.
    let unknown_nan = SmtcState {
        duration_secs: f64::NAN,
        position_secs: f64::NAN,
        ..base.clone()
    };
    let unknown_zero = SmtcState {
        duration_secs: 0.0,
        position_secs: 0.0,
        ..base.clone()
    };
    assert!(unknown_nan.same_significant(&unknown_zero));

    // Partial comparison helpers isolate metadata/timeline changes.
    assert!(!base.same_metadata(&title));
    assert!(base.same_metadata(&drifted));
    assert!(base.same_timeline(&drifted));
    assert!(base.same_timeline(&title));
    assert!(!base.same_timeline(&duration_changed));
    assert!(!base.same_timeline(&seeked));

    let a = base.normalized();
    let b = drifted.normalized();
    assert!(smtc_logic::same_significant_normalized(&a, &a));
    assert!(smtc_logic::same_significant_normalized(&a, &b));
    assert!(smtc_logic::same_metadata_normalized(&a, &b));
    assert!(smtc_logic::same_timeline_normalized(&a, &b));
    assert!(smtc_logic::same_rate_normalized(&a, &b));
    assert!(!smtc_logic::same_metadata_normalized(
        &a,
        &title.normalized()
    ));
    assert!(!smtc_logic::same_rate_normalized(
        &a,
        &rate_changed.normalized()
    ));
}

#[test]
fn hresult_classification_and_error_formatting() {
    assert_eq!(
        smtc_logic::classify_hresult(0x8004_0154_u32 as i32),
        SmtcErrorKind::ClassNotRegistered
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8007_0005_u32 as i32),
        SmtcErrorKind::AccessDenied
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8004_01F0_u32 as i32),
        SmtcErrorKind::ComNotInitialized
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8001_0106_u32 as i32),
        SmtcErrorKind::ComApartmentMismatch
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8001_010E_u32 as i32),
        SmtcErrorKind::WrongThread
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8000_4002_u32 as i32),
        SmtcErrorKind::NoInterface
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8007_0057_u32 as i32),
        SmtcErrorKind::InvalidArgument
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8007_0578_u32 as i32),
        SmtcErrorKind::InvalidWindow
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8007_000E_u32 as i32),
        SmtcErrorKind::OutOfMemory
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8000_4001_u32 as i32),
        SmtcErrorKind::NotImplemented
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8000_FFFF_u32 as i32),
        SmtcErrorKind::Unexpected
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8000_0013_u32 as i32),
        SmtcErrorKind::Closed
    );
    assert_eq!(
        smtc_logic::classify_hresult(0x8008_0004_u32 as i32),
        SmtcErrorKind::Other
    );
    assert_eq!(smtc_logic::classify_hresult(0), SmtcErrorKind::Other);

    for kind in [
        SmtcErrorKind::ClassNotRegistered,
        SmtcErrorKind::AccessDenied,
        SmtcErrorKind::ComNotInitialized,
        SmtcErrorKind::ComApartmentMismatch,
        SmtcErrorKind::WrongThread,
        SmtcErrorKind::NoInterface,
        SmtcErrorKind::InvalidArgument,
        SmtcErrorKind::InvalidWindow,
        SmtcErrorKind::OutOfMemory,
        SmtcErrorKind::NotImplemented,
        SmtcErrorKind::Unexpected,
        SmtcErrorKind::Closed,
        SmtcErrorKind::Other,
    ] {
        assert!(!kind.label().is_empty());
    }
    assert!(SmtcErrorKind::ComNotInitialized.is_com_apartment_error());
    assert!(SmtcErrorKind::ComApartmentMismatch.is_com_apartment_error());
    assert!(SmtcErrorKind::WrongThread.is_com_apartment_error());
    assert!(!SmtcErrorKind::ClassNotRegistered.is_com_apartment_error());
    assert!(!SmtcErrorKind::AccessDenied.is_com_apartment_error());

    let message = smtc_logic::format_error_message(
        "GetForWindow",
        0x8004_0154_u32 as i32,
        "Class not registered",
    );
    assert!(message.contains("SMTC GetForWindow failed"), "{message}");
    assert!(message.contains("class-not-registered"), "{message}");
    assert!(message.contains("0x80040154"), "{message}");
    assert!(message.contains("Class not registered"), "{message}");

    let without_detail = smtc_logic::format_error_message("start", 0x8007_0005_u32 as i32, "   ");
    assert!(without_detail.contains("access-denied"), "{without_detail}");
    assert!(without_detail.contains("0x80070005"), "{without_detail}");
    assert!(!without_detail.contains("): "), "{without_detail}");
    let empty_context = smtc_logic::format_error_message("  ", 0, "boom");
    assert!(empty_context.starts_with("SMTC failure"), "{empty_context}");
    assert!(empty_context.ends_with(": boom"), "{empty_context}");

    assert!(smtc_logic::is_valid_hwnd(1));
    assert!(smtc_logic::is_valid_hwnd(isize::MAX));
    assert!(!smtc_logic::is_valid_hwnd(0));
}

#[test]
fn p1_playback_and_track_transitions_update_smtc_significantly() {
    let playing = state();
    let mut paused = playing.clone();
    paused.playback_status = SmtcPlaybackStatus::Paused;
    assert!(!playing.same_significant(&paused));
    assert!(playing.same_timeline(&paused));
    assert!(playing.same_metadata(&paused));

    // Positions within the refresh threshold are redundant; seeks beyond it
    // refresh the timeline.
    let mut near = playing.clone();
    near.position_secs += 0.75;
    assert!(playing.same_timeline(&near));
    assert!(playing.same_significant(&near));
    let mut seek = playing.clone();
    seek.position_secs += 1.25;
    assert!(!playing.same_timeline(&seek));
    assert!(!playing.same_significant(&seek));

    // Track switches change metadata and timeline independently.
    let mut next_track = playing.clone();
    next_track.title = "Next Track".into();
    next_track.artist = Some("Next Artist".into());
    next_track.album = None;
    next_track.position_secs = 0.0;
    next_track.duration_secs = 240.0;
    assert!(!playing.same_metadata(&next_track));
    assert!(!playing.same_timeline(&next_track));
    assert!(!playing.same_significant(&next_track));

    // Duration/rate jitter below tolerance is redundant; meaningful changes are
    // significant.
    let mut duration_jitter = playing.clone();
    duration_jitter.duration_secs += 0.0005;
    assert!(playing.same_timeline(&duration_jitter));
    let mut duration_change = playing.clone();
    duration_change.duration_secs += 0.01;
    assert!(!playing.same_timeline(&duration_change));
    let mut rate_jitter = playing.clone();
    rate_jitter.rate += 0.0005;
    assert!(playing.same_significant(&rate_jitter));
    let mut rate_change = playing.clone();
    rate_change.rate = 2.0;
    assert!(!playing.same_significant(&rate_change));
}

#[test]
fn p1_smtc_command_map_covers_all_controls_and_metadata_sanitization() {
    use smtc_logic::SmtcButton;
    assert_eq!(
        smtc_logic::command_for_button(SmtcButton::Play),
        PlatformCommand::Play
    );
    assert_eq!(
        smtc_logic::command_for_button(SmtcButton::Pause),
        PlatformCommand::Pause
    );
    assert_eq!(
        smtc_logic::command_for_button(SmtcButton::TogglePlayPause),
        PlatformCommand::TogglePlayPause
    );
    assert_eq!(
        smtc_logic::command_for_button(SmtcButton::Stop),
        PlatformCommand::Stop
    );
    assert_eq!(
        smtc_logic::command_for_button(SmtcButton::Next),
        PlatformCommand::Next
    );
    assert_eq!(
        smtc_logic::command_for_button(SmtcButton::Previous),
        PlatformCommand::Previous
    );

    // Metadata from local/stream tracks is sanitized without truncating
    // non-ASCII or emoji text; empty optional fields are cleared.
    let meta = smtc_logic::sanitize_metadata("  电影 😀\tPart 2 ", Some("歌手\n"), Some("  "));
    assert_eq!(meta.title, "电影 😀 Part 2");
    assert_eq!(meta.artist.as_deref(), Some("歌手"));
    assert_eq!(meta.album, None);

    // Fractional seconds floor to TimeSpan ticks; seek limits match duration.
    assert_eq!(smtc_logic::secs_to_ticks(0.123456789), 1_234_567);
    assert_eq!(
        smtc_logic::timeline_from(42.0, 120.0).max_seek_ticks,
        1_200_000_000
    );
    assert_eq!(
        SmtcState::default().normalized().title,
        smtc_logic::DEFAULT_TITLE
    );
    assert_eq!(SmtcState::default().timeline(), SmtcTimeline::default());
}

#[test]
fn p2_now_playing_session_metadata_timeline_and_rate_transitions() {
    use smtc_logic::{SmtcPlaybackStatus, SmtcState, SmtcTimeline};

    let idle = SmtcState::default().normalized();
    assert_eq!(idle.title, smtc_logic::DEFAULT_TITLE);
    assert_eq!(idle.playback_status, SmtcPlaybackStatus::Stopped);
    assert_eq!(idle.timeline(), SmtcTimeline::default());

    // Loading/idle states collapse to Stopped with a sanitized fallback title
    // and unknown duration.
    let loading = SmtcState {
        title: "  ".into(),
        duration_secs: f64::NAN,
        ..SmtcState::default()
    }
    .normalized();
    assert_eq!(loading.title, smtc_logic::DEFAULT_TITLE);
    assert_eq!(loading.playback_status, SmtcPlaybackStatus::Stopped);
    assert_eq!(loading.duration_secs, 0.0);

    let track1 = SmtcState {
        title: " 电影 主题曲 ".into(),
        artist: Some("作曲家\n".into()),
        album: Some(" 原声带 ".into()),
        playback_status: SmtcPlaybackStatus::Playing,
        position_secs: 0.0,
        duration_secs: 180.0,
        rate: 1.0,
    }
    .normalized();
    assert_eq!(track1.title, "电影 主题曲");
    assert_eq!(track1.artist.as_deref(), Some("作曲家"));
    assert_eq!(track1.album.as_deref(), Some("原声带"));
    assert!(!idle.same_significant(&track1));
    assert!(!loading.same_significant(&track1));
    assert!(!idle.same_metadata(&track1));
    assert!(!idle.same_timeline(&track1));

    // Sub-second progress is skipped; a seek beyond the refresh threshold
    // refreshes only the timeline, and pausing changes only playback status.
    let mut progressed = track1.clone();
    progressed.position_secs = 0.9;
    assert!(track1.same_timeline(&progressed));
    assert!(track1.same_significant(&progressed));

    let mut seeked = track1.clone();
    seeked.position_secs = 95.25;
    assert!(!track1.same_timeline(&seeked));
    assert!(track1.same_metadata(&seeked));
    assert_eq!(seeked.timeline().position_ticks, 952_500_000);
    assert_eq!(seeked.timeline().max_seek_ticks, 1_800_000_000);

    let mut paused = seeked.clone();
    paused.playback_status = SmtcPlaybackStatus::Paused;
    assert!(!seeked.same_significant(&paused));
    assert!(seeked.same_timeline(&paused));
    assert!(seeked.same_metadata(&paused));

    // Rate changes (including clamping) are significant only for rate.
    let mut fast = paused.clone();
    fast.rate = 1.25;
    assert!(!paused.same_significant(&fast));
    assert!(paused.same_metadata(&fast));
    assert!(paused.same_timeline(&fast));

    let mut resumed = fast.clone();
    resumed.playback_status = SmtcPlaybackStatus::Playing;
    resumed.rate = 4.0;
    assert!(!fast.same_significant(&resumed));
    assert_eq!(resumed.normalized().rate, 4.0);
    assert_eq!(
        SmtcState {
            rate: 10.0,
            ..resumed.clone()
        }
        .normalized()
        .rate,
        4.0
    );
    assert_eq!(
        SmtcState {
            rate: 0.0,
            ..resumed.clone()
        }
        .normalized()
        .rate,
        1.0
    );

    // Switching tracks updates metadata and timeline together.
    let mut next = resumed.clone();
    next.title = "下一首".into();
    next.artist = Some("新歌手".into());
    next.album = None;
    next.position_secs = 0.0;
    next.duration_secs = 240.0;
    next.rate = 1.0;
    assert!(!resumed.same_metadata(&next));
    assert!(!resumed.same_timeline(&next));
    assert!(!resumed.same_significant(&next));

    // Live streams have unknown duration: timeline/all seek ticks stay zero,
    // position resets to zero, but metadata/status updates still apply.
    let stream = SmtcState {
        title: "Live Stream".into(),
        artist: None,
        album: None,
        playback_status: SmtcPlaybackStatus::Playing,
        position_secs: 999.0,
        duration_secs: 0.0,
        rate: 1.0,
    }
    .normalized();
    assert_eq!(stream.position_secs, 0.0);
    assert_eq!(stream.timeline(), SmtcTimeline::default());
    assert!(!next.same_significant(&stream));

    let mut stopped = stream.clone();
    stopped.playback_status = SmtcPlaybackStatus::Stopped;
    assert!(stream.same_metadata(&stopped));
    assert!(stream.same_timeline(&stopped));
    assert!(!stream.same_significant(&stopped));

    // A final stop on an empty state normalizes to the idle baseline.
    let end = SmtcState {
        playback_status: SmtcPlaybackStatus::Stopped,
        position_secs: 0.0,
        duration_secs: 0.0,
        rate: 1.0,
        ..SmtcState::default()
    }
    .normalized();
    assert_eq!(end, idle);
    assert!(idle.same_significant(&end));
}

#[test]
fn p3_smtc_media_type_and_system_change_handlers_map_to_platform_commands() {
    use smtc_logic::{
        AUTO_REPEAT_MODE_LIST, AUTO_REPEAT_MODE_NONE, AUTO_REPEAT_MODE_TRACK,
        command_for_auto_repeat_mode, command_for_position_ticks, command_for_rate_change,
        command_for_shuffle_enabled, micros_from_ticks,
    };

    assert_eq!(
        smtc_logic::SmtcMediaType::default(),
        smtc_logic::SmtcMediaType::Music
    );
    assert_eq!(smtc_logic::SmtcMediaType::Music.as_label(), "music");
    assert_eq!(smtc_logic::SmtcMediaType::Video.as_label(), "video");

    // Requested SMTC positions are TimeSpan ticks (100 ns); shared seek
    // commands are track-relative microseconds with negative values clamped.
    assert_eq!(smtc_logic::TIMESPAN_TICKS_PER_SECOND, 10_000_000);
    assert_eq!(micros_from_ticks(10_000_000), 1_000_000);
    assert_eq!(micros_from_ticks(12_345_678), 1_234_567);
    assert_eq!(micros_from_ticks(9), 0);
    assert_eq!(micros_from_ticks(0), 0);
    assert_eq!(micros_from_ticks(-100), 0);
    assert_eq!(
        command_for_position_ticks(12_500_000),
        PlatformCommand::SetPositionMicros(1_250_000)
    );
    assert_eq!(
        command_for_position_ticks(0),
        PlatformCommand::SetPositionMicros(0)
    );

    // Requested playback rates reuse the shared sanitizer/clamp bounds.
    assert_eq!(command_for_rate_change(1.5), PlatformCommand::SetRate(1.5));
    assert_eq!(command_for_rate_change(0.1), PlatformCommand::SetRate(0.25));
    assert_eq!(command_for_rate_change(99.0), PlatformCommand::SetRate(4.0));
    assert_eq!(
        command_for_rate_change(f64::NAN),
        PlatformCommand::SetRate(1.0)
    );

    assert_eq!(
        command_for_shuffle_enabled(true),
        PlatformCommand::SetShuffle(true)
    );
    assert_eq!(
        command_for_shuffle_enabled(false),
        PlatformCommand::SetShuffle(false)
    );

    assert_eq!(AUTO_REPEAT_MODE_NONE, 0);
    assert_eq!(AUTO_REPEAT_MODE_TRACK, 1);
    assert_eq!(AUTO_REPEAT_MODE_LIST, 2);
    assert_eq!(
        command_for_auto_repeat_mode(AUTO_REPEAT_MODE_NONE),
        Some(PlatformCommand::SetLoopStatus(LoopStatus::None))
    );
    assert_eq!(
        command_for_auto_repeat_mode(AUTO_REPEAT_MODE_TRACK),
        Some(PlatformCommand::SetLoopStatus(LoopStatus::Track))
    );
    assert_eq!(
        command_for_auto_repeat_mode(AUTO_REPEAT_MODE_LIST),
        Some(PlatformCommand::SetLoopStatus(LoopStatus::Playlist))
    );
    assert_eq!(command_for_auto_repeat_mode(3), None);
    assert_eq!(command_for_auto_repeat_mode(-1), None);

    // Video subtitles prefer artist, fall back to album and yield an empty
    // string when absent so the SMTC write clears stale subtitle text.
    assert_eq!(
        smtc_logic::video_subtitle_text(Some("艺术家"), Some("专辑")),
        "艺术家"
    );
    assert_eq!(smtc_logic::video_subtitle_text(None, Some("专辑")), "专辑");
    assert_eq!(smtc_logic::video_subtitle_text(None, None), "");
    assert_eq!(smtc_logic::video_subtitle_text(Some(""), None), "");
}
