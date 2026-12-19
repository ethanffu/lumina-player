# Linux P1 acceptance verification

Status: Anchor Linux P1 acceptance map and manual checklist (Item 114; refined by Item 15 as the
Linux reference behavior contract for all platforms). This document maps the Linux
basic-playback P1 loop to observable behavior criteria, exact automated tests and the
desktop-only checks that still require a real Linux session with an audio output device and
compositor. Automated verification was run on a Linux reference host at baseline commit
`8d85e37d81e19fbcfc397960f42bf276817e9de6` (2026-12-19) with `ffmpeg`/libmpv 0.42.0/dbus-daemon;
manual desktop verification was only partially observed in a live GNOME Wayland/Mutter session
(see "Local manual verification record" below) and the remaining interactive/textual checks stay
unverified. It is Linux-owned; the shared-testing summary in `docs/TESTING.md` remains
Beacon-owned.

P1 loop items:

1. Open file and open URL
2. Play / pause / seek / volume / speed
3. Audio and subtitle track selection
4. Settings persistence
5. Fullscreen
6. Basic playlist

## P1 parity coverage and observable behavior criteria

The seven P1 rows in `docs/PARITY.md` map to the P1 loop above. Every platform compares against
these observable criteria; platform equivalents are allowed only where `docs/PARITY.md` says so,
and lower current statuses are rollout gaps rather than different scopes.

