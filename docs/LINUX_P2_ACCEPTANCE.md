# Linux P2 acceptance verification

Status: Anchor Linux P2 acceptance map and manual checklist (Item 125). This document maps the
Linux P2 core-experience items to automated tests and lists the desktop-only checks that still
require a real Linux session with a compositor (Wayland/X11), audio output and a desktop session
bus. Automated verification was run in a headless Linux environment; the manual desktop checklist
was NOT executed in this environment and remains unverified until run in a real desktop session.
This document is Linux-owned; the shared testing summary in `docs/TESTING.md` remains Beacon-owned.

P2 items:

1. Subtitle discovery and basic styling
2. Media library scan / grid / resume
3. History and playlists (saved/history)
4. Theme / i18n (internationalization)
5. Mini player / background behavior
6. MPRIS media session

## Verification status on Linux

| P2 item | Automated status (headless environment) | Manual desktop verification | Notes |
| :--- | :--- | :--- | :--- |
| 1. Subtitle discovery and basic styling | Partial | NOT executed in this headless environment (unverified; requires Wayland/X11 + audio output for the visual checklist below) | Sidecar discovery, SRT/ASS parsing, config persistence/clamping, external sidecar discovery by libmpv and live `UpdateSubtitleStyle` command execution are automated. Actual rendered subtitle pixels/fonts, GPU ASS rendering, bilingual visual layout and Settings → Subtitles widgets are not pixel/widget-tested. |
| 2. Media library scan / grid / resume | Partial | NOT executed in this headless environment (unverified; requires Wayland/X11 + audio output) | Recursive scan (hidden files, depth limit, symlinks, CUE, fingerprints), SQLite sync/filter/sort/paging, watcher debounce/policy, controller resume rules and UI grid virtualization/LRU worker helpers are automated, plus a Linux real-filesystem/SQLite acceptance test. Actual GPUI grid layout/thumbnail display, interactive portal folder picker, background probe rendering and window interaction remain manual. |
| 3. History and playlists (saved/history) | Partial | NOT executed in this headless environment (unverified; requires Wayland/X11 + audio output) | SQLite history ordering/delete/clear/resume/progress, saved playlist CRUD/rename/replace/remove/delete, queue persistence, M3U round-trip (including CUE ranges and GBK/UTF-16 imports), smart playlists and controller workflows are automated, plus a Linux XDG-style acceptance test. Sidebar tab rendering, drag-and-drop reorder, dialogs and saved-playlist UI buttons are not widget-tested. |
| 4. Theme / i18n (internationalization) | Partial | NOT executed in this headless environment (unverified; requires Wayland/X11) | i18n catalog completeness in English/简体中文, locale environment resolution, OSD/platform label localization, six accent palettes, HUD opacity clamping, theme/accent TOML round-trips and Linux config persistence/clamping are automated. Applying `AppThemeMode` to a live GPUI window and immediate visual refresh of every widget/placeholder in Settings → Appearance are not widget-tested. |
| 5. Mini player / background behavior | Partial | NOT executed in this headless environment (unverified; requires Wayland/X11 + audio output + tray/session bus) | Mini Player size math/aspect cases, stage click behavior, audio title/artist fallbacks, fullscreen/mini transition plan, `close_to_tray` policy, Mini Player/background config persistence, Niri park/show logic, tray/menu/notification payloads, library watcher policy and a real isolated-bus idle-inhibitor acquire/release/shutdown cycle are automated. Actual GPUI window resize/drag/edge resize/compositor behavior, tray host integration, desktop notifications and real desktop idle inhibition are manual. |
| 6. MPRIS media session | Automated verified | NOT executed in this headless environment (unverified; desktop shell/media-key integration requires a real session bus/desktop environment) | Isolated-bus tests verify Metadata `PropertiesChanged` deduplication, all root/Player remote commands and property setters routing to `PlatformCommand`, playback/metadata/volume/rate/loop/shuffle/can-go-next/previous publication, stale `SetPosition` rejection and bounded error/shutdown behavior. Desktop media widgets, media keys via the compositor/desktop environment and `playerctl` against the real user session bus remain manual. |

### Automated coverage map (test names and what they assert)

#### New Linux-owned acceptance tests added for P2

