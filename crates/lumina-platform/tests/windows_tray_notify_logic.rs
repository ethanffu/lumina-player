//! Linux-runnable tests for the pure logic of the Windows tray and balloon
//! notification modules (`tray_logic.rs` and `notify_logic.rs`).

#[path = "../src/windows/notify_logic.rs"]
mod notify_logic;

#[path = "../src/windows/tray_logic.rs"]
mod tray_logic;

#[test]
fn tray_menu_ids_map_to_actions_and_platform_neutral_commands() {
    let entries = tray_logic::tray_menu_entries();
    assert_eq!(
        entries.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5]
    );
    assert_eq!(
        entries
            .iter()
            .map(|(_, action)| *action)
            .collect::<Vec<_>>(),
        vec![
            tray_logic::TrayAction::ShowHide,
            tray_logic::TrayAction::PlayPause,
            tray_logic::TrayAction::Next,
            tray_logic::TrayAction::Previous,
            tray_logic::TrayAction::Quit,
        ]
    );
    for (menu_id, action) in entries {
        assert_eq!(tray_logic::tray_action_for_menu_id(menu_id), Some(action));
        assert_eq!(action.menu_id(), menu_id);
        assert!(!action.label().trim().is_empty());
    }
    assert_eq!(tray_logic::TrayAction::ShowHide.label(), "Show / Hide");
    assert_eq!(tray_logic::TrayAction::PlayPause.label(), "Play / Pause");
    assert_eq!(tray_logic::TrayAction::Next.label(), "Next");
    assert_eq!(tray_logic::TrayAction::Previous.label(), "Previous");
    assert_eq!(tray_logic::TrayAction::Quit.label(), "Quit");
    assert_eq!(tray_logic::tray_action_for_menu_id(0), None);
    assert_eq!(tray_logic::tray_action_for_menu_id(999), None);

    use tray_logic::{TrayAction, TrayMenuCommand};
    assert_eq!(
        TrayAction::ShowHide.menu_command(),
        TrayMenuCommand::ToggleWindow
    );
    assert_eq!(
        TrayAction::PlayPause.menu_command(),
        TrayMenuCommand::TogglePlayPause
    );
    assert_eq!(TrayAction::Next.menu_command(), TrayMenuCommand::Next);
    assert_eq!(
        TrayAction::Previous.menu_command(),
        TrayMenuCommand::Previous
    );
    assert_eq!(TrayAction::Quit.menu_command(), TrayMenuCommand::Quit);

    assert_eq!(tray_logic::TRAY_ICON_ID, 1);
    assert_eq!(tray_logic::tray_menu_entries().len(), 5);
    assert_ne!(tray_logic::WM_TRAY_CALLBACK, tray_logic::WM_TRAY_UPDATE);
    assert_ne!(tray_logic::WM_TRAY_UPDATE, tray_logic::WM_TRAY_SHUTDOWN);
}

#[test]
fn tray_labels_follow_visibility_playback_and_locale() {
    let mut state = tray_logic::TrayState::default();
    assert!(state.visible);
    assert!(!state.playing);
    assert_eq!(state.action_label(tray_logic::TrayAction::ShowHide), "Hide");
    assert_eq!(
        state.action_label(tray_logic::TrayAction::PlayPause),
        "Play"
    );
    assert_eq!(state.action_label(tray_logic::TrayAction::Next), "Next");
    assert_eq!(
        state.action_label(tray_logic::TrayAction::Previous),
        "Previous"
    );
    assert_eq!(state.action_label(tray_logic::TrayAction::Quit), "Quit");

    state.visible = false;
    state.playing = true;
    assert_eq!(state.action_label(tray_logic::TrayAction::ShowHide), "Show");
    assert_eq!(
        state.action_label(tray_logic::TrayAction::PlayPause),
        "Pause"
    );

    state.labels = tray_logic::TrayLabels {
        show: "显示".into(),
        hide: "隐藏".into(),
        play: "播放".into(),
        pause: "暂停".into(),
        next: "下一首".into(),
        previous: "上一首".into(),
        quit: "退出".into(),
        tooltip_title: "流明播放器".into(),
        tooltip_description: "媒体播放器".into(),
    };
    state.visible = true;
    state.playing = false;
    assert_eq!(state.action_label(tray_logic::TrayAction::ShowHide), "隐藏");
    assert_eq!(
        state.action_label(tray_logic::TrayAction::PlayPause),
        "播放"
    );
    assert_eq!(state.action_label(tray_logic::TrayAction::Quit), "退出");
}