| P1 parity row | Linux reference observable behavior criteria | Automated verification map | Manual / unverified boundary |
| :--- | :--- | :--- | :--- |
| Local playback (picker/URI) | Opening an existing local path (including spaces/CJK/non-UTF-8 bytes), percent-encoded `file://` URI or CLI argument resolves to the local media source and plays with audio/video; directories play their first media file; missing/unrecognized files never open siblings; second CLI invocation forwards to the single running instance (and `--enqueue` appends); the native picker opens a file. | `linux_p1_open_file_and_url_source_resolution_acceptance`, `auto_renderer_loads_plays_seeks_and_shuts_down`, `non_utf8_local_path_plays_and_renders_thumbnail`, `source_from_arg_handles_paths_and_uris`, `source_from_arg_preserves_local_spaces_scheme_like_paths_and_remote_file_uris`, `source_from_arg_decodes_file_uris_and_localhost`, `open_source_scans_siblings_and_resumes`, `open_directory_plays_first_media_file`, `explicit_missing_or_unrecognized_file_never_opens_siblings`, CLI/IPC tests listed below | Native portal file picker and real desktop drag/drop require a Wayland/X11 session (unverified here). |
| Network URL playback (direct HTTP/HTTPS/HLS) | Direct HTTP/HTTPS/RTSP URLs remain `MediaSource::Uri`; a loopback HTTP stream opens, plays, seeks and reports metadata; Open URL accepts Play Now and Enqueue, rejects invalid URLs with a localized error without changing playback, and hides buffering indicator when not buffering. Direct playback must work without yt-dlp; HLS/external-network buffering and recovery are manual. | `linux_p1_open_file_and_url_source_resolution_acceptance`, `p1_local_http_url_opens_plays_and_seeks_headless`, `open_url_validates_and_supports_play_now_and_enqueue`, `open_url_modal_token_guard_rejects_stale_resolver_results`, `open_url_submit_flow_dispatches_trimmed_uri_play_now_and_enqueue` | Real external HTTPS/HLS/RTSP/RTMP streams, portal/network errors and buffering UI need network access and a desktop session (unverified here; yt-dlp playlist resolution is P3). |
| Transport: play/pause/seek/volume/speed | Play/pause halts frame uploads and resumes from the same position; absolute/chapter seeks land at the target; volume/mute/clamp 0-150% and speed 0.25x-4.0x persist only runtime volume and never overwrite the configured ad-hoc speed default; HUD/OSD reflects state and keybindings. | `auto_renderer_loads_plays_seeks_and_shuts_down`, `software_fallback_renders_bgra_frames_and_resizes`, `chapters_ab_loop_frame_step_screenshots_and_video_audio_controls`, `volume_speed_and_mute_commands_clamp`, `seek_and_resize_and_hwdec_commands`, `pause_and_eof_persist_position`, `pause_persists_position_and_resume_continues_from_there`, keymap/playback-action tests | Audible volume/speed changes, HUD sliders/key feedback and real audio-device output are manual (unverified here). |
| Audio/subtitle track switch | Multi-track MKV lists both audio and both subtitle tracks with language metadata and exactly one selected per type; switching audio updates selected state; switching subtitle updates the live cue; cycling/dual-subtitle state, track defaults and missing-track cleanup work; explicit audio/subtitle selections persist. | `p1_audio_and_subtitle_track_selection_headless`, `track_cycling_for_audio_and_dual_subtitles`, `tracks_updated_adopts_defaults_and_drops_missing_selection`, `tracks_updated_prefers_selected_audio_and_follows_external_subtitle`, `post_load_profile_match_reselects_matching_audio_and_subtitle_tracks`, `subtitle_transcript_and_delay_writeback_bind_to_selected_mpv_external_track`, `live_subtitle_cue_clears_on_load_stop_track_changes_and_eof`, `embedded_subtitle_emits_live_cue_events_from_muxed_mkv`, `embedded_subtitle_repeat_applies_sub_delay_once_with_headless_mpv`, `phase6_shaders_enhancements_visibility_sub_seek_languages_and_stats` | Audible audio-track switching, visible dual-subtitle rendering and track menus are manual (unverified here). |
| Settings persistence | XDG-style `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` resolve config/data paths; `config.toml` round-trips settings with Unix mode `0600`; `library.db` persists queue, cursor, history and track selections across restart; invalid TOML falls back to defaults without overwriting; runtime volume/window changes persist while ad-hoc speed does not. | `linux_p1_settings_and_playlist_persist_across_restart`, config save/load/clamp/legacy/atomic/mode tests, state `update_config_persists_and_emits_live_commands`, `runtime_preferences_persist_on_shutdown_but_ad_hoc_speed_does_not`, `shutdown_persists_position_and_queue_once`, `restored_queue_starts_on_toggle_pause`, `window_size_defaults_and_clamps`, `invalid_or_unreadable_config_disables_persistence_path`, `legacy_duplicate_profile_config_keeps_persistence_path` | Settings modal controls, live theme/language refresh and actual restart UI are manual (unverified here). |
| Basic playlist/queue | Launching/dragging multiple files loads ordered queue and plays the first; EOF auto-advances and stops at queue end with Repeat Off; previous/next and restart-first work; repeat off/all/one/shuffle semantics hold; reorder/remove/save/load named playlist and M3U import/export preserve order/URIs; saved queue/cursor restore from `library.db` and Play/Space resumes. | `p1_playlist_queue_advances_navigates_and_restores_headless`, `queue_operations_keep_cursor_consistent`, `repeat_off_advances_then_stops`, `repeat_one_repeats_on_eof_but_manual_next_advances`, `repeat_all_wraps_both_directions`, `shuffle_never_repeats_current_until_exhausted`, M3U parser/formatter tests, `auto_advance_repeat_all_wraps_and_repeat_one_replays`, `manual_next_previous_and_wrap`, `playlist_remove_move_and_clear`, `playlist_move_reorders_and_persists`, `enqueue_starts_when_idle_and_appends_when_playing`, `saved_playlist_workflow`, `m3u_import_and_export_through_controller` | Playlist drag grip reorder, repeat/shuffle HUD controls and native M3U dialogs are manual (unverified here). |
| Fullscreen / rotation / window | `F` and stage double-click toggle fullscreen without double-click toggling playback; Esc closes HUD menus before exiting fullscreen; Mini Player exits fullscreen first and normal window size/sidebar/pin restore; window size clamps/persists; desktop window resizing works. Desktop orientation rotation is not applicable on Linux/X11/Wayland; video rotation/pan/crop is the P3 transform contract. | `double_click_toggles_fullscreen_without_toggling_playback`, `escape_closes_popup_menus_before_exiting_fullscreen`, `open_hud_menu_closes_before_exiting_fullscreen`, `fullscreen_toggle_plan_enters_exits_and_exits_mini_first`, `window_size_defaults_and_clamps`, `software_fallback_renders_bgra_frames_and_resizes` | Real Wayland/X11 compositor fullscreen, monitor coverage, window-menu behavior and X11 pin are manual (unverified here). |

Additional parity note: item 1 above combines the two open-source parity rows (local picker/URI and
direct network URL); its automated tests cover both local and loopback-HTTP paths, while HLS and
external-network behavior remain manual checklist items.