- `crates/lumina-platform/tests/linux_p2_acceptance.rs`
  - `linux_p2_subtitle_discovery_and_basic_styling_acceptance` — creates a real media file plus
    exact and fuzzy/language sidecar subtitles (`.srt`, `.en.srt`, `.zh-hans.ass`, `.forced.vtt`),
    verifies `discover_external_subtitles` ordering/filtering (ignores non-subtitles, unrelated
    stems and directories), loads/parses an SRT cue, round-trips subtitle styling (`auto_load`,
    font, size, scale, position, colors, border, background opacity, bold, ASS override,
    preferred languages) through an XDG-style config path, and checks out-of-range TOML values
    are clamped/normalized.
  - `linux_p2_library_scan_grid_and_resume_acceptance` — scans a real nested library folder
    (video, uppercase-extension video, WAV audio, hidden directory/file and non-media skipped),
    syncs into SQLite, verifies folder counts, media-kind filters, search and `DurationDesc` sort,
    stores resume positions with track selections, verifies `resume_decision` boundaries and
    `recent_in_progress`, history progress fraction, and persistence after reopening `library.db`.
  - `linux_p2_history_and_saved_playlists_acceptance` — verifies history newest-first ordering,
    source round-trip (local path and network URI), progress, cross-table search, delete/clear;
    saved playlist create/idempotency/append/replace with CUE range/rename/compact remove/delete;
    M3U export/import round-trip of CUE ranges and network URIs; that the internal saved queue
    does not leak into user playlists; and queue/playlist persistence after reopening the database.
  - `linux_p2_theme_and_i18n_config_acceptance` — persists language/theme/accent/HUD settings to
    an XDG-style `config.toml` and verifies reload, serialized keys, legacy `[appearance]`
    defaults, HUD opacity/auto-hide clamping, round-trip of all theme and accent variants, and
    `Language::resolve_from_env` precedence (`LC_ALL` > `LC_MESSAGES` > `LANG`).
  - `linux_p2_mini_player_and_background_config_acceptance` — verifies defaults and persistence of
    `mini_player_always_on_top`, `close_to_tray`, `library_auto_watch`, `desktop_notifications`,
    normal window width/height and legacy defaults.
- `crates/lumina-platform/tests/linux_p2_desktop_background.rs`
  - `linux_p2_idle_inhibitor_acquires_releases_and_cleans_up_on_shutdown` — starts a private
    `dbus-daemon --session` and a recording `org.freedesktop.ScreenSaver` service, then verifies
    the inhibitor acquires with `Lumina Player` / `Playing media`, does not double-inhibit on
    repeated active requests, releases on `set_active(false)`, re-acquires and releases on
    shutdown. Skips cleanly when `dbus-daemon` is unavailable.