#[test]
fn tooltip_fields_mirror_linux_fallback_and_localization() {
    let labels = tray_logic::TrayLabels::default();
    assert_eq!(
        tray_logic::tooltip_fields(
            "  Live Song  ",
            Some(" Radio Artist "),
            Some(" Station Album "),
            &labels
        ),
        (
            "Live Song".to_string(),
            "Radio Artist · Station Album".to_string()
        )
    );
    assert_eq!(
        tray_logic::tooltip_fields("Live Song", Some("Artist"), Some("  "), &labels),
        ("Live Song".to_string(), "Artist".to_string())
    );
    assert_eq!(
        tray_logic::tooltip_fields("Live Song", None, None, &labels),
        ("Live Song".to_string(), "Media player".to_string())
    );
    assert_eq!(
        tray_logic::tooltip_fields("  ", None, None, &labels),
        ("Lumina Player".to_string(), "Media player".to_string())
    );

    let zh = tray_logic::TrayLabels {
        tooltip_title: "流明播放器".into(),
        tooltip_description: "媒体播放器".into(),
        ..tray_logic::TrayLabels::default()
    };
    assert_eq!(
        tray_logic::tooltip_fields("  ", None, None, &zh),
        ("流明播放器".to_string(), "媒体播放器".to_string())
    );
    assert_eq!(
        tray_logic::tooltip_fields("Live Song", None, None, &zh),
        ("Live Song".to_string(), "媒体播放器".to_string())
    );
}

#[test]
fn tooltip_formatting_and_truncation_respect_win32_limit() {
    assert_eq!(tray_logic::TOOLTIP_BUFFER_LEN, 128);
    assert_eq!(tray_logic::TOOLTIP_MAX_UTF16_UNITS, 127);

    let state = tray_logic::TrayState {
        tooltip_title: "Title".into(),
        tooltip_description: "Artist · Album".into(),
        ..tray_logic::TrayState::default()
    };
    assert_eq!(tray_logic::format_tooltip(&state), "Title\nArtist · Album");

    let title_only = tray_logic::TrayState {
        tooltip_title: "Title".into(),
        tooltip_description: "  ".into(),
        ..tray_logic::TrayState::default()
    };
    assert_eq!(tray_logic::format_tooltip(&title_only), "Title");

    let long = "a".repeat(200);
    let wide = tray_logic::truncate_tooltip_wide(&long);
    assert_eq!(wide.len(), 128);
    assert_eq!(wide[127], 0);
    assert!(wide[..127].iter().all(|unit| *unit == u16::from(b'a')));

    // Surrogate pairs must not be split at the 127-code-unit boundary.
    let emoji = "😀".repeat(80);
    let wide = tray_logic::truncate_tooltip_wide(&emoji);
    assert_eq!(wide.len(), 127); // 63 whole emoji pairs (126 units) + NUL.
    assert_eq!(*wide.last().unwrap(), 0);
    for pair in wide[..126].as_chunks::<2>().0 {
        assert_eq!(*pair, [0xD83D, 0xDE00]);
    }

    // Embedded NULs are dropped so the tooltip cannot terminate early.
    let wide = tray_logic::truncate_tooltip_wide("a\0b");
    assert_eq!(wide, vec![u16::from(b'a'), u16::from(b'b'), 0]);
    assert_eq!(tray_logic::truncate_tooltip_wide(""), vec![0]);

    let long_state = tray_logic::TrayState {
        tooltip_title: "t".repeat(100),
        tooltip_description: "d".repeat(100),
        ..tray_logic::TrayState::default()
    };
    assert_eq!(tray_logic::tooltip_wide(&long_state).len(), 128);
}