## Verification status on Linux

| P1 item | Automated verification (local Linux run, `8d85e37`) | Manual desktop verification | Notes |
| :--- | :--- | :--- | :--- |
| 1. Open file and URL | Yes | Partial (live GNOME Wayland session): CLI local files incl. spaces/CJK, single-instance forwarding/rejection, and local HTTP loopback playback/seek observed; native portal picker, drag/drop and external HLS/yt-dlp unverified. | Local path, encoded `file://` URI, CLI forwarding and a real local HTTP URL are automated. Native file dialogs, external network streams/HLS and yt-dlp playlists are manual checklist items. |
| 2. Play / pause / seek / volume / speed | Yes | Partial (live GNOME Wayland session): MPRIS play/pause/seek/SetPosition/volume/rate and PipeWire `mpv` sink-input observed; audible output and HUD sliders/OSD visuals unverified. | Backend headless tests cover play/pause quiescence, absolute/chapter seeks, volume/mute and speed. Audible output, HUD sliders and real volume/speed perception are manual checklist items. |
| 3. Audio and subtitle track selection | Yes | Not observed live: audible track switching, rendered dual subtitles and track menus unverified (headless multi-track test passed). | Headless multi-track MKV test verifies two audio/two subtitle tracks, selected-track state and live cue text changes after switching. Audible track switching, dual subtitles and the track menus are manual checklist items. |
| 4. Settings persistence | Yes | Partial (live GNOME Wayland session): `config.toml` mode 0600, partial-config defaults, runtime volume persisted while ad-hoc speed reset, `library.db` history/queue persisted; Settings widgets/live theme refresh unverified. | New Linux XDG acceptance test round-trips `config.toml` (0600) and reopens `library.db` queue/history, including saved track choices. Settings UI controls and appearance/theme updates are manual checklist items. |
| 5. Fullscreen | Partial | Unverified: real compositor fullscreen/mini transitions were not exercised; helper tests passed. | UI helper tests cover double-click/escape/fullscreen ordering and window-size persistence is automated; actual compositor fullscreen across Wayland/X11 is a manual checklist item and remains unverified by tests. |
| 6. Basic playlist | Yes | Partial (live GNOME Wayland session): sibling queue scan, EOF auto-advance, MPRIS Next/Previous and saved queue/history persistence observed; drag reorder, HUD repeat/shuffle controls and M3U dialogs unverified. | Core queue tests plus a new headless real-file queue test verify load, EOF auto-advance, previous navigation and restart persistence. Playlist UI drag/reorder, repeat/shuffle controls and M3U dialogs are manual checklist items. |

### Automated tests and what they assert

Linux-owned tests added or strengthened for P1:

- `crates/lumina-platform/tests/linux_p1_acceptance.rs`
  - `linux_p1_open_file_and_url_source_resolution_acceptance` — resolves an existing local path
    containing spaces and CJK characters, round-trips its percent-encoded `file://` URI, decodes
    encoded `file://` paths, keeps network URLs (`http`/`https`/`rtsp`) as `MediaSource::Uri`, and
    keeps scheme-like local paths as `MediaSource::LocalPath`.
  - `linux_p1_settings_and_playlist_persist_across_restart` — sets `LUMINA_CONFIG_DIR` and
    `LUMINA_DATA_DIR` to temp XDG-style directories, verifies path resolution, saves and reloads
    `config.toml` with volume/speed/window size/subtitle and audio preferences/appearance/network
    settings, checks Unix mode `0600`, then saves and reopens `library.db` to verify queue items,
    cursor and history track selections survive restart.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`
  - `p1_audio_and_subtitle_track_selection_headless` — generates a two-audio, two-subtitle MKV
    with `ffmpeg`, asserts both audio and subtitle tracks are reported with language metadata and
    exactly one selected per type, switches the audio track and verifies the selected track via
    `TracksUpdated`, switches the subtitle track and verifies the live cue changes from the
    English to Spanish cue, and checks there are no backend errors.
  - `p1_local_http_url_opens_plays_and_seeks_headless` — serves generated MKV media from an
    in-process loopback HTTP server (including byte-range requests), loads it as
    `MediaSource::Uri("http://127.0.0.1:<port>/stream.mkv")`, verifies metadata and a non-empty
    rendered frame, seeks, pauses and shuts down cleanly.
  - `p1_playlist_queue_advances_navigates_and_restores_headless` — drives `PlaybackController`
    with two real generated audio files and a file-backed `LibraryDb`, verifies queue load,
    natural EOF auto-advance to the second item, `previous_track` reload, controller pause and
    volume/speed state, then `shutdown()` and reopens the database to assert the saved queue and
    cursor.

Existing shared tests that cover the same P1 items (read-only references; owners Compass for
core/platform/app/root manifests, Prism for shared UI, Chord for the shared playback engine,
Anchor for Linux platform/EGL/headless-playback tests and Beacon for shared CI/docs unless noted):

- Item 1 (open file/URL):
  - `crates/lumina-platform/src/lib.rs`: `source_from_arg_handles_paths_and_uris`,
    `source_from_arg_preserves_local_spaces_scheme_like_paths_and_remote_file_uris`,
    `source_from_arg_decodes_file_uris_and_localhost`.
  - `crates/lumina-core/src/state/tests.rs`: `open_source_scans_siblings_and_resumes`,
    `open_directory_plays_first_media_file`, `open_url_validates_and_supports_play_now_and_enqueue`,
    `explicit_missing_or_unrecognized_file_never_opens_siblings`.
  - `crates/lumina-app/src/main.rs`: `relative_cli_paths_resolve_against_invocation_cwd`,
    `ipc_request_carries_cli_launch_flags_and_reports_unsupported_forwarding`.
  - `crates/lumina-platform/src/ipc.rs`: `request_forwarding_round_trip`,
    `handler_result_is_reflected_in_reply`, `second_instance_is_detected_and_stale_socket_is_replaced`.
  - `crates/lumina-backend-mpv/tests/headless_playback.rs`:
    `auto_renderer_loads_plays_seeks_and_shuts_down` (local file load) and
    `non_utf8_local_path_plays_and_renders_thumbnail`.
- Item 2 (transport controls):
  - `crates/lumina-backend-mpv/tests/headless_playback.rs`:
    `auto_renderer_loads_plays_seeks_and_shuts_down` (play, seek to 1.5 s, speed 2.0, volume 55,
    mute/unmute, pause quiescence, resume, EOF and resume offset);
    `software_fallback_renders_bgra_frames_and_resizes`;
    `chapters_ab_loop_frame_step_screenshots_and_video_audio_controls`.
  - `crates/lumina-core/src/state/tests.rs`: `volume_speed_and_mute_commands_clamp`,
    `seek_and_resize_and_hwdec_commands`, `pause_and_eof_persist_position`,
    `pause_persists_position_and_resume_continues_from_there`.
  - `crates/lumina-ui/src/keymap.rs`: `all_default_actions_have_bindings`,
    `all_default_chords_parse_and_match_config_and_action_labels`,
    `playback_actions_are_scoped_to_player_context`.
- Item 3 (audio/subtitle track selection):
  - `crates/lumina-core/src/state/tests.rs`: `track_cycling_for_audio_and_dual_subtitles`,
    `tracks_updated_adopts_defaults_and_drops_missing_selection`,
    `tracks_updated_prefers_selected_audio_and_follows_external_subtitle`,
    `post_load_profile_match_reselects_matching_audio_and_subtitle_tracks`,
    `subtitle_transcript_and_delay_writeback_bind_to_selected_mpv_external_track`,
    `live_subtitle_cue_clears_on_load_stop_track_changes_and_eof`.
  - `crates/lumina-backend-mpv/tests/headless_playback.rs`:
    `embedded_subtitle_emits_live_cue_events_from_muxed_mkv`,
    `embedded_subtitle_repeat_applies_sub_delay_once_with_headless_mpv`,
    `phase6_shaders_enhancements_visibility_sub_seek_languages_and_stats`.
- Item 4 (settings persistence):
  - `crates/lumina-core/src/config.rs`: `save_and_load_from_explicit_path`,
    `toml_round_trip_and_custom_keybindings`, `partial_toml_uses_defaults_and_clamps_values`,
    `legacy_config_defaults_new_phase_1_5_fields`,
    `config_files_and_temp_files_are_owner_only_and_existing_modes_are_hardened`,
    `concurrent_atomic_config_saves_leave_only_complete_files`.
  - `crates/lumina-core/src/state/tests.rs`: `update_config_persists_and_emits_live_commands`,
    `runtime_preferences_persist_on_shutdown_but_ad_hoc_speed_does_not`,
    `shutdown_persists_position_and_queue_once`, `restored_queue_starts_on_toggle_pause`.
  - `crates/lumina-app/src/main.rs`: `window_size_defaults_and_clamps`,
    `invalid_or_unreadable_config_disables_persistence_path`,
    `legacy_duplicate_profile_config_keeps_persistence_path`.
- Item 5 (fullscreen):
  - `crates/lumina-ui/src/player/actions.rs`:
    `double_click_toggles_fullscreen_without_toggling_playback`,
    `escape_closes_popup_menus_before_exiting_fullscreen`.
  - `crates/lumina-ui/src/modals/command_palette.rs`:
    `open_hud_menu_closes_before_exiting_fullscreen`.
  - `crates/lumina-core/src/config.rs` / `crates/lumina-app/src/main.rs`: window-size
    persistence and clamping (`window_size_defaults_and_clamps`).
- Item 6 (basic playlist):
  - `crates/lumina-core/src/playlist.rs`: `queue_operations_keep_cursor_consistent`,
    `repeat_off_advances_then_stops`, `repeat_one_repeats_on_eof_but_manual_next_advances`,
    `repeat_all_wraps_both_directions`, `shuffle_never_repeats_current_until_exhausted`,
    `parse_m3u_handles_bom_comments_extinf_relative_paths_and_uris`,
    `format_m3u_emits_extm3u_absolute_paths_uris_and_round_trips`.
  - `crates/lumina-core/src/state/tests.rs`: `auto_advance_repeat_all_wraps_and_repeat_one_replays`,
    `manual_next_previous_and_wrap`, `playlist_remove_move_and_clear`,
    `playlist_move_reorders_and_persists`, `enqueue_starts_when_idle_and_appends_when_playing`,
    `saved_playlist_workflow`, `m3u_import_and_export_through_controller`,
    `shutdown_persists_position_and_queue_once`, `restored_queue_starts_on_toggle_pause`.

### Commands verified in this environment

Run from the repository root on Linux at baseline commit `8d85e37d81e19fbcfc397960f42bf276817e9de6`
with `ffmpeg` (libx264), libmpv 0.42.0 and `dbus-daemon` available (all exit 0):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p lumina-platform --test linux_p1_acceptance --locked
cargo test -p lumina-backend-mpv --test headless_playback --locked -- --nocapture
LUMINA_RENDERER=sw cargo test -p lumina-backend-mpv --test headless_playback --locked -- --nocapture
cargo test --workspace --locked
git diff --check
```