- `crates/lumina-platform/tests/mpris_remote_controls.rs`
  - `mpris_remote_controls_and_state_publication_acceptance` — isolated-bus end-to-end test:
    `Raise`/`Quit`, `Play`/`Pause`/`PlayPause`/`Stop`/`Next`/`Previous`, `Seek`, `OpenUri`;
    state publication (`PlaybackStatus`, `Metadata` title/artist/album/track id, `Volume`, `Rate`,
    `LoopStatus`, `Shuffle`, `CanGoNext`, `CanGoPrevious`); property setters for Volume/Rate/
    LoopStatus/Shuffle routing back to commands; matching `SetPosition` mapping to track-scoped
    micros and stale track ids ignored; paused/muted/shuffle mapping. Skips cleanly when
    `dbus-daemon` is unavailable.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`
  - `p2_external_subtitle_discovery_and_basic_styling_headless` — generates a real video with
    `ffmpeg`, writes a `sidecar_video.en.srt` file, spawns libmpv headless with default
    `sub-auto=fuzzy` and startup subtitle styling, asserts `TracksUpdated` reports the external
    sidecar path and selects it, asserts `ActiveSubtitleCueChanged` emits the sidecar cue, then
    applies live `UpdateSubtitleStyle` while the cue is active, pauses and verifies no backend
    errors or subtitle-property warnings. Skips cleanly when `ffmpeg` with `libx264` is missing.

#### Existing shared tests referenced by P2 item (read-only; owners Compass/Beacon as applicable)

Linux-owned platform tests:

- `crates/lumina-platform/tests/dbus_bounded_shutdown.rs`:
  `dbus_workers_shutdown_and_mpris_start_are_bounded` — worker shutdowns and MPRIS startup stay
  bounded against hanging D-Bus services.
- `crates/lumina-platform/tests/mpris_metadata_signals.rs`:
  `mpris_emits_same_uri_metadata_changes_without_redundant_signals` — `PropertiesChanged`
  signals for metadata/title/artist/album changes, stable track ids on same URI, no redundant
  signals and tag clearing.
- `crates/lumina-platform/src/mpris.rs` unit tests: `state_projection_and_significance`,
  `from_snapshot_with_tags_includes_artwork_url`, `playlist_controls_can_go_next_and_previous`,
  `status_and_loop_mappings`, `metadata_and_track_ids_are_stable_and_valid`,
  `track_ids_are_valid_dbus_paths_for_many_identities`, `idle_state_uses_no_track_metadata`,
  `stop_and_idle_position_reset_is_not_a_seek_jump`, `queued_updates_do_not_delay_mpris_shutdown`,
  `time_conversion_clamps_invalid_values`,
  `seek_jumps_on_the_same_track_are_detected_beyond_expected_drift`,
  `set_position_requires_matching_track_id`,
  `cue_tracks_expose_track_relative_position_and_length`,
  `same_file_cue_tracks_have_distinct_track_identity`,
  `cue_track_identity_survives_live_metadata_updates`,
  `set_position_rejects_stale_cue_track_and_keeps_relative_micros`,
  `queued_set_position_from_previous_cue_track_is_ignored_after_advance`.
- `crates/lumina-platform/src/watcher.rs` unit tests: `debounce_resets_window_and_flushes_once_after_quiet_period`,
  `debounce_tracks_independent_folders`, `watch_rescan_predicate_covers_media_and_directory_mutations`,
  `watch_rescan_predicate_ignores_access_and_hidden_paths`,
  `record_event_ignores_read_access_and_accepts_close_write`,
  `record_event_handles_rescan_directory_mutations_and_nested_roots`,
  `watcher_emits_debounced_folder_command_for_media_changes`,
  `hidden_media_files_are_ignored_by_watch_policy`.
- `crates/lumina-platform/src/tray.rs` unit tests (12): embedded icon pixels, menu payload and
  commands (`ToggleWindow`/transport/quit), bus name/menu layout stability, D-Bus menu
  signatures, metadata/tooltip formatting, lifecycle without a host, watcher registration resets,
  layout revisions and localized dynamic labels.
- `crates/lumina-platform/src/notify_desktop.rs` unit tests: track notification payload
  formatting, localized fallback/artwork hint, replacement-id tracking and graceful lifecycle
  without a daemon.
- `crates/lumina-platform/src/inhibit.rs`: `inhibitor_worker_lifecycle_never_panics_without_backend`.
- `crates/lumina-platform/src/niri.rs` unit tests (8): parking/hide/show/restore/fallback and
  rejection handling for compositor-managed background window parking.
- `crates/lumina-platform/src/window.rs` unit tests: Wayland compositor-managed, unavailable and
  non-X11 always-on-top outcomes.
- Also `crates/lumina-platform/tests/linux_p1_acceptance.rs::linux_p1_settings_and_playlist_persist_across_restart`
  covers XDG config file mode `0600` and queue/history persistence across reopen.

Shared core tests (Item 1 — subtitles):

- `crates/lumina-core/src/playlist.rs`: `sibling_media_and_subtitle_discovery`,
  `extension_filtering`, `discovery_supports_bare_relative_filenames`.
- `crates/lumina-core/src/subtitles.rs`: `parses_srt_cues_and_active_lookup`,
  `parses_vtt_with_header_notes_and_markup`, `parses_ass_and_strips_override_tags`,
  `decodes_supported_encodings_and_auto_detection`, `loads_file_and_normalizes_codepage_labels`,
  `auto_detection_and_encoding_preserving_writeback`, plus timestamp/shift/atomic-write tests.
- `crates/lumina-core/src/sub_search.rs`: `filename_fallback_and_download_dir_resolution`,
  `concurrent_downloads_keep_all_subtitles` and hash/download-safety tests.
- `crates/lumina-core/src/state/tests.rs`: `open_source_with_subtitles_defers_until_media_loaded`,
  `pending_external_subtitles_are_cleared_on_failure_switch_and_clear`,
  `tracks_updated_prefers_selected_audio_and_follows_external_subtitle`,
  `phase_5_av_subtitle_audio_device_and_stats_controller_commands`,
  `phase_6_controller_shader_stack_presets_enhancements_subtitles_and_languages`,
  `subtitle_transcript_and_delay_writeback_bind_to_selected_mpv_external_track`.
- `crates/lumina-ui/src/modals/subtitle_search.rs`: `subtitle_request_is_only_current_for_same_source`,
  `stale_subtitle_search_result_is_rejected_after_query_or_language_edit`,
  `subtitle_search_and_download_tokens_are_independent`,
  `overlapping_subtitle_search_and_download_are_blocked`,
  `subtitle_selection_stays_within_result_bounds`.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `subtitle_style_and_hwdec_switching_execute_cleanly`,
  `phase5_av_controls_subtitle_styling_normalization_and_audio_devices`,
  `phase6_shaders_enhancements_visibility_sub_seek_languages_and_stats`,
  `embedded_subtitle_emits_live_cue_events_from_muxed_mkv`,
  `embedded_subtitle_repeat_applies_sub_delay_once_with_headless_mpv`,
  `p1_audio_and_subtitle_track_selection_headless`.

Shared core/UI tests (Item 2 — library):

- `crates/lumina-core/src/library.rs` (9 tests): extension classification, recursive scan with
  hidden-dir skipping and audio metadata, CUE sheets, incremental fingerprints, symlink cycles,
  max depth, unreadable-directory atomic failure, dangling/valid symlinks.
- `crates/lumina-core/src/storage.rs`:
  `library_folders_sync_preserve_metadata_and_cascade`,
  `nested_overlapping_roots_keep_items_and_counts_on_sync_and_remove`,
  `recent_in_progress_filters_resume_rules_and_orders_newest_first`,
  `recent_in_progress_sql_predicate_matches_resume_decision_at_boundaries`,
  `filtered_library_queries_apply_watched_and_tag_before_limit_and_page_beyond_500`,
  `list_library_items_sorted_supports_all_five_orders`,
  `recently_added_order_is_stable_across_rescans`,
  `missing_video_metadata_query_filters_local_incomplete_videos_and_rescan_preserves`,
  `stale_probe_write_after_file_replacement_is_rejected`,
  `probed_video_metadata_updates_duration_sort_order`.
- `crates/lumina-core/src/state/tests.rs`: `open_source_scans_siblings_and_resumes`,
  `resume_is_ignored_near_start_and_end`, `disabling_resume_ignores_existing_history`,
  `library_controller_scan_and_global_search_merge_sources`,
  `live_playback_backfills_library_video_metadata`,
  `probed_metadata_controller_pages_and_rejects_stale_replaced_rows`.
- `crates/lumina-ui/src/library_grid.rs`: `filters_combine_tag_and_watched_state`,
  `tag_filtering_is_case_insensitive_for_mixed_case_tags`, virtualization/thumbnail LRU tests
  (`grid_scroll_requests_visible_window_past_24_and_bumps_generation`,
  `grid_requests_last_odd_row_and_skips_failed_thumbnails_beyond_24`,
  `grid_request_window_matches_lru_capacity`, thumbnail cache/LRU eviction/cancellation/stale
  generation tests).
- `crates/lumina-ui/src/sidebar.rs`: `resolution_badges_map_known_heights_and_skip_unknown`,
  `tag_pill_summary_caps_inline_pills_and_reports_overflow`,
  `sort_pills_toggle_active_name_and_duration_directions`,
  `favorite_uri_set_only_contains_stored_favorites`.
- `crates/lumina-ui/src/library_groups.rs`: `grouping_modes_have_stable_keys_and_labels`.
- `crates/lumina-ui/src/player/probe_queue.rs`: `library_refresh_ignores_old_in_flight_results_and_reprobes_fresh`,
  `library_refresh_retries_failures_but_skips_partial_completions`.
- `crates/lumina-ui/src/modals/edit_tags.rs`: `cached_library_lookup_is_used_for_old_modified_at`,
  `tag_save_updates_only_matching_cached_library_item`.

Shared core/UI tests (Item 3 — history and playlists):

- `crates/lumina-core/src/storage.rs`: `empty_database_has_no_history_or_queue`,
  `history_orders_most_recent_first_and_supports_limits`, `history_entries_round_trip_sources`,
  `queue_save_and_restore_round_trip`, `saved_queue_does_not_leak_into_user_playlists`,
  `rename_replace_and_remove_playlist_items_with_reserved_protection`,
  `queue_and_playlist_items_persist_cue_ranges`, `favorites_crud_and_cross_table_search`,
  `smart_playlists_query_all_kinds_from_library_and_history`,
  `custom_smart_playlist_crud_validates_and_rejects_duplicate_names`,
  `custom_smart_playlist_rules_filter_sort_and_escape_like_wildcards`,
  `custom_smart_playlist_extended_rules_filter_individually_and_combined`,
  `custom_smart_playlist_folder_scope_and_tag_modes_filter_and_survive_changes`.
- `crates/lumina-core/src/playlist.rs` (27 tests) including
  `queue_operations_keep_cursor_consistent`, repeat/shuffle tests,
  `parse_m3u_handles_bom_comments_extinf_relative_paths_and_uris`,
  `format_m3u_emits_extm3u_absolute_paths_uris_and_round_trips`,
  `format_m3u_round_trips_cue_ranges_compatibly`.
- `crates/lumina-core/src/state/tests.rs`: `saved_playlist_workflow`,
  `saved_playlist_track_starts_at_selected_index`, `m3u_import_and_export_through_controller`,
  `history_deletion_through_controller`,
  `save_queue_overwrite_requires_confirmation_and_duplicate_create_reports_exists`,
  `custom_smart_playlist_controller_crud_play_and_enqueue`,
  `smart_playlist_controller_plays_and_enqueues_library_items`,
  `restored_queue_starts_on_toggle_pause`,
  `export_queue_to_m3u_creates_parents_and_atomically_replaces_existing_file`,
  `import_m3u_file_decodes_gbk_and_utf16_playlists`.
- `crates/lumina-ui/src/sidebar.rs`: `favorite_play_all_uses_only_the_provided_filtered_entries`,
  `favorite_heart_reflects_membership`, `smart_playlist_labels_are_localized_for_all_kinds`,
  `custom_smart_playlist_filter_labels_are_localized`.
- `crates/lumina-ui/src/modals/dialogs.rs`: custom smart playlist form validation/round-trip/
  normalization/duplicate name tests.
- `crates/lumina-ui/src/modals/global_search.rs`:
  `search_subtitles_localize_media_kind_and_playlist_counts`.

Shared core/UI tests (Item 4 — theme/i18n):

- `crates/lumina-core/src/config.rs`: `phase_4_defaults_and_keybindings`,
  `phase_4_legacy_configs_default_and_clamp_new_sections`,
  `language_resolution_checks_environment_precedence`,
  `phase_6_video_shader_chapter_and_language_config_round_trip`,
  `library_watch_input_tray_and_advanced_config_defaults_and_round_trip`,
  `config_files_and_temp_files_are_owner_only_and_existing_modes_are_hardened`.
- `crates/lumina-core/src/state/tests.rs`:
  `appearance_and_network_config_persist_and_send_commands`.
- `crates/lumina-ui/src/i18n.rs` (17 tests): `every_key_has_non_empty_translations_in_both_locales`,
  `locale_language_resolution_and_formatting`,
  `platform_labels_localize_tray_dialogs_and_notifications`,
  `osd_messages_format_in_english_and_simplified_chinese`,
  `settings_placeholders_and_engine_restart_hint_are_localized`,
  `track_and_chapter_fallbacks_are_localized`, plus feature-specific localization tests.
- `crates/lumina-ui/src/theme.rs`: `all_six_accent_palettes_are_distinct_and_valid`,
  `hud_opacity_is_clamped_and_non_finite_falls_back`,
  `surface_hover_contrasts_in_dark_and_light_modes`.
- `crates/lumina-ui/src/player/actions.rs`:
  `controller_osd_messages_are_localized_for_the_active_locale`.
- `crates/lumina-ui/src/modals/settings.rs`:
  `settings_save_draft_edits_config_snapshot_and_persists_to_disk`,
  `settings_tab_switch_preserves_stats_confirmation_only_on_stats`,
  `shortcut_errors_route_settings_to_shortcuts_tab`.

Shared core/UI tests (Item 5 — mini/background):

- `crates/lumina-ui/src/mini_player.rs`: `mini_window_size_video_aspects_and_audio`,
  `ranged_mini_player_displays_and_seeks_track_relative_time`,
  `mini_stage_double_click_returns_to_full_player`,
  `audio_mini_artist_falls_back_to_stream_metadata`,
  `audio_mini_title_prefers_snapshot_over_raw_source_name`,
  `ranged_audio_mini_title_prefers_cue_track_title`.
- `crates/lumina-ui/src/player/actions.rs`:
  `mini_click_sequence_cancels_deferred_single_click_on_double_click`,
  `close_request_policy_respects_close_to_tray`,
  `fullscreen_toggle_plan_enters_exits_and_exits_mini_first`,
  `explicit_playback_and_overlays_cancel_deferred_stage_click`.
- `crates/lumina-ui/src/keymap.rs`: `all_default_actions_have_bindings`,
  `all_default_chords_parse_and_match_config_and_action_labels`.
- `crates/lumina-platform` Linux module tests are listed above (tray, notify, watcher, inhibit,
  niri, window), plus the new isolated-bus inhibitor test.

### Automated check gaps (out-of-scope shared owners)

- GPUI widget/window tests for Settings → Subtitles subtitle style controls
  (`crates/lumina-ui/src/modals/settings_subtitles.rs`), Settings → Appearance controls
  (`.../settings_appearance.rs`), the sidebar Saved/History/Library tabs, Library Grid rendering
  and thumbnail display, Mini Player window resize/drag/compositor behavior and live theme
  application are not present; these are Compass-owned `lumina-ui` widget tests. The Linux P2
  acceptance tests cover the config/model/backend command paths only.
- Real audio output, rendered subtitle pixels, real Wayland/X11 compositor fullscreen/mini
  window transitions, real `rfd` portal dialogs, desktop tray hosts and desktop shell MPRIS/media
  keys remain manual because headless tests use `ao=null`, software rendering and a private
  session bus.
- `docs/TESTING.md` is Beacon-owned; a cross-link from its Linux manual checklist to
  `docs/LINUX_P2_ACCEPTANCE.md` needs a Beacon change (reported via Helm).

### Commands verified in this environment

Run from the repository root on Linux (this environment has `ffmpeg` with `libx264`, `libmpv`
2.6.0 and `dbus-daemon`):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p lumina-platform --test linux_p2_acceptance --locked
cargo test -p lumina-platform --test mpris_remote_controls --locked
cargo test -p lumina-platform --test linux_p2_desktop_background --locked
cargo test -p lumina-backend-mpv --test headless_playback --locked p2_external_subtitle_discovery_and_basic_styling_headless -- --nocapture
cargo test --workspace --locked
git diff --check
```