#[test]
fn icon_operation_state_diff_adds_modifies_deletes_and_ignores_menu_only_changes() {
    use tray_logic::{TrayIconOperation, TrayState, decide_icon_operation};

    let initial = TrayState::default();
    assert_eq!(decide_icon_operation(None, None), TrayIconOperation::None);
    assert_eq!(
        decide_icon_operation(None, Some(&initial)),
        TrayIconOperation::Add
    );
    assert_eq!(
        decide_icon_operation(Some(&initial), None),
        TrayIconOperation::Delete
    );
    assert_eq!(
        decide_icon_operation(Some(&initial), Some(&initial.clone())),
        TrayIconOperation::None
    );

    // Menu-only changes do not require a shell icon call; the menu is rebuilt
    // from current state when opened.
    let mut menu_only = initial.clone();
    menu_only.visible = false;
    menu_only.playing = true;
    menu_only.labels.next = "下一首".into();
    assert_eq!(
        decide_icon_operation(Some(&initial), Some(&menu_only)),
        TrayIconOperation::None
    );

    let mut tooltip_title = initial.clone();
    tooltip_title.tooltip_title = "Song".into();
    assert_eq!(
        decide_icon_operation(Some(&initial), Some(&tooltip_title)),
        TrayIconOperation::Modify
    );

    let mut tooltip_description = initial.clone();
    tooltip_description.tooltip_description = "Artist".into();
    assert_eq!(
        decide_icon_operation(Some(&initial), Some(&tooltip_description)),
        TrayIconOperation::Modify
    );
}

#[test]
fn track_notification_payload_matches_linux_semantics() {
    let payload =
        notify_logic::format_track_notification("  Movie  ", Some("Artist"), Some("Album"));
    assert_eq!(payload.app_name, "Lumina Player");
    assert_eq!(payload.summary, "Movie");
    assert_eq!(payload.body, "Artist · Album");
    assert_eq!(payload.icon, "lumina-player");
    assert_eq!(payload.timeout_ms, 3000);
    assert_eq!(payload.image_path, None);

    let only_artist = notify_logic::format_track_notification("Song", Some("Artist"), Some("  "));
    assert_eq!(only_artist.body, "Artist");

    let only_album = notify_logic::format_track_notification("Song", None, Some("Album"));
    assert_eq!(only_album.body, "Album");

    let fallback = notify_logic::format_track_notification("   ", None, None);
    assert_eq!(fallback.summary, "Lumina Player");
    assert_eq!(fallback.body, "Now playing");
    assert_eq!(fallback.app_name, "Lumina Player");

    let empty_fallback =
        notify_logic::format_track_notification_with_fallback("Song", None, None, "  ", None);
    assert_eq!(empty_fallback.body, "Now playing");
}

#[test]
fn localized_fallback_and_artwork_are_preserved_for_toast_and_omitted_from_balloon() {
    let payload = notify_logic::format_track_notification_with_fallback(
        "Song",
        None,
        None,
        "正在播放",
        Some(" /tmp/cover.png "),
    );
    assert_eq!(payload.body, "正在播放");
    assert_eq!(payload.image_path.as_deref(), Some("/tmp/cover.png"));
    assert_eq!(
        notify_logic::TOAST_APP_ID,
        "io.github.ethanffu.luminaplayer"
    );
    // Capability honesty: the current unpackaged default path is balloons (no
    // artwork); only the ToastGeneric XML builder supports artwork when a
    // registered toast path is selected.
    const { assert!(!notify_logic::ARTWORK_PATH_SUPPORTED) };
    const { assert!(notify_logic::TOAST_ARTWORK_XML_SUPPORTED) };
    const { assert!(!notify_logic::BALLOON_ARTWORK_PATH_SUPPORTED) };

    // The WinRT toast XML embeds the normalized artwork URI when built.
    let xml = notify_logic::toast_xml(&payload);
    assert!(xml.contains("<text>正在播放</text>"));
    assert!(xml.contains("<image placement=\"appLogoOverride\" src=\"file:///tmp/cover.png\"/>"));

    // Win32 balloon text never embeds the artwork path.
    let wide_body = notify_logic::balloon_body_wide(&payload);
    let body = String::from_utf16_lossy(&wide_body[..wide_body.len() - 1]);
    assert_eq!(body, "正在播放");
    assert!(!body.contains("/tmp/cover.png"));

    let blank_art = notify_logic::format_track_notification_with_fallback(
        "Song",
        Some("Artist"),
        None,
        "正在播放",
        Some("   "),
    );
    assert_eq!(blank_art.image_path, None);
    let blank_xml = notify_logic::toast_xml(&blank_art);
    assert!(!blank_xml.contains("<image "));
}