Results: `linux_p1_acceptance` 2 passed; full `headless_playback` 36 passed in both default EGL and
forced software renderer runs (including `p1_audio_and_subtitle_track_selection_headless`,
`p1_local_http_url_opens_plays_and_seeks_headless`,
`p1_playlist_queue_advances_navigates_and_restores_headless`,
`auto_renderer_loads_plays_seeks_and_shuts_down` and
`software_fallback_renders_bgra_frames_and_resizes`); workspace 1509 passed, 0 failed, 2 intentional
ignored asset-regeneration tests. The headless playback tests skip cleanly when `ffmpeg` with the
`libx264` encoder is unavailable; report skips rather than treating them as passes. The D-Bus
integration tests skip cleanly when `dbus-daemon` is unavailable. No skips occurred on this host.

## Manual P1 acceptance checklist

Run these steps on a Linux desktop session (Wayland or X11) with working audio output. Use isolated
config/data directories so manual checks do not mutate a personal profile:

```bash
P1_ROOT=$(mktemp -d)
mkdir -p "$P1_ROOT/media"
export LUMINA_CONFIG_DIR="$P1_ROOT/config/lumina-player"
export LUMINA_DATA_DIR="$P1_ROOT/data/lumina-player"

# Reproducible fixtures: one single-stream video, one two-audio/two-subtitle MKV,
# and two short audio files for playlist checks.
ffmpeg -nostdin -y -loglevel error \
  -f lavfi -i testsrc=duration=6:size=640x360:rate=30 \
  -f lavfi -i sine=frequency=440:duration=6 \
  -c:v libx264 -preset ultrafast -pix_fmt yuv420p \
  -c:a aac -b:a 96k "$P1_ROOT/media/single.mkv"
printf '1\n00:00:00,500 --> 00:00:05,500\nEnglish cue\n' > "$P1_ROOT/media/en.srt"
printf '1\n00:00:00,500 --> 00:00:05,500\nSpanish cue\n' > "$P1_ROOT/media/es.srt"
ffmpeg -nostdin -y -loglevel error \
  -f lavfi -i testsrc=duration=6:size=640x360:rate=30 \
  -f lavfi -i sine=frequency=440:duration=6 \
  -f lavfi -i sine=frequency=880:duration=6 \
  -i "$P1_ROOT/media/en.srt" -i "$P1_ROOT/media/es.srt" \
  -map 0:v:0 -map 1:a:0 -map 2:a:0 -map 3:0 -map 4:0 \
  -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -b:a 96k -c:s srt \
  -metadata:s:a:0 language=eng -metadata:s:a:0 title="English audio" \
  -metadata:s:a:1 language=jpn -metadata:s:a:1 title="Japanese audio" \
  -metadata:s:s:0 language=eng -metadata:s:s:0 title="English subtitles" \
  -metadata:s:s:1 language=spa -metadata:s:s:1 title="Spanish subtitles" \
  -disposition:s:0 default "$P1_ROOT/media/multitrack.mkv"
ffmpeg -nostdin -y -loglevel error -f lavfi -i sine=frequency=330:duration=4 -c:a aac -b:a 96k "$P1_ROOT/media/first.m4a"
ffmpeg -nostdin -y -loglevel error -f lavfi -i sine=frequency=550:duration=4 -c:a aac -b:a 96k "$P1_ROOT/media/second.m4a"

# Local HTTP server used for direct-URL playback checks.
python3 -m http.server 8765 --bind 127.0.0.1 --directory "$P1_ROOT/media" &
HTTP_PID=$!
```