Headless playback tests skip cleanly when `ffmpeg` with the `libx264` encoder is unavailable;
D-Bus tests skip cleanly when `dbus-daemon` is unavailable. During local acceptance runs the
`secondary-sub-color`/`secondary-sub-bold` libmpv 0.42 warnings are pre-existing libmpv property
support warnings (not playback errors); the new headless test passed with no backend error or
subtitle-property failure event.

## Manual P2 acceptance checklist

Run these steps on a Linux desktop session (Wayland or X11) with working audio output and a
session bus. Use isolated config/data directories so manual checks do not mutate a personal
profile:

```bash
P2_ROOT=$(mktemp -d)
mkdir -p "$P2_ROOT/media/library/Album" "$P2_ROOT/media/subtitles"
export LUMINA_CONFIG_DIR="$P2_ROOT/config/lumina-player"
export LUMINA_DATA_DIR="$P2_ROOT/data/lumina-player"

# Video with audio for subtitles/MPRIS/resume/mini-player checks.
ffmpeg -nostdin -y -loglevel error \
  -f lavfi -i testsrc=duration=8:size=640x360:rate=30 \
  -f lavfi -i sine=frequency=440:duration=8 \
  -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -b:a 96k \
  -metadata title="Acceptance Video" -metadata artist="Acceptance Artist" \
  -metadata album="Acceptance Album" \
  "$P2_ROOT/media/subtitles/movie.mkv"
# Exact and fuzzy/language sidecars, plus a GBK Chinese sidecar.
printf '1\n00:00:00,500 --> 00:00:04,000\nEnglish sidecar cue\n' \
  > "$P2_ROOT/media/subtitles/movie.en.srt"
printf '1\n00:00:00,500 --> 00:00:04,000\nExact sidecar cue\n' \
  > "$P2_ROOT/media/subtitles/movie.srt"
printf '[Script Info]\nScriptType: v4.00+\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Noto Sans CJK SC,24,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.50,0:00:04.00,Default,,0,0,0,,中文 ASS 字幕\n' \
  > "$P2_ROOT/media/subtitles/movie.zh-hans.ass"
printf '1\n00:00:00,500 --> 00:00:04,000\nGBK 中文字幕\n' \
  | iconv -f UTF-8 -t GBK > "$P2_ROOT/media/subtitles/movie.gbk.srt"

# Library fixtures: nested video, audio WAV, hidden file/dir and a non-media file.
cp "$P2_ROOT/media/subtitles/movie.mkv" "$P2_ROOT/media/library/library-movie.mkv"
ffmpeg -nostdin -y -loglevel error -f lavfi -i sine=frequency=330:duration=3 \
  -c:a pcm_s16le "$P2_ROOT/media/library/Album/song.wav"
printf 'secret' > "$P2_ROOT/media/library/.hidden.mp4"
mkdir -p "$P2_ROOT/media/library/.hidden"
printf 'secret' > "$P2_ROOT/media/library/.hidden/hidden.mp4"
printf 'notes' > "$P2_ROOT/media/library/readme.txt"
# Optional >24-item grid fixture: duplicate short videos with unique names.
for i in $(seq -w 1 30); do
  cp "$P2_ROOT/media/subtitles/movie.mkv" "$P2_ROOT/media/library/Clip_$i.mkv"
done
```