#[test]
fn toast_path_is_gated_on_com_and_registered_app_user_model_id() {
    assert!(!notify_logic::should_attempt_toast(false, false));
    assert!(!notify_logic::should_attempt_toast(false, true));
    assert!(!notify_logic::should_attempt_toast(true, false));
    assert!(notify_logic::should_attempt_toast(true, true));

    assert!(notify_logic::matches_app_user_model_id(
        Some("io.github.ethanffu.luminaplayer"),
        "io.github.ethanffu.luminaplayer"
    ));
    assert!(notify_logic::matches_app_user_model_id(
        Some("  io.github.ethanffu.luminaplayer  "),
        "io.github.ethanffu.luminaplayer"
    ));
    for registered in [
        None,
        Some(""),
        Some("   "),
        Some("io.github.ethanffu.luminaplayer.other"),
        Some("io.github.ethanffu.luminaplaye"),
    ] {
        assert!(
            !notify_logic::matches_app_user_model_id(registered, "io.github.ethanffu.luminaplayer"),
            "{registered:?}"
        );
    }
    assert!(!notify_logic::matches_app_user_model_id(
        Some("io.github.ethanffu.luminaplayer"),
        ""
    ));

    // Only the active toast generation may schedule a balloon fallback;
    // zero means no active toast and stale/replaced failures are ignored.
    assert!(notify_logic::should_schedule_failed_fallback(1, 1));
    assert!(notify_logic::should_schedule_failed_fallback(7, 7));
    assert!(!notify_logic::should_schedule_failed_fallback(0, 0));
    assert!(!notify_logic::should_schedule_failed_fallback(1, 2));
    assert!(!notify_logic::should_schedule_failed_fallback(2, 0));
}

#[test]
fn toast_xml_escapes_metadata_and_normalizes_supported_artwork_uris() {
    let payload = notify_logic::format_track_notification_with_fallback(
        "Rock & <Roll>",
        Some("A \"B\" 'C'"),
        None,
        "Now playing",
        Some("C:\\Music\\专辑 #1.png"),
    );
    let xml = notify_logic::toast_xml(&payload);
    assert!(xml.contains("<text>Rock &amp; &lt;Roll&gt;</text>"));
    assert!(xml.contains("<text>A &quot;B&quot; &apos;C&apos;</text>"));
    assert!(xml.contains("src=\"file:///C:/Music/%E4%B8%93%E8%BE%91%20%231.png\""));
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>"));
    assert!(xml.ends_with("</binding></visual></toast>"));

    assert_eq!(
        notify_logic::toast_artwork_uri(Some(r"  \\server\share\cover art.jpg  ")).as_deref(),
        Some("file://server/share/cover%20art.jpg")
    );
    assert_eq!(
        notify_logic::toast_artwork_uri(Some("/home/user/cover art.png")).as_deref(),
        Some("file:///home/user/cover%20art.png")
    );
    assert_eq!(
        notify_logic::toast_artwork_uri(Some("  file:///C:/a%20b.png  ")).as_deref(),
        Some("file:///C:/a%20b.png")
    );
    assert_eq!(
        notify_logic::toast_artwork_uri(Some("https://example.com/cover.png")).as_deref(),
        Some("https://example.com/cover.png")
    );
    assert_eq!(
        notify_logic::toast_artwork_uri(Some("HTTP://example.com/cover.png")).as_deref(),
        Some("HTTP://example.com/cover.png")
    );

    for invalid in [
        Some("relative\\cover.jpg"),
        Some("javascript:alert(1)"),
        Some("file:///C:/a b.png"),
        Some("file:///C:/a\n.png"),
        Some("   "),
        None,
    ] {
        assert_eq!(
            notify_logic::toast_artwork_uri(invalid),
            None,
            "{invalid:?}"
        );
        let payload = notify_logic::format_track_notification_with_fallback(
            "Song",
            Some("Artist"),
            None,
            "Now playing",
            invalid,
        );
        assert!(!notify_logic::toast_xml(&payload).contains("<image "));
    }

    let overlong = format!(
        "file:///C:/{}.png",
        "a".repeat(notify_logic::MAX_TOAST_ARTWORK_URI_LEN)
    );
    assert_eq!(notify_logic::toast_artwork_uri(Some(&overlong)), None);

    // Illegal XML control characters are dropped before XML escaping.
    let control = notify_logic::format_track_notification("Bad\u{0007}Title", None, None);
    let xml = notify_logic::toast_xml(&control);
    assert!(!xml.contains('\u{0007}'));
    assert!(xml.contains("<text>BadTitle</text>"));
}