Launch the app in another terminal with the same exported `LUMINA_CONFIG_DIR` / `LUMINA_DATA_DIR`
(for example `cargo run --locked -- "$P1_ROOT/media/single.mkv"` or the packaged binary from
`dist/`). Stop the HTTP server (`kill "$HTTP_PID"`) after the URL check.

### 1. Open file and open URL

1. Launch with `<single.mkv>` on the command line. Expected: the window opens, video plays with
   visible moving frames, the title bar/window title reflects `single.mkv`, and no error toast or
   black canvas appears.
2. While running, launch `lumina-player "$P1_ROOT/media/multitrack.mkv"` in another shell.
   Expected: the second invocation exits quickly and the existing window loads and raises for
   `multitrack.mkv` (single-instance IPC). Repeat with `--enqueue` and confirm it appends instead
   of replacing.
3. Press `Ctrl+O` and open a file with spaces/non-ASCII in its path. Expected: the file loads and
   plays; the dialog is a working XDG desktop portal/native picker.
4. Press `Ctrl+U` and enter `http://127.0.0.1:8765/single.mkv`; test both **Play Now** and
   **Enqueue** (for Enqueue, first play another file). Expected: the stream loads from the local
   HTTP server, plays, seeks and reports duration/metadata; an invalid URL shows a localized error
   and leaves current playback unchanged.
5. If the environment has network access, repeat with a direct external HTTPS/HLS URL and a
   yt-dlp-supported URL. Expected: buffering indicator appears only while buffering and playback
   recovers; external-network behavior is unverified when network access is unavailable.

### 2. Play / pause / seek / volume / speed

1. Start playback of `single.mkv`; press `Space` to pause and `Space` again to resume. Expected:
   paused video holds the current frame with no continuous CPU/GPU uploads; resume continues from
   the same position; OSD reflects Paused/Playing.
2. Seek with `Left`/`Right` (-5 s/+5 s), click on the HUD seek bar, and verify the timestamp and
   video frame update. Expected: no crash or desync, and position continues from the target.
3. Adjust volume with `Up`/`Down` and mute with `M`. Expected: OSD percentage changes in 5% steps
   (clamped 0–150%), audio level changes audibly, and mute/unmute restores the prior level.
4. Change speed with `]`/`[` and reset with `Backspace`; also try the speed menu presets. Expected:
   speed changes in 0.25x steps within 0.25x–4.0x, audio remains intelligible/frame advances at the
   new rate, and reset returns to 1.0x.
5. Open Settings → Playback after changing volume and verify saved runtime volume persists after
   restart (speed changes are intentionally ad-hoc and must not overwrite the configured default).