Launch in another terminal with the same `LUMINA_CONFIG_DIR` / `LUMINA_DATA_DIR` exported (for
example `cargo run --locked -- "$P2_ROOT/media/subtitles/movie.mkv"` or the packaged binary from
`dist/`).

### 1. Subtitle discovery and basic styling

1. Launch with `$P2_ROOT/media/subtitles/movie.mkv`. Expected: the exact sidecar
   `movie.srt` is discovered automatically (`Exact sidecar cue` appears around 0.5–4 s); open the
   Subtitles menu and confirm external sidecar tracks (`movie.srt`, `movie.en.srt`,
   `movie.zh-hans.ass`, `movie.gbk.srt`) are listed with external indicators.
2. Select the Chinese ASS sidecar and verify `中文 ASS 字幕` renders in the configured CJK font.
   Select the GBK sidecar and verify `GBK 中文字幕` decodes without mojibake. Toggle subtitles with
   `U`, cycle tracks with `V`/`Shift+V`, step cues with `Ctrl+Left`/`Ctrl+Right`, and adjust delay
   with `Z`/`X`; confirm OSD feedback and timing changes.
3. Open Settings → Subtitles and change scale, vertical position, color swatches, outline size,
   background box opacity, bold, and ASS override; confirm the rendered subtitle updates live and
   that restarting the app preserves the settings in `$LUMINA_CONFIG_DIR/config.toml`. Verify ASS
  - authored styles are preserved when ASS override is off and overridden when on.