#[test]
fn balloon_title_and_body_truncate_to_win32_buffer_limits() {
    assert_eq!(notify_logic::BALLOON_TITLE_BUFFER_LEN, 64);
    assert_eq!(notify_logic::BALLOON_BODY_BUFFER_LEN, 256);
    assert_eq!(notify_logic::BALLOON_TITLE_MAX_UTF16_UNITS, 63);
    assert_eq!(notify_logic::BALLOON_BODY_MAX_UTF16_UNITS, 255);

    let long_title = notify_logic::format_track_notification(&"T".repeat(200), None, None);
    let wide_title = notify_logic::balloon_title_wide(&long_title);
    assert_eq!(wide_title.len(), 64);
    assert_eq!(wide_title[63], 0);

    let long_body = notify_logic::format_track_notification("Song", Some(&"A".repeat(300)), None);
    let wide_body = notify_logic::balloon_body_wide(&long_body);
    assert_eq!(wide_body.len(), 256);
    assert_eq!(wide_body[255], 0);

    // Boundary surrogate pairs are kept intact.
    let emoji_title = notify_logic::format_track_notification(&"😀".repeat(80), None, None);
    let wide_title = notify_logic::balloon_title_wide(&emoji_title);
    assert_eq!(wide_title.len(), 63); // 31 whole emoji pairs (62 units) + NUL.
    assert_eq!(*wide_title.last().unwrap(), 0);
    for pair in wide_title[..62].as_chunks::<2>().0 {
        assert_eq!(*pair, [0xD83D, 0xDE00]);
    }
}

#[test]
fn p1_tray_actions_and_icon_lifecycle_drive_runtime_updates() {
    use tray_logic::{TrayAction, TrayIconOperation, TrayState, decide_icon_operation};

    // Every tray action has a distinct menu id and its dynamic label follows
    // both window visibility and playback state.
    let actions = [
        TrayAction::ShowHide,
        TrayAction::PlayPause,
        TrayAction::Next,
        TrayAction::Previous,
        TrayAction::Quit,
    ];
    let ids: Vec<u32> = actions.iter().map(|action| action.menu_id()).collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), actions.len());

    let mut state = TrayState::default();
    assert_eq!(state.action_label(TrayAction::ShowHide), "Hide");
    assert_eq!(state.action_label(TrayAction::PlayPause), "Play");
    state.playing = true;
    state.visible = false;
    assert_eq!(state.action_label(TrayAction::ShowHide), "Show");
    assert_eq!(state.action_label(TrayAction::PlayPause), "Pause");

    // Runtime state transitions: add on first update, modify only when the
    // tooltip changes, ignore menu-only changes, delete when the service stops,
    // and re-add after an Explorer restart.
    let initial = TrayState::default();
    assert_eq!(
        decide_icon_operation(None, Some(&initial)),
        TrayIconOperation::Add
    );
    let mut playing = initial.clone();
    playing.playing = true;
    assert_eq!(
        decide_icon_operation(Some(&initial), Some(&playing)),
        TrayIconOperation::None
    );
    let mut with_track = playing.clone();
    with_track.tooltip_title = "New Track".into();
    with_track.tooltip_description = "Artist".into();
    assert_eq!(
        decide_icon_operation(Some(&playing), Some(&with_track)),
        TrayIconOperation::Modify
    );
    assert_eq!(
        decide_icon_operation(Some(&with_track), Some(&with_track)),
        TrayIconOperation::None
    );
    assert_eq!(
        decide_icon_operation(Some(&with_track), None),
        TrayIconOperation::Delete
    );
    assert_eq!(
        decide_icon_operation(None, Some(&with_track)),
        TrayIconOperation::Add
    );
}