### 3. Audio and subtitle track selection

1. Open `multitrack.mkv`. Press `A` (or use the Audio menu in the HUD). Expected: both
   "English audio" and "Japanese audio" tracks are listed; cycling selects each track, the active
   item is highlighted, playback continues without errors, and the audible tone/voice changes
   between the 440 Hz and 880 Hz test tracks.
2. Press `V` (or use the Subtitles menu). Expected: "English subtitles" and "Spanish subtitles" are
   listed; selecting each shows the corresponding cue ("English cue" / "Spanish cue") over the
   video, and cycling to Off hides subtitles.
3. Press `Shift+V` to add the other subtitle as secondary bilingual subtitles. Expected: both cues
   appear without the primary selection being overwritten, and `U` toggles subtitle visibility.
4. Press `Z`/`X` to adjust subtitle delay. Expected: cue timing shifts by 0.1 s with OSD feedback
   and returns correctly with the opposite key.

### 4. Settings persistence

1. Open Settings (`Ctrl+,`) and change volume, playback defaults (for example default repeat mode
   or hardware decoding), subtitle scale/position/preferred languages, appearance language/theme,
   and network cache/readahead values. Close Settings.
2. Resize the window to a non-default size, then exit the app normally (`Ctrl+Q` or window close).
   Expected: a clean exit with no error dialog.
3. Inspect `$LUMINA_CONFIG_DIR/config.toml` and `$LUMINA_DATA_DIR/`. Expected: the file contains the
   changed values, `config.toml` has mode `0600`, and `library.db` exists under the data directory.
4. Relaunch the app with the same directories. Expected: changed settings, language/theme, window
   size, queue and playback history/resume state are restored; speed ad-hoc changes did not mutate
   the saved default speed.
5. Optional compatibility check: replace `config.toml` with invalid TOML and launch. Expected: the
   app runs with defaults, warns in logs, and does not overwrite the invalid file on exit.

### 5. Fullscreen

1. Play `single.mkv`, then press `F` and double-click the video stage separately. Expected: both
   toggle fullscreen; double-click does not also toggle play/pause.
2. While fullscreen, move the mouse and verify HUD controls appear and auto-hide, and playback
   continues. Press `Esc` (with no menu/modal open) or `F` again. Expected: exits fullscreen and
   restores the previous windowed size and sidebar state.
3. With a HUD menu open in fullscreen, press `Esc` twice. Expected: first press closes the menu
   only, second press exits fullscreen (playback remains unpaused).
4. Test on Wayland (for example niri/sway/GNOME) and, if available, X11. Expected: compositor
   fullscreen covers the active monitor and exits cleanly. Note whether the session is Wayland or
   X11 in the report; runtime compositor behavior is not covered by automated tests.
5. Enter Mini Player (`Ctrl+M`) while fullscreen and exit it. Expected: fullscreen is exited before
   entering mini mode and normal window size/state returns cleanly. Relaunch after exiting in mini
   mode and verify the restored window is a normal windowed size.

### 6. Basic playlist

1. Launch with multiple files (`lumina-player first.m4a second.m4a` or drag/drop two files). Open
   the Playlist sidebar tab (`L` cycles tabs if hidden). Expected: both items appear in order, the
   current item is highlighted, and `first.m4a` starts playing.
2. Let `first.m4a` reach EOF without interaction. Expected: playback automatically advances to
   `second.m4a` (title/current highlight updates); at the end of the last item playback stops with
   Repeat Off.
3. Use `N`/`P` and the HUD previous/next buttons. Expected: navigation moves between queue items
   without errors; previous at the first item restarts it.
4. Cycle repeat mode (repeat off/all/one/shuffle) from the HUD. Expected: Repeat All wraps at EOF,
   Repeat One replays the current item on EOF but manual Next still advances, and Shuffle changes
   order without repeating the current item until the queue is exhausted.
5. Reorder queue rows by dragging the grip handle, remove one row, and save/reload a named playlist
   from the Saved tab. Expected: order and membership survive UI actions; current playback remains
   consistent with cursor changes.
6. With Repeat Off and the queue playing, exit and relaunch without CLI media. Expected: the saved
   queue and cursor are restored from `library.db`; pressing Play (or `Space`) starts the restored
   current item.
7. Optional: export the queue to `.m3u` and re-import it. Expected: titles/URIs round-trip and
   network URIs remain URLs.