4. Disable `auto_load` (or move sidecars away) and reopen the video; confirm no sidecar is
   auto-loaded and manual external subtitle selection still works.
5. If using a desktop with libmpv secondary-subtitle support, verify bilingual primary/secondary
   rendering; otherwise record that visual dual-subtitle rendering is unsupported/not observed in
   this environment.

### 2. Media library scan / grid / resume

1. Open the Library sidebar tab, choose `Add Folder` (`Choose Folder…`) and select
   `$P2_ROOT/media/library`. Expected: the async scan indexes videos and `song.wav`, skips
   `.hidden*` and `readme.txt`, shows folder/item counts, and the `All` / `Video` / `Audio`
   filters and search box narrow the list (try searching `Clip_` and `song`).
2. Switch to Grid mode with the 30+ clips. Expected: thumbnails load lazily, scrolling stays
   smooth, thumbnails evict cleanly, and the grid does not stall playback.
3. Press `Rescan` and verify folder counts and probed durations/dimensions remain; add a new media
   file to the folder from a terminal and confirm the library watcher triggers a debounced rescan
   (after about 1.5 s) and the new row appears.
4. Play `library-movie.mkv`, seek to about the middle and quit normally. Relaunch with no CLI
   media and play it from the Library; confirm playback resumes at the saved position. Repeat
   with a position inside the first 5 s or last 10 s and confirm those positions start at 0.
   Check the History row shows progress, and verify the resume rule respects the `resume_playback`
   setting.