#[test]
fn p1_tooltips_and_notifications_handle_localized_and_long_track_metadata() {
    let zh = tray_logic::TrayLabels {
        tooltip_title: "流明播放器".into(),
        tooltip_description: "媒体播放器".into(),
        ..tray_logic::TrayLabels::default()
    };
    let (title, description) =
        tray_logic::tooltip_fields(" 歌曲 ", Some(" 歌手 "), Some("专辑"), &zh);
    assert_eq!(
        (title.as_str(), description.as_str()),
        ("歌曲", "歌手 · 专辑")
    );
    let state = tray_logic::TrayState {
        tooltip_title: "歌曲".into(),
        tooltip_description: "歌手 · 专辑".into(),
        labels: zh,
        ..tray_logic::TrayState::default()
    };
    let tooltip = tray_logic::tooltip_wide(&state);
    assert_eq!(*tooltip.last().unwrap(), 0);
    assert!(tooltip.len() <= tray_logic::TOOLTIP_BUFFER_LEN);
    assert_eq!(
        String::from_utf16_lossy(&tooltip[..tooltip.len() - 1]),
        "歌曲\n歌手 · 专辑"
    );

    let payload = notify_logic::format_track_notification_with_fallback(
        " 歌曲 ",
        Some("歌手"),
        Some("专辑"),
        "正在播放",
        Some(r"C:\Music\cover.jpg"),
    );
    assert_eq!(payload.summary, "歌曲");
    assert_eq!(payload.body, "歌手 · 专辑");
    assert_eq!(payload.image_path.as_deref(), Some(r"C:\Music\cover.jpg"));
    let title_wide = notify_logic::balloon_title_wide(&payload);
    let body_wide = notify_logic::balloon_body_wide(&payload);
    assert_eq!(*title_wide.last().unwrap(), 0);
    assert_eq!(*body_wide.last().unwrap(), 0);
    assert_eq!(
        String::from_utf16_lossy(&title_wide[..title_wide.len() - 1]),
        "歌曲"
    );
    assert_eq!(
        String::from_utf16_lossy(&body_wide[..body_wide.len() - 1]),
        "歌手 · 专辑"
    );

    // Embedded NULs are stripped from balloon text so notifications cannot
    // terminate early.
    let nul = notify_logic::format_track_notification("A\0B", None, None);
    let nul_wide = notify_logic::balloon_title_wide(&nul);
    assert_eq!(
        String::from_utf16_lossy(&nul_wide[..nul_wide.len() - 1]),
        "AB"
    );
}

