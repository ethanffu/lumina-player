use super::*;

/// All logical actions shown in the Shortcuts tab, in display order.
pub(crate) const ACTION_LABELS: &[(&str, &str)] = &[
    ("play_pause", "Play / Pause"),
    ("seek_backward", "Seek Backward 5s"),
    ("seek_forward", "Seek Forward 5s"),
    ("seek_backward_large", "Seek Backward 30s"),
    ("seek_forward_large", "Seek Forward 30s"),
    ("volume_up", "Volume Up"),
    ("volume_down", "Volume Down"),
    ("mute", "Mute / Unmute"),
    ("fullscreen", "Toggle Fullscreen"),
    ("exit_fullscreen", "Exit Fullscreen / Close"),
    ("speed_down", "Speed Down"),
    ("speed_up", "Speed Up"),
    ("speed_reset", "Reset Speed"),
    ("cycle_subtitle", "Cycle Subtitle"),
    ("cycle_secondary_subtitle", "Cycle Secondary Subtitle"),
    ("cycle_audio", "Cycle Audio Track"),
    ("subtitle_delay_down", "Subtitle Delay Down"),
    ("subtitle_delay_up", "Subtitle Delay Up"),
    ("stats", "Toggle Diagnostics"),
    ("toggle_sidebar", "Toggle Sidebar"),
    ("open_file", "Open File"),
    ("open_url", "Open URL"),
    ("open_settings", "Open Settings"),
    ("next", "Next Item"),
    ("previous", "Previous Item"),
    ("quit", "Quit"),
    ("chapter_prev", "Previous Chapter"),
    ("chapter_next", "Next Chapter"),
    ("ab_loop", "Cycle A-B Loop"),
    ("ab_loop_clear", "Clear A-B Loop"),
    ("screenshot", "Screenshot (with subtitles)"),
    ("screenshot_video", "Screenshot (video only)"),
    ("frame_step_forward", "Next Frame"),
    ("frame_step_backward", "Previous Frame"),
    ("audio_delay_down", "Audio Delay Down"),
    ("audio_delay_up", "Audio Delay Up"),
    ("rotate_video", "Rotate Video"),
    ("toggle_always_on_top", "Toggle Always on Top"),
    ("add_bookmark", "Add Bookmark"),
    ("toggle_bookmarks", "Toggle Bookmarks"),
    ("toggle_lyrics", "Toggle Lyrics"),
    ("toggle_mini_player", "Toggle Mini Player"),
    ("global_search", "Global Search"),
    ("toggle_favorite", "Toggle Favorite"),
    ("zoom_in", "Zoom In"),
    ("zoom_out", "Zoom Out"),
    ("zoom_reset", "Reset Zoom"),
    ("cycle_deinterlace", "Cycle Deinterlace"),
    ("subtitle_scale_up", "Subtitle Scale Up"),
    ("subtitle_scale_down", "Subtitle Scale Down"),
    ("toggle_sleep_timer", "Toggle Sleep Timer"),
    ("toggle_sub_visibility", "Toggle Subtitle Visibility"),
    ("sub_seek_prev", "Previous Subtitle Cue"),
    ("sub_seek_next", "Next Subtitle Cue"),
    ("toggle_deband", "Toggle Debanding"),
    ("open_media_info", "Open Media Info"),
    ("skip_chapter", "Skip Intro / Outro Chapter"),
    // --- Audiophile Engine ---
    ("lyrics_offset_down", "Lyrics Offset Down"),
    ("lyrics_offset_up", "Lyrics Offset Up"),
    // --- Subtitle Study Tools ---
    ("toggle_sentence_repeat", "Toggle Sentence Repeat"),
    // --- Video Crop, Export & Danmaku ---
    ("cycle_video_crop", "Cycle Video Crop"),
    ("toggle_danmaku", "Toggle Danmaku"),
    // --- Profiles & Workflow ---
    ("cycle_profile", "Cycle Playback Profile"),
    ("open_command_palette", "Command Palette"),
];

pub(crate) fn render_shortcuts_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    playback_capabilities: &PlaybackCapabilities,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let current_bindings: BTreeMap<String, String> = settings
        .shortcut_inputs
        .iter()
        .map(|(action, _, input)| (action.clone(), input.read(cx).value().trim().to_string()))
        .collect();
    let duplicates = keymap::find_duplicate_chords(&current_bindings);
    let warning = hsla(0.11, 0.95, 0.60, 1.0);
    let rows = settings
        .shortcut_inputs
        .iter()
        .filter(|(action, _, _)| capabilities::supports_action(playback_capabilities, None, action))
        .map(|(action, label, input)| {
            let chord = input.read(cx).value().trim().to_string();
            let valid = keymap::validate_chord(&chord);
            let duplicate = duplicates
                .get(&chord.to_ascii_lowercase())
                .is_some_and(|actions| actions.iter().any(|candidate| candidate == action));
            let display_label = shortcut_label(locale, action)
                .map(str::to_string)
                .unwrap_or_else(|| label.clone());
            let border_color = if !valid {
                DANGER
            } else if duplicate {
                warning
            } else {
                hsla(0.0, 0.0, 1.0, 0.0)
            };
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .w(px(190.))
                        .flex_shrink_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .child(display_label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .rounded_md()
                        .border_1()
                        .border_color(border_color)
                        .child(Input::new(input).small().w_full().cleanable(false)),
                )
                .child(
                    div()
                        .w(px(68.))
                        .flex_shrink_0()
                        .text_size(px(10.5))
                        .text_color(if !valid { DANGER } else { warning })
                        .when(!valid, |el| el.child(i18n::translate(locale, Key::Invalid)))
                        .when(valid && duplicate, |el| {
                            el.child(i18n::translate(locale, Key::DuplicateShortcut))
                        })
                        .when(valid && !duplicate, |el| el.child("")),
                )
                .into_any_element()
        })
        .collect::<Vec<_>>();
    let _ = palette;
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(
            div()
                .px(px(18.))
                .pb(px(8.))
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::SettingsShortcutsHint)),
        )
        .child(
            div()
                .id("settings-shortcuts-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(3.))
                .px(px(18.))
                .pb(px(10.))
                .children(rows),
        )
        .into_any_element()
}