5. Optional compatibility check: replace `library.db`'s schema with an older v1–v11 fixture and
   verify migration preserves rows/history (covered by shared tests; record any desktop-specific
   issue).

### 3. History and playlists (saved/history)

1. Play the movie, the WAV audio and a couple of `Clip_*` files; open the History tab. Expected:
   most recently played first, progress/resume indicator shown, and the live History search filters
   by title/URI. Delete one history row and verify it disappears; use the UI clear action if
   available and verify history empties.
2. Open the Saved tab, create a playlist `P2 Mix`, save the current queue into it (verify overwrite
   confirmation on a duplicate save), add the current item, rename it, remove one entry and reload
   it. Confirm current playback remains consistent and order is preserved.
3. Test queue reorder via drag grip (and up/down fallback), remove one row, cycle repeat modes
   (off/all/one/shuffle) and verify expected behavior at queue EOF. Export the queue/playlist to
   `.m3u` and re-import it (dialog or drag-and-drop); verify titles, order, network URIs and CUE
   range comments round-trip.
4. Test Smart Playlists (`Recently Added`, `Most Played`, `Unwatched Videos`, `In Progress`) and
   create a custom smart playlist with a tag/search rule; verify preview counts and Play All /
   Enqueue actions. Relaunch and verify saved playlists, history and the saved queue persist.

### 4. Theme / i18n (internationalization)