## Local manual verification record (2026-12-19, GNOME Wayland/Mutter)

Environment: Arch Linux x86_64; live GNOME/Mutter Wayland session (`DISPLAY=:0`,
`WAYLAND_DISPLAY=wayland-0`), NVIDIA RTX 3050/Intel GPUs, libmpv 0.42.0, ffmpeg, dbus-daemon,
PipeWire-Pulse. The release binary (`cargo build --release --locked`) was launched with isolated
`LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR`/`LUMINA_SOCKET` under `/tmp/anchor-linux-verify/manual/`;
no personal profile or system setting was modified. Evidence logs/session databases are in
`/tmp/anchor-linux-verify/manual/session{1..5}/` and `/tmp/anchor-linux-verify/logs/`.

Observed from the running app:

- Default renderer log: `libmpv engine started (mpv mpv v0.42.0) renderer="EGL/OpenGL (FBO + double PBO)"`
  with OpenGL 3.3.0 on the NVIDIA RTX 3050 and continuous frame publication; `LUMINA_RENDERER=sw`
  logged `Software (libmpv SW)` and played/quit cleanly.
- MPRIS on the real user session bus via `busctl`: `OpenUri` (local `file://` and loopback
  `http://127.0.0.1:8765/p1/long.mkv`), Pause (position held at 232999 us), Play, `SetPosition`
  (5000000 us), `Seek` (+2 s), stale-track `SetPosition` ignored (no jump to 25 s), Volume
  0.45→0.75, Rate 1.5→1.0, LoopStatus Track/Playlist/None, Shuffle true/false, PlayPause, Stop,
  Next/Previous, Quit. Audio-only tagged `cover.flac` published title/artist/album and cached
  `mpris:artUrl`.
- Active PipeWire sink-input (`application.name = "mpv"`) observed while media played; audible
  output, device switching and loudness/EQ perception were not human-verified.
- Real `org.freedesktop.ScreenSaver` `Inhibit`/`UnInhibit` calls with `Lumina Player`/`Playing media`
  and cookie release on pause/EOF/stop/quit; app debug log recorded acquired/released transitions.
- Real `org.freedesktop.Notifications` `Notify` calls on track change with `Lumina Player`,
  `lumina-player` icon, track title and `Now playing`; `cover.flac` notification carried
  `Cover Artist · Cover Album` and the `image-path` cached artwork hint.
- CLI/IPC: second invocation forwarded a local path containing spaces/CJK in ~354 ms and exited
  0; `--enqueue` exited 0; `--software-render` forwarded to a running primary was rejected with a
  clear error; single-instance forwarding and sibling queue expansion/auto-advance/Next/Previous
  worked. No portal file picker or desktop drag/drop was exercised.
- Config/data persistence: `LUMINA_CONFIG_DIR/config.toml` mode 0600, partial config gained full
  defaults on exit, volume 80.0 persisted while ad-hoc speed reset to 1.0, `library.db` contained
  11 history rows and saved queue state, artwork cache was written.
- Native window pixels/screenshots, fullscreen/mini-player/compositor window-menu behavior, X11
  pin, keyboard/mouse/gesture input, HUD/OSD visuals, subtitle rendering, audio-track switching,
  external HTTPS/HLS/yt-dlp, and XDG portal dialogs were NOT observed and remain unverified.

## Known automated coverage gaps (out-of-scope owners)

- Real audio output (audible volume/speed, output device routing, audible audio-track switching) is
  not covered headlessly because tests force `ao=null`; covered by manual items 2–3.
- Real compositor fullscreen behavior in `crates/lumina-ui/src/player/actions.rs::action_toggle_fullscreen`
  (GPUI `Window::toggle_fullscreen`) has only pure helper tests; a window-level GPUI test is
  Prism-owned. Covered by manual item 5.
- Settings UI save/apply wiring in `crates/lumina-ui/src/modals/settings.rs` and the Open URL modal
  flow in `crates/lumina-ui/src/player/actions.rs` are not widget-tested; proposed UI-level tests
  belong to Prism. Core config/controller tests and the new Linux acceptance test cover the
  persistence and command paths.
- The shared Linux manual verification checklist is in Beacon-owned `docs/TESTING.md`; a cross-link
  to this Linux-owned P1 checklist requires a Beacon change (reported separately).