#[test]
fn p2_localized_tray_state_track_changes_and_balloon_limits() {
    use tray_logic::{TrayAction, TrayIconOperation, TrayLabels, TrayState, decide_icon_operation};

    let en = TrayLabels::default();
    let zh = TrayLabels {
        show: "显示".into(),
        hide: "隐藏".into(),
        play: "播放".into(),
        pause: "暂停".into(),
        next: "下一首".into(),
        previous: "上一首".into(),
        quit: "退出".into(),
        tooltip_title: "流明播放器".into(),
        tooltip_description: "媒体播放器".into(),
    };

    // Switching locale updates dynamic menu labels and the fallback tooltip;
    // the shell icon still needs a MODIFY only because the tooltip changed.
    let (title, description) = tray_logic::tooltip_fields("", None, None, &en);
    let en_state = TrayState {
        visible: true,
        playing: false,
        tooltip_title: title,
        tooltip_description: description,
        labels: en.clone(),
    };
    let (zh_title, zh_description) = tray_logic::tooltip_fields("", None, None, &zh);
    let zh_state = TrayState {
        visible: true,
        playing: false,
        tooltip_title: zh_title,
        tooltip_description: zh_description,
        labels: zh.clone(),
    };
    assert_eq!(en_state.action_label(TrayAction::ShowHide), "Hide");
    assert_eq!(en_state.action_label(TrayAction::PlayPause), "Play");
    assert_eq!(zh_state.action_label(TrayAction::ShowHide), "隐藏");
    assert_eq!(zh_state.action_label(TrayAction::PlayPause), "播放");
    assert_eq!(
        decide_icon_operation(Some(&en_state), Some(&zh_state)),
        TrayIconOperation::Modify
    );

    // Track metadata updates the tooltip and notification while menu-only
    // hide/show and playback label changes keep the icon untouched.
    let (song_title, song_description) =
        tray_logic::tooltip_fields(" 夜曲 ", Some("歌手"), Some("专辑"), &zh);
    let playing = TrayState {
        visible: true,
        playing: true,
        tooltip_title: song_title,
        tooltip_description: song_description,
        labels: zh.clone(),
    };
    assert_eq!(playing.action_label(TrayAction::ShowHide), "隐藏");
    assert_eq!(playing.action_label(TrayAction::PlayPause), "暂停");
    assert_eq!(
        decide_icon_operation(Some(&zh_state), Some(&playing)),
        TrayIconOperation::Modify
    );
    let mut hidden = playing.clone();
    hidden.visible = false;
    hidden.playing = false;
    assert_eq!(
        decide_icon_operation(Some(&playing), Some(&hidden)),
        TrayIconOperation::None
    );
    assert_eq!(hidden.action_label(TrayAction::ShowHide), "显示");
    assert_eq!(hidden.action_label(TrayAction::PlayPause), "播放");

    // Clearing playback returns to localized fallback tooltip text.
    let (clear_title, clear_description) = tray_logic::tooltip_fields("  ", None, None, &zh);
    let cleared = TrayState {
        visible: false,
        playing: false,
        tooltip_title: clear_title,
        tooltip_description: clear_description,
        labels: zh.clone(),
    };
    assert_eq!(
        decide_icon_operation(Some(&hidden), Some(&cleared)),
        TrayIconOperation::Modify
    );

    // Long mixed CJK/emoji metadata is truncated to the Win32 tooltip and
    // balloon buffers without splitting a UTF-16 surrogate pair.
    let long_title = format!("{}😀{}", "A".repeat(62), "B".repeat(40));
    let long_artist = "艺术家".repeat(80);
    let long_album = "专辑".repeat(80);
    let (long_title, long_description) =
        tray_logic::tooltip_fields(&long_title, Some(&long_artist), Some(&long_album), &zh);
    let long_state = TrayState {
        visible: true,
        playing: true,
        tooltip_title: long_title,
        tooltip_description: long_description,
        labels: zh,
    };
    let tooltip = tray_logic::tooltip_wide(&long_state);
    assert_eq!(tooltip.len(), tray_logic::TOOLTIP_BUFFER_LEN);
    assert_eq!(*tooltip.last().unwrap(), 0);
    let tooltip_text = String::from_utf16(&tooltip[..tooltip.len() - 1])
        .expect("tooltip truncation must keep valid UTF-16");
    assert!(tooltip_text.starts_with("AAAA"), "{tooltip_text:?}");

    let payload = notify_logic::format_track_notification_with_fallback(
        &format!("{}😀{}", "A".repeat(62), "B".repeat(40)),
        Some(&long_artist),
        Some(&long_album),
        "正在播放",
        Some(r"C:\Music\cover.jpg"),
    );
    let title_wide = notify_logic::balloon_title_wide(&payload);
    let body_wide = notify_logic::balloon_body_wide(&payload);
    // 62 ASCII code units + the 2-unit surrogate pair exceed the 63-unit title
    // limit, so truncation stops before the emoji.
    assert_eq!(title_wide.len(), 63);
    assert_eq!(*title_wide.last().unwrap(), 0);
    let title_text = String::from_utf16(&title_wide[..title_wide.len() - 1])
        .expect("balloon title truncation must keep valid UTF-16");
    assert_eq!(title_text, "A".repeat(62));
    assert_eq!(body_wide.len(), notify_logic::BALLOON_BODY_BUFFER_LEN);
    assert_eq!(*body_wide.last().unwrap(), 0);
    let body_text = String::from_utf16(&body_wide[..body_wide.len() - 1])
        .expect("balloon body truncation must keep valid UTF-16");
    assert!(body_text.starts_with("艺术家"));
    assert_eq!(payload.image_path.as_deref(), Some(r"C:\Music\cover.jpg"));
    const { assert!(!notify_logic::ARTWORK_PATH_SUPPORTED) };
    const { assert!(notify_logic::TOAST_ARTWORK_XML_SUPPORTED) };
    const { assert!(!notify_logic::BALLOON_ARTWORK_PATH_SUPPORTED) };
    assert!(!body_text.contains("cover.jpg"));
    assert!(notify_logic::toast_xml(&payload).contains("src=\"file:///C:/Music/cover.jpg\""));
}

#[test]
fn p3_taskbar_created_registration_name_is_nul_terminated_utf16() {
    let wide = tray_logic::taskbar_created_message_wide();
    assert_eq!(wide.last(), Some(&0));
    assert_eq!(wide.iter().filter(|&&unit| unit == 0).count(), 1);
    let decoded = String::from_utf16(&wide[..wide.len() - 1]).expect("valid UTF-16 message name");
    assert_eq!(decoded, "TaskbarCreated");
}