1. Open Settings → Appearance and switch language between `System`, `English` and `简体中文`.
   Expected: all sidebar tabs, menus, modals, OSD strings, settings labels, input placeholders and
   tray/notification labels update immediately; spot-check Mini Player and Welcome/Loading strings.
2. With `language = "system"`, launch once with `LANG=zh_CN.UTF-8` and once with
   `LANG=en_US.UTF-8` (with `LC_ALL`/`LC_MESSAGES` unset) and confirm the app resolves to
   简体中文 and English respectively.
3. Cycle Theme mode (`System`/`Dark`/`Light`), all six accent swatches (`Sky`, `Violet`,
   `Emerald`, `Amber`, `Rose`, `Coral`), HUD opacity presets and HUD auto-hide presets. Confirm the
   window/HUD/menus/mini player update live and remain readable in dark and light modes.
4. Set a custom combination, quit and relaunch; confirm `[appearance]` values persist in
   `$LUMINA_CONFIG_DIR/config.toml` and that a legacy config with only `[appearance]
   accent_color = "rose"` loads with defaults for missing fields and clamped out-of-range values.

### 5. Mini player / background behavior

1. While playing the video, press `Ctrl+M`. Expected: window shrinks to about 420 px wide with
   aspect-derived height (clamped 180–320 px), compact overlay/top strip and transport controls
   work (drag, pin, expand, close, play/pause, prev/next, mute/favorite, seek bar), and `Esc` or
   Expand restores the previous window size, sidebar and X11 pin state. Edge-resize still works.
   On Wayland confirm entering Mini Player does not auto-open the compositor window menu.
2. Press `Ctrl+M` while playing `song.wav`; confirm the 400×124 audio card shows artwork/disc
   placeholder, title/artist, favorite and transport controls, and no black video canvas.
3. Quit while in Mini Player and relaunch; confirm the restored window is a normal windowed size
   (pre-mini normal size is persisted). Toggle fullscreen (`F`/double-click) from Mini Player and
   confirm Mini Player exits before fullscreen toggling.
4. In Settings → Appearance enable `close_to_tray`; with a StatusNotifier tray host running,
   close the window and confirm it hides to tray while playback continues. Verify tray menu items
   (`Show`/`Hide`, `Play`/`Pause`, `Next`, `Previous`, `Quit`), tooltip metadata updates and the
   tray click visibility toggle. On non-niri Wayland/X11 note tray host behavior differences.
5. Enable desktop notifications and change tracks; confirm a notification shows title/artist/album
   and artwork hint. Verify the desktop idle inhibitor is held while playing and released on
   pause/stop/quit (check `dbus-monitor --session "interface='org.freedesktop.ScreenSaver'"` or
   desktop logs; compare with `docs/TESTING.md` idle-inhibition step).
6. Optional Niri-specific check: if running niri, hide/park and restore the window and verify it
   returns to its original workspace/output.

### 6. MPRIS media session

1. With the app playing the movie, run:
   ```bash
   busctl --user get-property org.mpris.MediaPlayer2.lumina_player \
     /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player PlaybackStatus
   busctl --user get-property org.mpris.MediaPlayer2.lumina_player \
     /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player Metadata
   ```
   Expected: `PlaybackStatus` matches the UI, and `Metadata` includes title/artist/album, length
   and a stable valid `mpris:trackid`; for local audio with embedded cover art, `mpris:artUrl`
   points to a cached `artwork-cache` file URL.
2. Use `playerctl` (or `busctl`) to test `play-pause`, `play`, `pause`, `stop`, `next`,
   `previous`, `position` seek, volume and rate/loop/shuffle property changes, and `OpenUri`.
   Expected: each updates the running UI/playback; `SetPosition` works only for the current
   `mpris:trackid` and a stale track id is ignored.
3. Verify the desktop shell's media widget (e.g. GNOME/KDE/wlroots media controls) and hardware
   media keys show/control the player, update on track/metadata changes (including same-URI
   stream title/artist changes) and keep the D-Bus name available after quitting/reopening.
4. Test cue-track identity if using a CUE sheet/album: next/previous expose separate track
   positions and stale cue track seeks do not jump the new track.

## Known automated coverage gaps (out-of-scope owners)

- `lumina-ui` GPUI widget/window tests (settings subtitles/appearance widgets, sidebar tabs,
  library grid rendering, Mini Player window behavior, live theme application) belong to Compass;
  add them in shared `lumina-ui` rather than Linux platform tests.
- `docs/TESTING.md` cross-link to this Linux P2 checklist is Beacon-owned; request via Helm.