#[test]
fn p3_tray_window_dispatch_classifies_taskbar_created_and_window_messages() {
    use tray_logic::{TrayWindowDispatch, dispatch_tray_window_message};

    let registered = 0xC123;
    assert_eq!(
        dispatch_tray_window_message(registered, registered),
        TrayWindowDispatch::TaskbarCreated
    );
    // Registration failure/disabled id (0) and mismatches fall through.
    assert_eq!(
        dispatch_tray_window_message(registered, 0),
        TrayWindowDispatch::Default
    );
    assert_eq!(
        dispatch_tray_window_message(registered + 1, registered),
        TrayWindowDispatch::Default
    );
    assert_eq!(
        dispatch_tray_window_message(0x0001, 0),
        TrayWindowDispatch::Create
    );
    assert_eq!(
        dispatch_tray_window_message(tray_logic::WM_TRAY_UPDATE, 0),
        TrayWindowDispatch::Update
    );
    assert_eq!(
        dispatch_tray_window_message(tray_logic::WM_TRAY_CALLBACK, 0),
        TrayWindowDispatch::Callback
    );
    assert_eq!(
        dispatch_tray_window_message(tray_logic::WM_TRAY_SHUTDOWN, 0),
        TrayWindowDispatch::Shutdown
    );
    assert_eq!(
        dispatch_tray_window_message(tray_logic::WM_CLOSE_MESSAGE, 0),
        TrayWindowDispatch::Shutdown
    );
    assert_eq!(
        dispatch_tray_window_message(tray_logic::WM_DESTROY_MESSAGE, 0),
        TrayWindowDispatch::Destroy
    );
    assert_eq!(
        dispatch_tray_window_message(0xFFFF, 0),
        TrayWindowDispatch::Default
    );
    // A registered TaskbarCreated id is matched before fixed message ids.
    assert_eq!(
        dispatch_tray_window_message(tray_logic::WM_TRAY_UPDATE, tray_logic::WM_TRAY_UPDATE),
        TrayWindowDispatch::TaskbarCreated
    );
}

#[test]
fn p3_notify_window_dispatch_routes_show_callback_close_destroy_and_taskbar_created() {
    use notify_logic::{NotifyWindowDispatch, dispatch_notify_window_message};

    let registered = 0xC456;
    assert_eq!(
        dispatch_notify_window_message(registered, registered),
        NotifyWindowDispatch::TaskbarCreated
    );
    assert_eq!(
        dispatch_notify_window_message(registered, 0),
        NotifyWindowDispatch::Default
    );
    assert_eq!(
        dispatch_notify_window_message(registered - 1, registered),
        NotifyWindowDispatch::Default
    );
    assert_eq!(
        dispatch_notify_window_message(0x0001, 0),
        NotifyWindowDispatch::Create
    );
    assert_eq!(
        dispatch_notify_window_message(notify_logic::WM_NOTIFY_SHOW, 0),
        NotifyWindowDispatch::Show
    );
    assert_eq!(
        dispatch_notify_window_message(notify_logic::WM_NOTIFY_CALLBACK, 0),
        NotifyWindowDispatch::Callback
    );
    assert_eq!(
        dispatch_notify_window_message(notify_logic::WM_NOTIFY_FALLBACK, 0),
        NotifyWindowDispatch::Fallback
    );
    assert_ne!(
        notify_logic::WM_NOTIFY_FALLBACK,
        notify_logic::WM_NOTIFY_CALLBACK
    );
    assert_eq!(
        dispatch_notify_window_message(notify_logic::WM_CLOSE_MESSAGE, 0),
        NotifyWindowDispatch::Close
    );
    assert_eq!(
        dispatch_notify_window_message(notify_logic::WM_DESTROY_MESSAGE, 0),
        NotifyWindowDispatch::Destroy
    );
    assert_eq!(
        dispatch_notify_window_message(0x1234, 0),
        NotifyWindowDispatch::Default
    );
}

#[test]
fn p3_balloon_click_callback_mapping_raises_on_vista_and_legacy_clicks() {
    assert_eq!(notify_logic::NIN_BALLOONUSERCLICK_CALLBACK_LPARAM, 1029);
    assert_eq!(notify_logic::WM_LBUTTONUP_CALLBACK_LPARAM, 0x0202);
    assert!(notify_logic::is_balloon_click_lparam(1029));
    assert!(notify_logic::is_balloon_click_lparam(0x0202));
    // Balloon show/hide/timeout events and unrelated mouse messages do not
    // raise the window.
    for other in [0, 1026, 1027, 1028, 0x0200, 0x0201, 0x0203, 0x0204] {
        assert!(
            !notify_logic::is_balloon_click_lparam(other),
            "lparam {other:#x}"
        );
    }
}
