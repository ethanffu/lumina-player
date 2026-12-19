# Linux P3 acceptance verification

Status: Anchor Linux P3 acceptance map, reference behavior contract and manual checklist (Item 15,
W0 Linux reference behavior freeze). This is the single Linux reference acceptance contract that
every platform compares against for the P3 feature-parity tier. It records the observable Linux
behavior criteria, the exact automated tests that cover each non-exempt P3 feature, and the
desktop-only checks that remain manual or unverified. It is Linux-owned; the shared testing summary
in `docs/TESTING.md`, the parity matrix in `docs/PARITY.md` and the verification register in
`docs/VERIFICATION.md` remain Beacon-owned.

Scope rules:

- Every P3 feature group in `docs/PARITY.md` is listed below: advanced subtitle tools, audio
  engine, video transforms/crop/rotate/deinterlace, HDR/tone mapping/color, GLSL shaders/mpv-only
  filters, seek thumbnails, danmaku, yt-dlp stream resolution, ffmpeg export/contact
  sheets/subtitle burn-in/embedded transcript extraction, playback profiles/smart chapter
  skip/bookmarks, and sleep timer/watch stats/continue watching.
- The only permitted exclusions are the owner-approved mobile exemptions in `docs/PARITY.md`
  "Mobile exemptions" (repeated below). Every other P3 feature must match the Linux observable
  criteria on every platform; platform equivalents are allowed for desktop-only integrations but
  capability flags are not a blanket exemption.
- Automated verification evidence for this document was produced on a Linux host at baseline
  commit `8d85e37d81e19fbcfc397960f42bf276817e9de6` (2026-12-19): `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets --locked -- -D warnings` (exit 0), and
  `cargo test --workspace --locked` (exit 0; 1509 passed, 0 failed, 2 intentional ignored asset
  regenerators) with `ffmpeg` (libx264/libwebp)/libmpv 0.42.0/dbus-daemon present. Targeted Linux
  suites and `cargo test -p lumina-backend-mpv --test headless_playback --locked -- --nocapture`
  passed (36 passed in both default EGL and `LUMINA_RENDERER=sw` runs). Historical W0 baseline
  evidence was `e18258358ee7daeba3a63639dc74dafd9279f93f` (CI run `50341567137`). The manual
  desktop checklist below was only partially observed on a live GNOME Wayland/Mutter session (see
  "Local manual verification record"); rendered pixels/compositor interactions, external
  network/OpenSubtitles/LRCLIB, hardware decode, HDR output, shader visuals, export modal UI, and
  real suspend/lock remain unverified.
- Tests listed under `crates/lumina-backend-mpv/tests/headless_playback.rs` skip cleanly when
  `ffmpeg` (with `libx264`/codec support required by the specific test) is unavailable; report
  skips rather than treating them as passes. Real audio output, GPU/EGL rendering, rendered
  subtitle/danmaku pixels, compositor interaction, tray/notification hosts and external network
  services remain manual even where headless tests pass.

## P3 mobile exemptions and graceful-degradation expectations

Copied from the owner-approved 2026-12-18 list in `docs/PARITY.md` "Mobile exemptions". No other
P3 exemption may be added without owner approval; platform docs cannot add exemptions.

| P3 feature group | Mobile status | Owner-approved reason and required graceful degradation |
| :--- | :--- | :--- |
| GLSL shader stack / mpv-only filters | Exempt on Android, iOS/iPadOS, HarmonyOS phone/tablet and PC | mpv/GLSL filter graph not available on mobile backends (owner-approved carve-out). Mobile must disable or hide deband, motion interpolation, shader stack/presets and mpv-only options through capability negotiation, or explain why they are unavailable. It must never crash or silently accept an unsupported setting. |
| yt-dlp stream resolution | Exempt on Android, iOS/iPadOS, HarmonyOS phone/tablet and PC | External yt-dlp CLI unavailable in the mobile sandbox. Mobile must hide/disable or explain the Resolve Playlist (yt-dlp) action and stream-quality yt-dlp options through capabilities without spawning yt-dlp. Direct HTTP/HTTPS/HLS playback must still work without yt-dlp. |
| ffmpeg export / contact sheets / subtitle burn-in / embedded transcript extraction | Exempt on Android, iOS/iPadOS, HarmonyOS phone/tablet and PC | External ffmpeg CLI unavailable in the mobile sandbox. Mobile must hide/disable or explain clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction through capability negotiation. Non-ffmpeg P3 surfaces, including external transcript parsing, search/copy/sentence repeat and subtitle delay write-back, are not exempt and must match Linux. |

Additional owner-approved rules that apply to all platforms:

- Desktop-only integrations map to platform equivalents rather than literal parity: MPRIS, SMTC,
  tray/menu-bar, EWMH pin and Unix IPC map to AVSession, Now Playing/MediaSession/notification
  controls and platform single-instance handling.
- Mobile sandbox config/data/temp directories must be injected by the host with no XDG
  assumptions (the OHOS bridge `init` options already inject `dataDir`/`configDir` and set core
  overrides; hosts supply sandbox paths).
- Exemptions must disable or hide the affected control, or explain it through capability
  negotiation; they must never crash or silently fail. Mobile must still meet the P1/P2 core
  experience and all non-exempt P3 features to the Linux baseline.
- Windows and macOS are not exempt from any P3 group; macOS HDR/10-bit and the GPU renderer are
  currently deferred (`Partial` in `docs/PARITY.md`) and must close to the Linux criteria, not be
  reclassified as exempt.

Capability-negotiation verification already on `main`:

- `crates/lumina-core/src/backend.rs`: `desktop_full_capabilities_are_default_and_cover_all_features`,
  `restricted_capabilities_gate_commands_and_ranges`,
  `source_capability_helpers_match_declared_features`; `crates/lumina-core/src/state/tests.rs`:
  `default_backend_capabilities_match_desktop_full`,
  `restricted_capabilities_normalize_initial_state_and_skip_unsupported_commands`,
  `unsupported_source_load_reports_error_without_leaving_loading_state`,
  `capabilities_changed_event_updates_snapshot_and_normalizes_state`.
- `crates/lumina-core/src/platform_capabilities.rs`: `defaults_follow_compile_time_platform_predicates`,
  `serde_missing_fields_use_platform_default`.
- `crates/lumina-ui/src/capabilities.rs`: `default_capabilities_are_full_desktop_set`,
  `missing_feature_is_not_supported`, `volume_clamps_to_range_and_boost_feature`,
  `speed_clamps_to_backend_range`,
  `online_subtitle_search_requires_external_subtitles_and_network`,
  `external_tool_helpers_follow_platform_capabilities`.
- `crates/lumina-ui/src/modals/settings.rs`:
  `settings_capability_gates_clamp_save_and_reset_drafts`,
  `settings_save_capability_gating_applies_through_controller_persistence`;
  `crates/lumina-ui/src/modals/settings_video.rs`:
  `video_hwdec_modes_filter_by_capabilities_and_fallback_to_all`;
  `crates/lumina-ui/src/modals/settings_profiles.rs`:
  `profile_hwdec_choices_filter_by_capabilities_and_fallback_to_all`;
  `crates/lumina-ui/src/modals/dialogs.rs`:
  `open_url_resolve_gate_handles_disabled_external_tools_and_playlists`.
- Tool/export capability gates: `crates/lumina-core/src/stream.rs`
  `detect_ytdl_respects_injected_capabilities`, `ensure_ytdl_available_respects_capabilities`,
  `resolve_ytdl_playlist_mobile_disabled_does_not_spawn`; `crates/lumina-core/src/export.rs`
  `ffmpeg_detection_respects_injected_capabilities`, `ensure_ffmpeg_available_respects_capabilities`.

These tests assert the shared policy only (capabilities gate the command/UI path and the mobile
tool helper refuses to spawn). Actual device UI hiding/explanation and device runtime remain the
owning mobile platform's verification responsibility.

## P3 feature matrix and observable behavior criteria

| P3 feature group | Linux observable behavior criteria (reference contract) | Automated status | Manual desktop status |
| :--- | :--- | :--- | :--- |
| 1. Advanced subtitle tools | Transcript sidebar follows the selected external or embedded subtitle track and supports live search, click-to-seek, copy-all and sentence repeat; manual encoding override reloads the selected subtitle and reparses the transcript; delay write-back shifts `.srt`/`.vtt`/`.ass`/`.ssa` atomically with encoding preservation and returns `sub-delay` to zero, refusing extracted cache/read-only/zero-cue targets; secondary subtitle position/scale style independently (secondary color/bold warn non-fatally on current libmpv 0.42 and are not enforceable); visibility, `sub-seek` cue navigation and preferred audio/subtitle languages work; online OpenSubtitles search/download resolves safely with bounded redirects/DNS/proxy fail-closed; synchronized lyrics load from sidecar/embedded/online/plain cache with offset controls only for synced lyrics. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only (see Local manual verification record): rendered pixels/fonts, Transcript UI, Settings widgets, OpenSubtitles/LRCLIB network/API-key flows and secondary color/bold enforcement unverified. |
| 2. Audio engine (EQ/crossfade/gapless/ReplayGain/channel mix) | Session-persistent 10-band ISO EQ with presets/custom presets, loudness normalization (`dynaudnorm`/`loudnorm`), channel mix (`Auto`/`StereoDownmix`/`Mono`/`NightMode`), ReplayGain mode/preamp, gapless modes (`Off`/`Weak`/`On`) and audio delay apply live and persist; crossfade ramps audio-only tracks and is bypassed for video, Repeat One and contiguous CUE tracks; CUE sheets expand into tracks with constrained seeks/restarts, track-relative timeline and seamless same-file switching; audio visualizer/analysis runs only for local audio when enabled and pauses/stops cleanly. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: PipeWire `mpv` sink-input and tagged-artwork metadata observed; audible EQ/crossfade/gapless/CUE smoothness, device switching and visualizer/backdrop visuals unverified. |
| 3. Video transforms / crop / rotate / deinterlace | Per-file rotation (90/180/270), horizontal/vertical flip, aspect override, zoom/pan reset on load while session color adjustments persist; crop modes `Off`/`AutoDetect`/`2.35:1`/`16:9`/`4:3`/`Custom` apply through `@lumina_crop`, compose with flips and source-coordinate rotation, and reset per load; deinterlace `Off`/`Auto`/`On`; frame stepping while paused; chapters and A-B loop; screenshots (subtitles/video-only) write valid PNG/JPEG and report failures. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: visible rotation/flip/crop/deinterlace, frame-step smoothness, A-B UI, screenshot viewing and gesture input unverified. |
| 4. HDR / tone mapping / color | All tone-mapping modes (`Auto`/`Clip`/`Hable`/`Reinhard`/`BT.2390`/`Spline`) serialize/apply with `hdr-compute-peak=auto`; color adjustments (brightness/contrast/saturation/gamma/hue) persist for the session; diagnostics/snapshot expose color/HDR transfer (`pq`/`hlg`), active deinterlace and tone mapping. macOS SDR-only v1 is a documented `Partial` progress gap, not an exemption. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: default EGL renderer used an NVIDIA SDR `Bgra8` FBO/PBO path; real HDR PQ/HLG content, display tone-mapping appearance and GPU HDR color output unverified (no HDR-capable display session; Linux EGL output is SDR Bgra8). |
| 5. GLSL shaders / mpv-only filters | Shader stack applies `.glsl`/`.hook` files through `change-list glsl-shaders`, skips missing files with a non-fatal warning and exposes active count/presets; deband and motion interpolation toggle live; extra mpv options apply at startup with the safety blocklist rejecting core options with non-fatal warnings. Mobile is exempt only for the owner-approved mpv/GLSL filter carve-out with capability degradation. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: default EGL and forced software renderer launches logged the expected renderer; GPU shader visuals, preset-pill UI, software-renderer OSD hint and advanced-options restart behavior unverified. |
| 6. Seek thumbnails | Hovering the seek bar shows a floating preview with timestamp, active chapter and nearest bookmark; local videos lazily render isolated `200x112` BGRA thumbnails with bucket quantization, coalescing, cache/LRU eviction and clean shutdown; network/audio sources skip thumbnails and show timestamp/chapter pill; toggle respects `seek_thumbnails`. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: interactive hover card, chapter/bookmark marker alignment, smooth hover scrolling and GPU image cleanup unverified. |
| 7. Danmaku | Bilibili XML and simple JSON danmaku parse with UTF-8/GB18030 and XML entity handling; sidecar `<video-stem>.xml`, manual picker and drag/drop load danmaku; deterministic anti-overlap lane layout for scrolling and top/bottom fixed comments honors opacity, font scale, region, scroll duration and keyword blocklist; disabled/empty/paused overlays do no work. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: rendered overlay motion/legibility, manual picker/drag-drop XML and Settings controls unverified. |
| 8. yt-dlp stream resolution | Direct HTTP/HTTPS/HLS/RTSP/RTMP works without yt-dlp; configured/PATH yt-dlp detection, quality presets, proxy/User-Agent/Referer/headers (private owner-only config file, never argv/logs) and async bounded playlist resolution produce titled/duration queue items; stream-quality changes reload active URI at current position preserving paused state, CUE title/range and clearing stale metadata; mobile yt-dlp resolution is exempt with capability degradation and direct URLs still required. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: local loopback HTTP playback/seek via MPRIS OpenUri observed; external HTTPS/HLS/yt-dlp playlists (yt-dlp absent), resolver UX and network settings masking unverified. |
| 9. ffmpeg export / contact sheets / subtitle burn-in / embedded transcript extraction | Copy MKV, audio-only MKA, H.264 MP4, GIF and WebP exports stream progress, honor cooperative cancel/bounded timeout, reserve output atomically and never clobber existing files; burn-in supports external/embedded text subtitles, delay, encoding, styles, ASS override and bilingual secondary tracks; contact sheets render 3x3/4x4/5x5 PNGs with headers/timestamps; embedded transcript extraction uses deterministic cache, atomic publication, cancellation and stale-generation rejection. Mobile ffmpeg CLI features are exempt with capability degradation; external transcript parsing/search/copy/repeat and delay write-back are not exempt. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: interactive Export modal/progress/cancel, contact-sheet preview/open, native dialogs, exported-clip playback and GUI burn-in visual comparison unverified (headless real-ffmpeg tests passed; ffmpeg had libx264/libwebp/gif/aac). |
| 10. Playback profiles / smart chapter skip / bookmarks | Profiles AND-match conditions with specificity/config-order tie-breaking, manual-only empty conditions, validated/clamped overrides that layer without mutating base config and restore cleanly, auto-match on load/first height/HDR stats unless pinned, cycle/capture/editor/duplicate/reorder/templates; chapter classification supports EN/CJK/word-boundary markers with Prompt/Auto-Skip/Off, dismiss/anti-loop state and final-outro watched/resume handling; timestamp and segment bookmarks persist in SQLite, jump/rename/delete/load-as-A-B, and export Anki TSV/CSV/Markdown atomically. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: profile editor/badges, skip pill, bookmark modal/edit/rename and native export dialogs unverified. |
| 11. Sleep timer / watch stats / continue watching | Countdown presets/extend/cancel and EOF interception support Pause/Quit/Suspend/Lock actions, amber title-bar/HUD/context-menu indicators and safe non-fatal fallback when suspend/lock backends are unavailable; watch time accumulates only while playing (seek jumps ignored), Stats summary/reset works, and the Welcome Continue Watching shelf shows up to four resumable cards with title/progress/remaining and click-to-resume. | Automated tests pass (see test mapping) | Not fully executed; partial live-session observations only: live countdown UI, HUD/context-menu sleep controls, Stats layout/reset confirmation, Welcome shelf interaction and real system suspend/lock unverified (real suspend/lock intentionally NOT triggered). |

Cross-cutting P3 feature surfaces in `docs/FEATURES.md` that are mapped into the groups or listed
separately below: synchronized lyrics/online LRC/plain cache, CUE sheet multi-track playback and
track-relative timeline, Media Info Inspector and enhanced diagnostics overlay, audio visualizer
and dynamic backdrop, and `[advanced] extra_mpv_options`.

## Automated coverage map (test names and what they assert)

### 1. Advanced subtitle tools and synchronized lyrics

- `crates/lumina-core/src/subtitles.rs`:
  `parses_srt_cues_and_active_lookup`, `parses_vtt_with_header_notes_and_markup`,
  `parses_ass_and_strips_override_tags`,
  `decodes_supported_encodings_and_auto_detection`,
  `loads_file_and_normalizes_codepage_labels`,
  `auto_detection_and_encoding_preserving_writeback`,
  `explicit_unknown_codepage_label_is_rejected_in_parse_and_writeback`,
  `formats_and_shifts_srt_timestamps_clamping_negative`,
  `shift_srt_rewrites_only_timing_lines_and_preserves_time_like_body_text`,
  `shift_srt_handles_cr_only_and_preserves_endings`,
  `shift_srt_handles_utf8_bom_without_cue_index_and_preserves_bom`,
  `save_shifted_srt_respects_configured_encoding_and_never_writes_lossy_output`,
  `saves_shifted_srt_atomically`,
  `shift_vtt_preserves_header_notes_styles_settings_and_clamps_negative`,
  `shift_vtt_only_shifts_first_valid_timing_line_per_cue`,
  `vtt_keyword_blocks_require_boundaries_and_identifier_cues_are_shifted`,
  `shift_ass_preserves_metadata_styles_comments_and_custom_format`,
  `shift_subtitle_file_handles_vtt_ass_ssa_and_preserves_encoding`,
  `shift_subtitle_file_rejects_zero_cues_without_modifying_file`,
  `writeback_refuses_readonly_symlink_and_nonregular_targets_safely`,
  `atomic_write_retries_bounded_collisions_and_cleans_only_owned_temp_files`,
  `atomic_write_uses_private_temp_and_preserves_regular_permissions`,
  `atomic_write_concurrent_targets_use_distinct_temp_files` — assert SRT/VTT/ASS/SSA parsing,
  encoding detection/preservation, delay shifting with clamping, atomic write safety and refusal
  of unsafe targets.
- `crates/lumina-core/src/sub_search.rs`:
  `computes_standard_opensubtitles_hash`, `parses_search_and_download_json`,
  `filename_fallback_and_download_dir_resolution`,
  `search_request_prefers_hash_then_filename_fallback`,
  `client_requires_api_key_without_leaking_it`, `opensubtitles_hash_rejects_files_under_64_kib`,
  `download_link_validation_blocks_ssrf_and_allows_local_mock_origin`,
  `search_for_media_preserves_languages_without_media_path`,
  `download_to_accepts_same_origin_local_mock_server`,
  `download_to_accepts_partial_content_with_body`,
  `download_to_rejects_non_success_statuses_without_writing`,
  `download_to_rejects_empty_and_blank_bodies_without_writing`,
  `concurrent_downloads_keep_all_subtitles`,
  `download_ip_validation_blocks_private_and_mapped_ipv6_addresses`,
  `download_ip_validation_blocks_reserved_and_transition_ranges`,
  `pinned_resolver_uses_only_prevalidated_addresses`,
  `redirect_locations_resolve_relative_to_the_current_url`,
  `download_to_follows_validated_redirects`,
  `download_to_rejects_forbidden_redirect_targets_without_fetching_them`,
  `download_to_enforces_redirect_limit`,
  `download_proxy_policy_allows_direct_only_when_no_proxy_applies`,
  `download_to_fails_closed_before_dns_or_get_when_proxy_applies`,
  `local_mock_download_succeeds_with_explicit_exempt_proxy`,
  `download_proxy_policy_is_checked_after_redirect_resolution` — assert OpenSubtitles hash/search
  fallback, API-key redaction, SSRF/DNS/redirect/proxy download safety and concurrent download
  retention.
- `crates/lumina-core/src/state/tests.rs`:
  `subtitle_study_transcript_sentence_repeat_encoding_and_delay_writeback`,
  `subtitle_document_revision_tracks_reload_clear_and_same_size_replacement`,
  `subtitle_delay_writeback_supports_vtt_ass_ssa_and_rejects_extracted_cache`,
  `subtitle_delay_writeback_rejects_zero_cues_and_unwritable_targets_without_resetting`,
  `subtitle_delay_writeback_emits_structured_outcomes_for_zero_missing_unsupported_and_many_cues`,
  `update_config_codepage_change_reparses_selected_transcript`,
  `embedded_subtitle_stream_ordinal_excludes_external_tracks`,
  `embedded_subtitle_document_populates_transcript_and_sentence_repeat_only`,
  `embedded_subtitle_revision_tracks_same_size_replacement_clear_and_external_transitions`,
  `stale_embedded_extraction_with_same_track_id_is_rejected_after_media_switch`,
  `embedded_live_subtitle_cue_sentence_repeat_fallback_priority_and_delay`,
  `live_subtitle_cue_clears_on_load_stop_track_changes_and_eof`,
  `live_subtitle_cue_rejects_invalid_timings_and_handles_delay_once`,
  `stale_live_subtitle_cue_events_are_dropped_during_backend_markers`,
  `phase_5_av_subtitle_audio_device_and_stats_controller_commands`,
  `phase_6_controller_shader_stack_presets_enhancements_subtitles_and_languages`,
  `subtitle_transcript_and_delay_writeback_bind_to_selected_mpv_external_track` — assert selected
  track binding, transcript revision/stale result rejection, codepage reload, delay write-back
  outcomes, embedded extraction separation and sentence-repeat delay semantics.
- `crates/lumina-ui/src/transcript_panel.rs`:
  `copy_all_filters_matching_cues_in_subtitle_order`,
  `copy_all_empty_query_copies_all_and_no_matches_returns_none`,
  `copy_all_preserves_multiline_cues`,
  `large_filtered_rows_preserve_source_indices_and_active_mapping`,
  `transcript_search_cache_reuses_matches_and_invalidates_on_revision_filter_and_clear`,
  `transcript_search_cache_invalidates_same_size_embedded_documents_for_identical_query`,
  `empty_transcript_states_materialize_no_rows`, `copy_all_labels_are_localized`,
  `embedded_transcript_states_are_localized` — assert transcript filtering/copy-all/search cache
  invalidation and localized empty/embedded states.
- `crates/lumina-ui/src/player/actions.rs`:
  `embedded_transcript_request_identity_rejects_stale_tokens_and_tracks`,
  `embedded_transcript_view_states_cover_supported_track_outcomes` — assert embedded transcript
  request identity and supported/unsupported view states.
- `crates/lumina-ui/src/modals/subtitle_search.rs`:
  `subtitle_request_is_only_current_for_same_source`,
  `stale_subtitle_search_result_is_rejected_after_query_or_language_edit`,
  `subtitle_search_and_download_tokens_are_independent`,
  `overlapping_subtitle_search_and_download_are_blocked`,
  `subtitle_selection_stays_within_result_bounds` — assert stale-result guards, independent
  search/download tokens, concurrency locks and bounded selection.
- `crates/lumina-core/src/config.rs`:
  `subtitle_study_config_validates_secondary_fields_and_redacts_api_key`,
  `phase_5_legacy_defaults_validation_and_color_helpers` — assert secondary style clamping and
  secret redaction.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `subtitle_style_and_hwdec_switching_execute_cleanly`,
  `phase5_av_controls_subtitle_styling_normalization_and_audio_devices`,
  `phase6_shaders_enhancements_visibility_sub_seek_languages_and_stats`,
  `embedded_subtitle_emits_live_cue_events_from_muxed_mkv`,
  `embedded_subtitle_repeat_applies_sub_delay_once_with_headless_mpv`,
  `p1_audio_and_subtitle_track_selection_headless`,
  `p2_external_subtitle_discovery_and_basic_styling_headless` — assert live style commands,
  cue events, delay handling, visibility/cue-seek/language commands and external sidecar loading
  produce no backend failures (the latter three/four are shared with P1/P2).
- Synchronized lyrics and LRCLIB:
  `crates/lumina-core/src/lyrics.rs`: `parses_timestamps_multi_stamps_offset_and_translations`,
  `active_index_accounts_for_offset_and_boundaries`,
  `empty_timed_lines_clear_active_highlight_during_instrumental_breaks`,
  `clear_markers_do_not_drop_same_timestamp_translations_or_lyrics`,
  `plain_text_and_empty_input_fallbacks`, `offset_tuning_updates_tag_and_saves_atomically`,
  `decode_handles_utf8_bom_utf16_and_gb18030`,
  `sidecar_discovery_prefers_file_and_is_case_insensitive`,
  `parse_timestamp_caps_fraction_digits_and_rejects_non_finite`,
  `parse_lrc_strips_utf8_bom`, `lyrics_precedence_prefers_synced_sources_over_plain_cache`,
  `update_offset_replaces_inline_and_removes_duplicate_tags`,
  `update_offset_preserves_crlf_cr_and_trailing_newline`,
  `save_lrc_offset_preserves_original_encoding_and_bom`,
  `write_atomic_retries_collisions_and_preserves_foreign_temp_files`,
  `write_atomic_concurrent_same_target_leaves_no_temps`,
  `no_clobber_publish_is_exclusive_and_symlink_safe`,
  `write_atomic_refuses_symlink_readonly_and_nonregular_targets` — assert LRC parsing, offset,
  encoding, precedence and atomic/no-clobber writes.
  `crates/lumina-core/src/lyrics_online.rs`: `builds_encoded_get_and_search_urls`,
  `user_agent_uses_crate_version`,
  `parses_lrclib_get_response_and_prefers_synced_lyrics`,
  `parses_search_response_prefers_synced_and_closest_duration`,
  `saves_fetched_lyrics_beside_audio_and_uses_cache_fallback`,
  `fetched_lyrics_never_overwrite_existing_local_sidecar`,
  `plain_only_lrclib_results_are_rejected_without_leaving_bad_lrc_files`,
  `offline_plain_fixture_falls_back_to_unsynced_lyrics`,
  `offline_plain_fallback_is_optional_and_synced_search_wins`,
  `offline_synced_fixture_parses_without_search_fallback`,
  `offline_plain_fallback_preserves_existing_synced_sidecar`,
  `plain_lyrics_cache_round_trip_and_isolation_from_lrc_sidecars`,
  `plain_lyrics_cache_path_only_matches_actual_cache_dir`,
  `concurrent_fetched_lyric_saves_never_clobber_sidecar`,
  `plain_lyrics_cache_query_keys_and_invalid_content`,
  `query_cache_loader_prefers_synced_and_falls_back_to_plain` — assert LRCLIB URL/response,
  sidecar precedence, stale/concurrent save safety and plain-cache isolation.
  `crates/lumina-ui/src/lyrics_bar.rs`:
  `offset_label_formats_signed_seconds`, `offset_controls_require_synced_lyrics`,
  `unsynced_badge_shows_only_for_unsynced_lyrics`,
  `plain_cache_controls_show_for_unsynced_and_detect_cached_state`;
  `crates/lumina-ui/src/player/actions.rs`:
  `cue_lyrics_are_scoped_to_the_track_before_the_next_pump`,
  `stale_lyrics_fetch_is_rejected_after_track_or_token_change`,
  `online_lyrics_title_prefers_ranged_cue_track_title`,
  `offline_plain_fallback_does_not_replace_synced_lyrics`,
  `lyrics_offset_actions_ignore_unsynced_and_update_synced_lyrics`,
  `unsynced_lyrics_offset_and_save_actions_are_blocked`,
  `manual_lyrics_load_invalidates_older_fetch_token`,
  `no_source_lyrics_drop_is_blocked_without_mutating_state`,
  `plain_lyrics_save_text_and_target_scope_cue_tracks`;
  `crates/lumina-ui/src/audio_view.rs`:
  `lyrics_toggle_is_hidden_without_loaded_lyrics`,
  `lyrics_match_track_relative_position`,
  `ranged_audio_view_title_prefers_cue_track_title`;
  `crates/lumina-ui/src/player/pump.rs`:
  `non_local_audio_stream_reloads_query_cached_lyrics`,
  `dropped_lrc_files_are_classified_as_lyrics_not_media`,
  `single_audio_and_manual_lrc_drop_binds_pending_lyric`,
  `ambiguous_or_non_audio_drops_do_not_bind_lyrics`,
  `pending_drop_lyric_waits_for_audio_initialization_and_invalidates`.

Manual/unverified: rendered subtitle/ASS pixels and font selection, live Settings → Subtitles
controls, visual Transcript panel scrolling/click-to-seek/copy, OpenSubtitles network/API-key
flow, LRCLIB network fetch and lyrics toolbar interactions are manual and not executed here.

### 2. Audio engine (EQ/crossfade/gapless/ReplayGain/channel mix), visualizer and CUE

- `crates/lumina-core/src/config.rs`:
  `audiophile_audio_defaults_validation_and_custom_eq_presets`,
  `audio_visuals_and_dynamic_backdrop_defaults_and_legacy_load`,
  `phase_6_video_shader_chapter_and_language_config_round_trip`,
  `phase_5_legacy_defaults_validation_and_color_helpers` — assert config defaults, clamping,
  custom EQ presets and legacy migration.
- `crates/lumina-core/src/backend.rs`:
  `deinterlace_tone_mapping_and_audio_norm_round_trips`, `speed_and_volume_clamping`,
  `command_required_features_and_full_support` — assert command serde/feature mapping and
  clamping.
- `crates/lumina-core/src/cue.rs`:
  `parses_index_times_with_75_fps_frames`,
  `parses_utf8_cue_with_performer_title_and_track_boundaries`,
  `decodes_utf16_and_gb18030_cues`,
  `resolves_sibling_audio_case_insensitively_and_blocks_traversal`,
  `untitled_cue_track_fallbacks_are_locale_neutral`, `load_cue_file_expands_tracks`,
  `rejects_unsafe_cue_file_paths_and_handles_windows_separators`,
  `parses_multifile_eac_cue_with_late_file_directive` — assert CUE parsing, encoding, safe file
  resolution and track expansion.
- `crates/lumina-core/src/visualizer.rs`:
  `radix2_fft_detects_impulse_constant_and_sine_bins`,
  `homogeneous_fft_input_and_invalid_length_are_safe`,
  `logarithmic_band_ranges_are_monotonic_and_cover_audible_range`,
  `analyzer_maps_sine_to_expected_log_band_and_smooths`,
  `s16le_pcm_conversion_and_waveform_extraction`,
  `analysis_exchange_publishes_clamps_and_resets`,
  `dominant_colors_extract_primary_and_secondary_accents`,
  `artwork_colors_handle_light_dark_neutral_and_invalid_inputs`,
  `neutral_artwork_uses_blue_neutral_fallback_not_red`,
  `pcm_conversion_rejects_overflowing_channel_count` — assert FFT/band mapping, PCM clamping,
  analysis publication/reset and artwork color extraction.
- `crates/lumina-core/src/state/tests.rs`:
  `audiophile_replaygain_gapless_channel_mix_and_custom_eq_presets`,
  `crossfade_gain_ramps_and_bypasses_video_repeat_one_and_cue`,
  `crossfade_gain_resets_on_stop_disable_and_track_change`,
  `phase_5_av_subtitle_audio_device_and_stats_controller_commands`,
  `visualizer_mode_updates_send_backend_commands`,
  `update_config_applies_audio_device_and_resets_profile_eq`,
  `cue_sheet_open_expands_tracks_and_advances_at_end_boundary`,
  `cue_tracks_keep_title_and_range_duration`,
  `last_cue_track_end_boundary_stops_backend`,
  `cue_switch_same_backing_file_flushes_pending_watch_time`,
  `cue_seek_and_restart_are_constrained_to_active_range`,
  `cue_track_range_snapshot_populates_on_load_switch_and_clears_on_reset`,
  `seek_track_relative_maps_bounded_range_to_absolute_seek`,
  `seek_track_relative_handles_open_ended_and_unknown_duration_tracks`,
  `seek_track_relative_matches_absolute_seek_for_ordinary_files`,
  `cue_progress_does_not_overwrite_full_file_resume`,
  `contiguous_cue_advance_is_seamless_and_records_history`,
  `non_contiguous_and_manual_same_file_cue_jumps_seek_without_load`,
  `cue_repeat_modes_seek_or_stop_without_reloading`,
  `same_source_cue_jump_clears_ab_and_sentence_loops_without_osd`,
  `failed_same_source_cue_seek_does_not_commit_queue_selection`,
  `seek_osd_shows_track_relative_time_for_cue_and_absolute_for_regular_files`,
  `shuffle_previous_cue_seek_failure_preserves_navigation_history`,
  `rapid_cue_next_while_loading_falls_back_to_load_with_new_start`,
  `load_playlist_remaps_start_index_after_cue_expansion`,
  `add_current_to_playlist_preserves_cue_range`) — assert live audio command routing, crossfade
  bypass/reset, CUE expansion/seeks/restart/snapshot/timeline and same-file seamless switching.
- `crates/lumina-backend-mpv/src/engine/tests.rs`:
  `audio_eq_filter_builds_labeled_lavfi_only_when_active`,
  `audiophile_replaygain_gapless_mix_and_crossfade_builders`,
  `crossfade_volume_scaling_clamps_and_handles_invalid_gain`,
  `audio_norm_filter_builds_independent_labeled_lavfi`,
  `visualizer_analysis_predicate_requires_local_audio_and_enabled_mode`,
  `audio_analysis_receives_initial_and_synced_speed` — assert filter graph construction and
  analysis gating/speed.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `audiophile_replaygain_gapless_eq_and_channel_mix_apply_cleanly`,
  `crossfade_gain_scales_volume_without_spurious_volume_events`,
  `phase5_av_controls_subtitle_styling_normalization_and_audio_devices`,
  `phase6_shaders_enhancements_visibility_sub_seek_languages_and_stats`,
  `same_file_cue_style_seeks_resume_without_reloading`,
  `visualizer_analysis_tracks_enabled_flag_while_playing_audio`,
  `audio_only_file_reports_no_video_and_produces_no_frames`,
  `audio_devices_event_is_retained_for_late_subscribers` — assert live EQ/ReplayGain/gapless/
  channel-mix/normalization/crossfade commands complete without errors, crossfade gain does not
  leak volume events, CUE-style seeks do not reload and audio analysis/device events behave.
- `crates/lumina-ui/src/audio_view.rs`:
  `decodes_artwork_to_bgra_render_image`, `invalid_artwork_returns_none`,
  `audio_channel_badges_are_localized_in_place`,
  `replaygain_badge_uses_localized_mode_label`,
  `audio_view_tags_fall_back_to_stream_metadata_and_clear_when_absent`,
  `cached_artwork_uri_escapes_path_characters`;
  `crates/lumina-ui/src/visualizer_view.rs`:
  `visualizer_gates_animation_off_for_paused_stopped_off_and_video`,
  `backdrop_stops_use_artwork_when_enabled_and_fallback_to_palette`,
  `artwork_colors_extract_from_encoded_png`;
  `crates/lumina-ui/src/modals/settings_audio.rs`:
  `crossfade_stepper_has_no_spurious_plus_sign`,
  `applying_eq_preset_only_stages_draft_and_cancel_leaves_live_eq_unchanged`.

Manual/unverified: audible EQ/normalization/crossfade/gapless/ReplayGain behavior, audio output
device switch, CUE album switching/track-relative HUD/Mini Player/MPRIS/lyrics behavior and live
visualizer/backdrop rendering are manual and not executed here.

### 3. Video transforms / crop / rotate / deinterlace and playback controls

- `crates/lumina-core/src/backend.rs`:
  `video_transform_zoom_pan_clamping_and_percent`,
  `deinterlace_tone_mapping_and_audio_norm_round_trips`,
  `video_crop_mode_cycle_sanitizes_and_round_trips` — assert transform defaults/clamping, crop mode
  cycling/sanitization and enum serde.
- `crates/lumina-core/src/state/tests.rs`:
  `video_transform_adjustments_audio_delay_and_eq_commands`,
  `load_resets_per_file_state_but_retains_session_adjustments_and_eq`,
  `chapter_active_index_and_navigation_boundaries`,
  `ab_loop_cycles_swaps_clears_and_resets_on_load`,
  `screenshot_controller_and_events`, `take_screenshot_rejects_audio_only_playback`,
  `take_screenshot_send_error_removes_placeholder_and_reports_failure`,
  `phase_5_av_subtitle_audio_device_and_stats_controller_commands`,
  `phase_6_controller_shader_stack_presets_enhancements_subtitles_and_languages` — assert transform/color/
  audio/EQ command emission, per-file reset, chapters/A-B loop, screenshots and failure cleanup.
- `crates/lumina-backend-mpv/src/engine/tests.rs`:
  `video_crop_filter_generation_and_composition_labels`,
  `software_rotate_filter_uses_independent_lavfi_label`, `phase_6_shader_and_option_helpers` —
  assert crop/rotation filter graph labels and composition.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `chapters_ab_loop_frame_step_screenshots_and_video_audio_controls` — asserts 3-chapter parsing,
  chapter seek, paused frame step forward/back produces new frames, A-B loop seeks to A, both
  screenshot modes write valid PNGs, transforms/color adjustments redraw while paused, audio delay/
  EQ commands succeed without failures.
  `phase5_av_controls_subtitle_styling_normalization_and_audio_devices` — asserts zoom/pan,
  deinterlace and tone-mapping updates redraw while paused, extended subtitle styling and
  normalization/EQ compose without errors.
  `video_crop_filters_render_and_compose_with_flips` — asserts custom crop changes rendered
  pixels, 4:3/2.35:1/16:9/AutoDetect compose with H/V flips and crop resets on next load.
  `software_rotation_applies_after_crop_in_source_coordinates` — asserts 90/270 rotation plus crop
  keeps the source top-left red quadrant centered after rotation.
- `crates/lumina-ui/src/gestures.rs`:
  `scroll_axis_classification_preserves_vertical_volume`,
  `swipe_seek_applies_deadzone_and_accumulates_delta`,
  `ctrl_scroll_and_pinch_zoom_math_is_smooth_and_clamped`,
  `right_drag_threshold_preserves_context_click`,
  `right_drag_disambiguates_half_and_axis_and_locks_mode`,
  `right_drag_resets_when_button_release_is_lost` — assert swipe/zoom/right-drag gesture math and
  context-click threshold.
- `crates/lumina-ui/src/video_canvas.rs`:
  `contain_bounds_centers_letterboxed_video`, `contain_bounds_pillarboxes_wide_boxes`,
  `contain_bounds_handles_zero_dimensions`; `crates/lumina-ui/src/modals/export_clip.rs`:
  `active_crop_and_rotation_derive_numeric_export_filters` — assert video containment and export
  crop/rotation mapping.
- `crates/lumina-ui/src/context_menu.rs`:
  `menu_position_clamps_to_inside_viewport_edges`,
  `menu_position_handles_viewport_smaller_than_menu`,
  `estimated_menu_size_hides_video_only_rows_for_audio`,
  `menu_size_with_skip_prompt_keeps_last_row_above_bottom_edge`,
  `shortcut_hints_format_modifiers_and_keys` — assert context menu clamping/rows/hints.

Manual/unverified: visible rotation/flip/crop/deinterlace/color changes, AutoDetect crop behavior,
frame-step smoothness, A-B highlight, screenshot location/viewing, stage context menu interactions
and trackpad/mouse gesture feel are manual and not executed here.

### 4. HDR / tone mapping / color and diagnostics

- `crates/lumina-core/src/backend.rs`:
  `deinterlace_tone_mapping_and_audio_norm_round_trips` — asserts all tone-mapping modes map to
  `auto`/`clip`/`hable`/`reinhard`/`bt.2390`/`spline` and round-trip through serde.
- `crates/lumina-core/src/profiles.rs`: `media_source_and_hdr_helpers` — asserts
  `color_transfer_is_hdr` recognizes `PQ`/`hlg`/`smpte2084` and rejects `bt709`/empty.
- `crates/lumina-core/src/state/tests.rs`:
  `phase_5_av_subtitle_audio_device_and_stats_controller_commands`,
  `auto_profile_matching_uses_media_loaded_then_hdr_stats_and_manual_pin`,
  `late_hdr_stats_re_evaluate_auto_profiles` — assert tone mapping snapshot/persistence/command
  routing and HDR-transfer-driven profile matching.
- `crates/lumina-core/src/config.rs`:
  `phase_6_video_shader_chapter_and_language_config_round_trip`,
  `phase_5_legacy_defaults_validation_and_color_helpers` — assert config round-trip/clamping and
  color helpers.
- `crates/lumina-ui/src/modals/dialogs.rs`:
  `media_info_plain_text_formatter_includes_all_sections`,
  `media_info_uses_local_metadata_file_size_fallback` — assert Media Info includes Color/HDR,
  video/audio/track sections and size fallback.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `phase5_av_controls_subtitle_styling_normalization_and_audio_devices` (SetToneMapping redraw),
  `phase6_shaders_enhancements_visibility_sub_seek_languages_and_stats` (Stats file_format/
  file_size and stats command flow); `crates/lumina-backend-mpv/tests/headless_playback.rs`
  `chapters_ab_loop_frame_step_screenshots_and_video_audio_controls` (color adjustments redraw
  while paused).

Manual/unverified: real HDR PQ/HLG video appearance and display tone mapping, `hdr-compute-peak`
behavior, GPU vs software color output, stats overlay readout and Media Info scroll/copy UI are
manual and not executed here. HDR/10-bit on macOS remains a documented `Partial` gap.

### 5. GLSL shaders / mpv-only filters and advanced mpv options

- `crates/lumina-core/src/config.rs`:
  `phase_6_video_shader_chapter_and_language_config_round_trip`,
  `shader_path_helpers_and_discovery_are_deterministic`,
  `extra_mpv_option_blocklist_and_editor_helpers`,
  `extra_mpv_options_preserve_semicolons_and_round_trip`,
  `semicolon_header_and_mpv_values_survive_toml_and_settings_round_trip`,
  `advanced_config_and_composed_config_debug_redact_secret_values` — assert shader path discovery
  and option parsing/blocklist/redaction.
- `crates/lumina-core/src/state/tests.rs`:
  `phase_6_controller_shader_stack_presets_enhancements_subtitles_and_languages`,
  `profile_shader_edits_do_not_pollute_base_config` — assert shader stack/preset commands, deband/
  interpolation and profile shader isolation.
- `crates/lumina-backend-mpv/src/engine/tests.rs`:
  `phase_6_shader_and_option_helpers`, `engine_config_from_config_copies_phase6_preferences` —
  assert shader/option helper behavior and startup preference copying.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `phase6_shaders_enhancements_visibility_sub_seek_languages_and_stats` — asserts missing shader
  file warning, valid shader apply/clear, deband/interpolation toggles and no command failures.
  `extra_mpv_options_apply_and_blocklist_protects_core_options` — asserts an accepted extra volume
  override reaches libmpv while blocklisted `vo`/`vid`/`idle`/`keep-open`/`osc`/
  `input-default-bindings`/unknown options do not break loading/rendering.
- `crates/lumina-ui/src/modals/dialogs.rs`:
  `shader_preset_upsert_uses_draft_shaders_and_replaces_case_insensitively`;
  `crates/lumina-ui/src/modals/settings.rs`:
  `settings_tab_routes_shader_management_to_video_tab`,
  `headers_and_extra_mpv_editor_values_round_trip_multiple_entries`;
  `crates/lumina-ui/src/modals/mod.rs`:
  `settings_tab_catalog_includes_all_tabs_and_routes_shaders_to_video`.

Mobile exemption note: Android, iOS/iPadOS, HarmonyOS phone/tablet and PC must treat this group
as exempt through capability flags (see section above): disable/hide or explain shader stack,
deband/interpolation and mpv-only options; never crash, never silently fail. No Linux reference
test requires those mobile backends to implement GLSL/mpv filters.

Manual/unverified: GPU shader visual effect, preset pill management UI, software-renderer OSD
hint and advanced mpv options restart behavior are manual and not executed here.

### 6. Seek thumbnails

- `crates/lumina-backend-mpv/src/thumbnail.rs`:
  `bucket_quantization_scales_with_duration`, `dimensions_preserve_aspect_and_clamp_height`,
  `cache_evicts_least_recently_used_and_clears_on_uri_change`,
  `ensure_started_does_not_spawn_after_shutdown`,
  `stale_render_does_not_overwrite_active_uri_cache_or_result` — assert bucket/dimension math, LRU
  cache eviction, shutdown guard and stale render rejection.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `thumbnail_service_renders_caches_and_shuts_down` — asserts non-local sources skip, local
  videos produce opaque non-uniform 200x112 BGRA frames, same-bucket cache hit, different bucket
  decode, timestamp zero render, audio-only skip and idempotent shutdown.
  `non_utf8_local_path_plays_and_renders_thumbnail` — Linux-only: non-UTF-8 path plays and renders
  a valid thumbnail.
- `crates/lumina-ui/src/controls/hud.rs`:
  `hud_preview_and_markers_use_track_relative_coordinates`,
  `hud_tooltip_and_remaining_time_copy_are_localized`;
  `crates/lumina-ui/src/player/pump.rs`:
  `clearing_seek_hover_resets_request_key_even_when_seek_hover_existed`,
  `relative_seek_bar_and_hover_keep_absolute_thumbnail_coordinates`.

Manual/unverified: interactive hover card, chapter/bookmark marker alignment, smooth hover
scrolling and cache memory/GPU image cleanup behavior in a real GPUI window are manual and not
executed here.

### 7. Danmaku

- `crates/lumina-core/src/danmaku.rs`:
  `xml_parsing_and_entity_unescaping`, `gb18030_dananmaku_file_decodes`,
  `json_danmaku_parsing_supports_objects_and_tuples`,
  `sidecar_discovery_finds_video_stem_xml`, `blocklist_opacity_and_clamping`,
  `scrolling_lane_assignment_avoids_collisions_and_reuses_lanes`,
  `top_and_bottom_fixed_comments_use_lanes_and_region`,
  `visible_at_binary_search_matches_linear_scan_across_boundaries`,
  `empty_layout_has_zero_overhead_output`, `cdata_preserves_entities_while_plain_text_unescapes`,
  `xml_attr_parser_skips_quoted_values_and_rejects_unclosed_quotes`,
  `dense_layout_builds_all_comments_deterministically` — assert parsing/decoding, sidecar lookup,
  settings clamping/blocklist, lane collision avoidance, region placement and zero-overhead empty
  layouts.
- `crates/lumina-core/src/config.rs`:
  `phase_7_export_and_danmaku_config_defaults_and_round_trip` — assert danmaku config defaults and
  round-trip.
- `crates/lumina-core/src/state/tests.rs`:
  `phase_7_controller_crop_danmaku_and_contact_sheet_settings` — assert danmaku/crop/export
  settings commands persist and validate.
- `crates/lumina-ui/src/danmaku_overlay.rs`:
  `danmaku_outline_alpha_scales_with_opacity`,
  `stale_or_old_source_danmaku_loads_are_rejected`,
  `manual_danmaku_source_change_clears_old_state_and_applies_new_comments`,
  `failed_manual_danmaku_load_for_different_source_clears_comments_and_layout` — assert overlay
  opacity and stale/manual source transitions.
- `crates/lumina-ui/src/controls/menus.rs`:
  `danmaku_menu_header_and_settings_label_are_localized`.

Manual/unverified: smooth rendered overlay motion, lane legibility, manual picker/drag-and-drop
`.xml`, Settings → Subtitles controls and paused/disabled visual behavior are manual and not
executed here.

### 8. yt-dlp stream resolution and network streams

- `crates/lumina-core/src/stream.rs`:
  `stream_quality_formats_and_serde`, `custom_headers_parse_and_format`,
  `custom_headers_preserve_semicolons_and_round_trip`,
  `ytdl_raw_options_never_embed_secrets_and_config_carries_all_credentials`,
  `ytdl_multiple_headers_use_config_file_without_key_collision`,
  `ytdl_config_entry_rejects_unsafe_values_and_single_header_uses_config_file`,
  `ytdl_config_file_is_private_and_cleans_up_missing_or_single_header`,
  `detect_ytdl_prefers_configured_path_then_path_env`,
  `detect_ytdl_respects_injected_capabilities`,
  `ensure_ytdl_available_respects_capabilities`,
  `resolve_ytdl_playlist_mobile_disabled_does_not_spawn`,
  `parse_ytdl_json_single_and_playlist`,
  `resolve_ytdl_playlist_skips_unsafe_network_options`,
  `ytdl_command_timeout_kills_process_group`,
  `resolve_ytdl_playlist_runs_binary_with_private_config_arguments` — assert quality/header
  parsing, secret-safe private config, capability gating, JSON playlist parsing, timeout process
  group kill and no mobile spawn.
- `crates/lumina-core/src/config.rs`:
  `network_config_debug_redacts_proxy_credentials_and_header_values`,
  `phase_4_defaults_and_keybindings`, `phase_4_legacy_configs_default_and_clamp_new_sections`,
  `semicolon_header_and_mpv_values_survive_toml_and_settings_round_trip` — assert network config
  defaults/clamping/redaction.
- `crates/lumina-core/src/state/tests.rs`:
  `set_stream_quality_reloads_active_stream_at_position_and_persists_config`,
  `set_stream_quality_paused_reload_restores_pause_and_position`,
  `set_stream_quality_paused_cue_reload_preserves_title_range_and_clears_metadata`,
  `set_stream_quality_without_active_uri_only_updates_backend_network`,
  `update_config_ytdl_quality_change_reloads_active_uri_at_position`,
  `update_config_ytdl_quality_paused_cue_reload_preserves_pause_title_range_and_clears_metadata`,
  `update_config_ytdl_quality_change_skips_reload_for_local_stopped_idle_and_other_network_fields`,
  `stream_quality_reload_clears_subtitle_document_and_invalidates_embedded_generation`,
  `update_network_config_quality_change_reloads_active_stream`,
  `metadata_updated_replaces_and_clears_live_tags`,
  `metadata_updated_live_icy_title_static_fallback_and_clear` — assert live network/quality
  config, paused/CUE reload invariants, metadata updates and stale-generation handling.
- `crates/lumina-backend-mpv/src/engine/tests.rs`:
  `ytdl_single_header_and_proxy_round_trip_through_private_config_file`,
  `multiple_ytdl_headers_survive_via_config_file_without_key_collision`,
  `ytdl_headers_config_creation_is_exclusive_private_and_cleans_partial_files`,
  `http_header_fields_round_trip_as_node_array`,
  `metadata_map_parses_container_and_icy_fields_case_insensitively`,
  `live_icy_title_changes_and_metadata_clear_emit_once` — assert engine-side yt-dlp private
  config/header handling and stream metadata.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `live_network_config_update_is_applied_and_playback_continues`,
  `paused_stream_quality_reload_stays_paused_at_captured_position` — assert network config update
  keeps playback working and paused quality reload preserves paused state/position; direct HTTP
  P1 test `p1_local_http_url_opens_plays_and_seeks_headless` covers no-yt-dlp loopback playback.
- `crates/lumina-ui/src/modals/dialogs.rs`:
  `stale_open_url_resolver_is_rejected_after_close_or_new_modal`,
  `stale_open_url_resolver_is_rejected_after_url_edit`,
  `open_url_quality_draft_waits_for_confirm_before_persisting`,
  `open_url_quality_commit_surfaces_config_save_errors`,
  `open_url_modal_token_guard_rejects_stale_resolver_results`,
  `open_url_submit_flow_dispatches_trimmed_uri_play_now_and_enqueue`,
  `open_url_submit_flow_surfaces_quality_commit_errors_without_dispatch`,
  `open_url_resolve_gate_handles_disabled_external_tools_and_playlists`.

Mobile exemption note: mobile backends must gate yt-dlp resolution with capabilities
(`resolve_ytdl_playlist_mobile_disabled_does_not_spawn`,
`ensure_ytdl_available_respects_capabilities`,
`open_url_resolve_gate_handles_disabled_external_tools_and_playlists`), disable/hide or explain
the Resolve Playlist/yt-dlp options and never spawn yt-dlp or crash; direct HTTP/HTTPS/HLS must
still work.

Manual/unverified: real external HTTPS/HLS/yt-dlp URLs, network buffering indicator, network
settings UI masking/apply behavior and resolver timeout UX are manual and unverified without
network access.

### 9. ffmpeg export, contact sheets, subtitle burn-in and embedded transcript extraction

- `crates/lumina-core/src/export.rs`:
  `failed_export_preserves_existing_file`, `cancelled_export_skips_process_launch`,
  `contact_sheet_export_preserves_existing_file`,
  `export_format_round_trips_and_extensions`,
  `encode_mp4_argv_uses_x264_aac_faststart_and_output_seek`,
  `subtitle_burn_in_escapes_special_path_characters`,
  `subtitle_burn_in_escapes_backslashes_and_quotes`,
  `subtitle_burn_in_applies_delay_around_subtitles_filter`,
  `subtitle_burn_in_maps_style_and_encoding_to_filter_options`,
  `subtitle_style_values_are_escaped_for_the_filtergraph`,
  `override_ass_controls_force_style_for_ass_ssa_and_plain_subtitles`,
  `export_request_and_subtitle_style_deserialize_backwards_compatibly`,
  `bilingual_burn_in_builds_two_subtitle_filters_with_per_track_style_and_shared_delay`,
  `bilingual_burn_in_composes_with_gif_and_webp_filters`,
  `embedded_subtitle_extract_args_map_stream_ordinal_and_escape_paths`,
  `embedded_subtitle_export_extraction_cancellation_removes_owned_temp_file`,
  `embedded_subtitle_export_extraction_owns_and_cleans_temporary_file`,
  `embedded_subtitle_export_extraction_reports_failure_and_cleans_up`,
  `configured_filters_compose_crop_rotation_subtitle_and_scaling`,
  `copy_formats_ignore_reencode_filters_and_reject_bad_crop_geometry`,
  `copy_video_argv_is_lossless_stream_copy`,
  `gif_argv_uses_split_palettegen_and_paletteuse`,
  `webp_and_audio_argv_cover_expected_codecs`,
  `export_request_validation_rejects_bad_ranges`,
  `export_filenames_are_sanitized_and_collision_free`,
  `concurrent_export_path_reservations_never_collide`,
  `export_argv_requests_machine_readable_progress`, `ffmpeg_progress_lines_parse_and_clamp`,
  `reserved_export_cleans_placeholder_on_error_and_cancel`,
  `publication_rejects_replacement_empty_file_without_overwriting_it`,
  `ffmpeg_nonzero_exit_cleans_reserved_placeholder_and_reports_stderr`,
  `successful_raw_export_does_not_clobber_existing_target`,
  `progress_callback_reports_clamped_progress_and_publishes_reserved_output`,
  `real_ffmpeg_export_reports_progress_into_reserved_path`,
  `real_ffmpeg_encode_mp4_burns_special_subtitle_paths_with_correct_timing`,
  `real_ffmpeg_delayed_and_styled_subtitle_burn_in_shifts_cue_timing`,
  `real_ffmpeg_bilingual_external_burn_in_renders_styled_top_and_bottom_tracks`,
  `real_ffmpeg_mixed_embedded_and_external_bilingual_burn_in_cleans_temp_files`,
  `real_ffmpeg_embedded_primary_and_secondary_extraction_cleans_up_on_cancel`,
  `real_ffmpeg_ass_burn_in_respects_override_ass_and_preserves_embedded_ass`,
  `real_ffmpeg_extracts_and_burns_embedded_subtitle_track`,
  `real_ffmpeg_nonzero_start_cut_encodes_expected_duration`,
  `real_ffmpeg_encode_mp4_composes_rotation_crop_and_subtitle_filters`,
  `real_ffmpeg_asymmetric_rotation_crops_in_source_coordinate_space`,
  `real_ffmpeg_copy_formats_ignore_reencode_filters`,
  `in_flight_cancellation_cleans_reserved_placeholder_and_temp_files`,
  `raw_in_flight_cancellation_preserves_existing_target_and_cleans_temp_files`,
  `reserved_contact_sheet_path_cleans_placeholder_on_error`,
  `progress_command_timeout_kills_process_group_and_reaps_child`,
  `ffmpeg_detection_prefers_configured_path`,
  `ffmpeg_detection_respects_injected_capabilities`,
  `ensure_ffmpeg_available_respects_capabilities`,
  `contact_sheet_grid_and_timestamp_math`,
  `contact_sheet_composition_writes_scaled_png`,
  `contact_sheet_composition_accepts_cjk_title`,
  `frame_extract_args_include_seek_scale_and_pipe`,
  `local_paths_are_prefixed_and_protected_from_option_injection`,
  `local_paths_preserve_non_utf8_bytes`, `contact_sheet_glyph_and_timestamp_rounding`,
  `command_timeout_kills_process_group_and_returns_promptly` — assert format argv, subtitle
  burn-in style/delay/encoding/bilingual/ASS behavior, embedded temp ownership/cleanup, atomic
  reservation/no-clobber/cancel/timeout behavior, ffmpeg detection/capability gates and contact
  sheet grid/composition.
- `crates/lumina-core/src/contact_sheet_text.rs`:
  `bitmap_fallback_handles_cjk_without_panicking`,
  `font_dir_loader_skips_missing_dirs_and_degrades_to_bitmap`,
  `android_font_dir_list_prefers_system_fonts`,
  `system_font_renders_distinct_cjk_glyphs_when_available` — assert contact-sheet header font
  fallback/degradation.
- `crates/lumina-backend-mpv/tests/headless_playback.rs`:
  `clip_export_runs_on_generated_media_and_honors_cancellation` — asserts Copy MKV, Encode MP4,
  AudioOnly, GIF and WebP outputs have valid containers/headers, pre-cancel returns
  `ExportError::Cancelled` with no file, and a 3x3 contact sheet is a decodable PNG of expected
  dimensions; skips WebP if `libwebp` is absent.
- `crates/lumina-ui/src/modals/export_clip.rs`:
  `export_time_parser_handles_seconds_and_clock_formats`,
  `export_progress_percent_clamps_and_handles_non_finite_values`,
  `cancel_registry_tracks_concurrent_exports_by_identity`,
  `active_export_subtitle_resolves_selected_external_or_embedded_file`,
  `active_export_subtitle_counts_embedded_streams_and_rejects_bitmap_tracks`,
  `secondary_export_subtitle_resolves_only_with_distinct_primary_and_reencode`,
  `active_crop_and_rotation_derive_numeric_export_filters` — assert time parsing, progress
  clamping, cancel identity, subtitle target resolution/bilingual gating and crop/rotation
  numeric filters.
- `crates/lumina-core/src/config.rs`:
  `phase_7_export_and_danmaku_config_defaults_and_round_trip`.
- Embedded transcript extraction is also covered by the state tests listed in section 1
  (`embedded_subtitle_stream_ordinal_excludes_external_tracks`,
  `embedded_subtitle_document_populates_transcript_and_sentence_repeat_only`,
  `embedded_subtitle_revision_tracks_same_size_replacement_clear_and_external_transitions`,
  `stale_embedded_extraction_with_same_track_id_is_rejected_after_media_switch`).

Mobile exemption note: Android, iOS/iPadOS, HarmonyOS phone/tablet and PC must gate clip/contact
sheet/subtitle burn-in/embedded transcript extraction with capabilities
(`ensure_ffmpeg_available_respects_capabilities`,
`ffmpeg_detection_respects_injected_capabilities`), disable/hide or explain the controls, never
spawn ffmpeg for them and never crash. External subtitle transcript parsing/search/copy/sentence
repeat and delay write-back are not exempt. Cross-platform platform-equivalent export APIs are
allowed only if they preserve the observable results; the owner-approved exemption is for the
ffmpeg CLI-dependent implementation path.

Manual/unverified: interactive Export Clip modal progress/cancel, contact-sheet preview/open,
native file dialogs, playback of exported clips, real GUI burn-in visual comparison and
`libwebp`/codec availability are manual/unverified; real-ffmpeg tests skip when required ffmpeg
codecs are unavailable.

### 10. Playback profiles, smart chapter skip and bookmarks

- `crates/lumina-core/src/profiles.rs`:
  `empty_conditions_are_manual_only`, `all_non_empty_conditions_are_anded_together`,
  `path_patterns_are_case_insensitive_and_support_wildcards`,
  `specificity_and_config_order_break_ties`,
  `starter_templates_cover_expected_use_cases_and_validate`,
  `overrides_validate_generic_eq_preset_and_clamp_values`,
  `media_source_and_hdr_helpers` — assert condition matching/tie-break, templates, override
  validation/clamping and source/HDR helpers.
- `crates/lumina-core/src/config.rs`:
  `profiles_workflow_defaults_legacy_compat_and_clamping`,
  `profiles_round_trip_through_toml_and_validate`,
  `legacy_duplicate_and_blank_profiles_migrate_on_load`,
  `invalid_profile_names_are_rejected_on_save_without_silent_loss`,
  `profile_name_dedup_is_unicode_aware_and_preserves_config_order`,
  `profile_overrides_round_trip_clamps_and_defaults_missing_fields` — assert profile config
  validation/migration/dedup/round-trip.
- `crates/lumina-core/src/chapters.rs`:
  `defaults_match_expected_patterns`, `english_intro_and_outro_titles_match`,
  `cjk_titles_match_as_substrings`, `short_ascii_patterns_respect_word_boundaries`,
  `case_insensitive_and_custom_patterns`, `empty_title_or_disabled_patterns_do_not_match`,
  `cjk_adjacent_short_ascii_patterns_match` — assert chapter classification patterns and
  false-positive guards.
- `crates/lumina-core/src/state/tests.rs`:
  `phase_6_smart_chapter_skip_prompt_dismiss_skip_and_reset`,
  `phase_6_auto_skip_does_not_loop_on_manual_seek_back_and_handles_outro`,
  `phase_6_auto_skip_final_outro_advances_multi_item_queue`,
  `skipping_final_outro_marks_watched_clears_resume_and_honors_end_of_file_timer`,
  `manual_skip_final_outro_marks_watched_clears_resume_and_honors_timer`,
  `skipping_outro_on_cue_range_preserves_backing_file_resume_guards`,
  `profile_apply_overrides_without_mutating_base_and_clears_cleanly`,
  `auto_profile_matching_uses_media_loaded_then_hdr_stats_and_manual_pin`,
  `profile_cycle_capture_and_chapter_skip_override`,
  `late_hdr_stats_re_evaluate_auto_profiles`,
  `profile_shader_edits_do_not_pollute_base_config`,
  `capture_profile_records_eq_preset_only_when_enabled_and_not_custom`,
  `capture_profile_updates_unicode_case_variant_and_persists`,
  `capture_profile_failures_do_not_mutate_config_or_report_success`,
  `legacy_duplicate_profile_config_keeps_path_and_persists_profile_updates`,
  `update_config_reapplies_edited_active_auto_profile_overrides`,
  `update_config_reapplies_edited_active_manual_profile_and_preserves_pin`,
  `update_config_reapplies_edited_active_profile_when_auto_profiles_disabled`,
  `queue_reset_clears_profile_overrides_in_backend`,
  `profile_exit_restores_prior_session_equalizer`,
  `preload_auto_profile_applies_languages_and_hwdec_before_load`,
  `post_load_profile_match_reselects_matching_audio_and_subtitle_tracks`,
  `update_config_diffs_unchanged_fields_and_preserves_active_auto_profile`,
  `profile_overridable_setters_do_not_mutate_base_config_while_profile_active`,
  `profile_language_selection_handles_tracks_after_metadata_without_repeats_or_forced_deselection`,
  `post_load_profile_does_not_reselect_already_matching_tracks`,
  `update_config_removing_auto_profile_restores_base_and_unchanged_hwdec`,
  `adjust_and_reset_subtitle_pos_preserve_active_profile_scale`,
  `bookmarks_add_jump_rename_delete_and_reload_on_track_switch`,
  `bookmark_notes_update_clear_reject_unknown_and_export`,
  `segment_bookmarks_from_ab_loop_and_cue_load_as_ab_loop` — assert profile layering/restore,
  auto-match/pin/capture/edit/reapply, chapter-skip prompt/auto-skip/dismiss/anti-loop/final-outro,
  and bookmark CRUD/notes/segment/A-B loading.
- `crates/lumina-core/src/storage.rs`:
  `bookmarks_crud_and_ordering`, `segment_bookmark_crud_and_note_round_trip`,
  `schema_v4_migrates_to_v5_and_segment_columns_are_idempotent` — assert bookmark persistence and
  additive migration.
- `crates/lumina-core/src/bookmark_export.rs`:
  `anki_tsv_exports_points_segments_and_sanitizes_controls`,
  `anki_tsv_escapes_html_and_protects_leading_hash_rows`,
  `anki_tsv_empty_export_contains_only_directives`,
  `csv_is_rfc4180_with_header_and_quoting`,
  `markdown_lists_points_segments_labels_and_notes`,
  `save_bookmark_export_replaces_atomically_and_cleans_temp_files`,
  `save_bookmark_export_failure_preserves_target_and_leaves_no_temp`,
  `default_file_name_and_empty_exports_are_stable` — assert Anki/CSV/Markdown formats and atomic
  export safety.
- `crates/lumina-ui/src/modals/settings_profiles.rs`:
  `profile_hwdec_choices_filter_by_capabilities_and_fallback_to_all`,
  `path_patterns_split_trim_and_dedupe_case_insensitively`,
  `min_height_accepts_empty_and_positive_integers_only`,
  `profile_draft_round_trip_creates_edits_deletes_and_preserves_overrides`,
  `profile_overrides_draft_round_trips_all_fields_and_explicit_empties`,
  `profile_overrides_draft_validates_numbers_and_clamps_like_config`,
  `profile_draft_validation_rejects_invalid_names_duplicates_and_heights`,
  `unicode_case_duplicate_profile_names_are_rejected`,
  `path_patterns_with_commas_and_backslashes_round_trip`,
  `profile_shaders_editor_field_is_multiline_textarea_and_round_trips_entries`,
  `profile_reorder_and_duplicate_preserve_order_overrides_and_unique_names`;
  `crates/lumina-ui/src/modals/save_profile.rs`:
  `profile_draft_upsert_replaces_case_insensitively_without_dropping_others`,
  `profile_draft_upsert_replaces_unicode_case_variants`,
  `profile_capture_failure_is_not_treated_as_success`;
  `crates/lumina-ui/src/context_menu.rs`:
  `menu_size_with_skip_prompt_keeps_last_row_above_bottom_edge`;
  `crates/lumina-ui/src/modals/command_palette.rs`:
  `palette_offers_bookmark_export_actions_for_every_format`.

Manual/unverified: profile editor UI, title-bar badge/Video quick-switch chips/Ctrl+P cycling,
Save Current modal, skip pill appearance/click/dismiss, bookmark modal/edit/rename, Bookmarks menu
and native export dialogs are manual and not executed here.

### 11. Sleep timer, watch stats, continue watching and system actions

- `crates/lumina-core/src/state/tests.rs`:
  `sleep_timer_countdown_extend_cancel_and_expiry_actions`,
  `sleep_timer_end_of_file_intercepts_auto_advance`,
  `sleep_timer_suspend_and_lock_screen_actions_trigger_events`,
  `sleep_timer_end_of_file_at_cue_boundary_advances_on_resume`,
  `sleep_timer_cue_resume_failure_preserves_range_eof_paused_flag`,
  `watch_time_accumulates_while_playing_and_ignores_seeks`,
  `eof_persist_effect_marks_watched_and_controller_persists_it`,
  `pause_during_loading_survives_media_loaded_without_watch_time` — assert countdown/extend/
  cancel/expiry actions, EOF interception, suspend/lock controller events, CUE boundary behavior
  and watch-time accumulation excluding seeks/loading.
- `crates/lumina-core/src/storage.rs`:
  `watch_time_playback_stats_and_reset`,
  `recent_in_progress_filters_resume_rules_and_orders_newest_first`,
  `recent_in_progress_sql_predicate_matches_resume_decision_at_boundaries`,
  `recent_in_progress` smart-playlist predicate consistency tests — assert playback stats/aggregate
  reset and resumable ordering/boundaries.
- `crates/lumina-platform/src/power.rs`:
  `power_action_labels_and_suspend_flag`, `unreachable_bus_returns_clean_non_fatal_error`,
  `lock_screen_success_does_not_connect_system_bus`,
  `lock_screen_falls_back_to_lazy_system_bus_after_session_failure`,
  `non_linux_stubs_or_errors_are_clean_strings` — assert Linux suspend/lock DBus call shaping and
  non-fatal unavailable-backend errors.
- `crates/lumina-ui/src/controls/menus.rs`:
  `sleep_timer_extension_only_applies_to_duration_timers`;
  `crates/lumina-ui/src/modals/settings.rs`:
  `settings_tab_switch_preserves_stats_confirmation_only_on_stats`;
  `crates/lumina-ui/src/i18n.rs`:
  `osd_messages_format_in_english_and_simplified_chinese`,
  `platform_labels_localize_tray_dialogs_and_notifications` (sleep/stats/welcome copy completeness
  through catalog tests).

Manual/unverified: amber countdown pill, HUD/context-menu sleep controls, actual system
suspend/lock, Settings → Stats cards/Top 5/reset confirmation, Welcome Continue Watching shelf
cards/progress/click behavior and tray integration are manual and not executed here.

## Commands verified and test-run boundaries

Existing evidence was produced on a Linux reference host at baseline commit
`8d85e37d81e19fbcfc397960f42bf276817e9de6` (2026-12-19, `ffmpeg` with libx264/libwebp, libmpv
0.42.0, dbus-daemon) with all commands below exiting 0:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p lumina-core --lib --locked
cargo test -p lumina-backend-mpv --lib --locked
cargo test -p lumina-backend-mpv --test headless_playback --locked -- --nocapture
LUMINA_RENDERER=sw cargo test -p lumina-backend-mpv --test headless_playback --locked -- --nocapture
cargo test -p lumina-ui --lib --locked
cargo test -p lumina-platform --lib --locked
cargo test --workspace --locked
git diff --check
```

Results: `lumina-core` lib 587 passed; `lumina-backend-mpv` lib 93 passed; `headless_playback` 36
passed in both default EGL and forced software-renderer runs; `lumina-ui` lib 278 passed, 2
intentional ignored asset-regeneration tests; `lumina-platform` lib 168 passed; workspace 1509
passed, 0 failed, 2 intentional ignored. No skips occurred on this host. Historical W0 baseline
was `e18258358ee7daeba3a63639dc74dafd9279f93f` (CI run `50341567137`). Headless `ffmpeg` tests
skip cleanly when `ffmpeg`/`libx264`/`libwebp` is unavailable; report skips rather than treating
them as passes. Mobile device/simulator/HAP runtime, Windows/macOS runtime and Linux interactive
desktop behavior are unverified by these commands.

## Manual P3 acceptance checklist

Run these steps on a Linux desktop session (Wayland or X11) with working audio output, a GPU/EGL
path where available, `ffmpeg` and optional `yt-dlp`/network access. Use isolated config/data
directories so manual checks do not mutate a personal profile:

```bash
P3_ROOT=$(mktemp -d)
mkdir -p "$P3_ROOT/media"
export LUMINA_CONFIG_DIR="$P3_ROOT/config/lumina-player"
export LUMINA_DATA_DIR="$P3_ROOT/data/lumina-player"

# Video + audio fixture with two chapters (3 s each) for transforms/profiles/bookmarks/export.
ffmpeg -nostdin -y -loglevel error \
  -f lavfi -i testsrc=duration=6:size=640x360:rate=30 \
  -f lavfi -i sine=frequency=440:duration=6 \
  -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -b:a 96k \
  "$P3_ROOT/media/movie.mkv"
# Short audio tracks for audio-engine/crossfade/CUE below.
ffmpeg -nostdin -y -loglevel error -f lavfi -i sine=frequency=330:duration=8 \
  -c:a flac "$P3_ROOT/media/album.flac"
printf 'FILE "album.flac" WAVE\n  TRACK 01 AUDIO\n    TITLE "Track One"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE "Track Two"\n    INDEX 01 00:00:04\n' \
  > "$P3_ROOT/media/album.cue"
# Subtitle sidecar and danmaku fixture (GB18030/XML entity checks optional).
printf '1\n00:00:00,500 --> 00:00:03,000\nEnglish cue\n' > "$P3_ROOT/media/movie.en.srt"
printf '<?xml version="1.0" encoding="UTF-8"?><i><d p="0.5,1,25,16777215,1,0,0,0">Danmaku A &amp; B</d><d p="1.0,5,25,16776960,1,0,0,0">Top fixed</d></i>' \
  > "$P3_ROOT/media/movie.xml"
```

Launch the app with the same exported directories (`cargo run --locked -- "$P3_ROOT/media/movie.mkv"`
or the packaged binary from `dist/`).

### 1. Advanced subtitle tools

1. Open the Transcript sidebar tab with `movie.mkv` and the external `.srt` selected. Expected:
   cues appear, live search filters, click-to-seek seeks, `Alt+R` loops the active cue, and Copy
   all copies matching cues in subtitle order. Select an embedded text subtitle track (for example
   an MKV with two embedded subtitles) and verify the Extract embedded transcript action and
   extracted document states; bitmap tracks show an unsupported state.
2. In Settings → Subtitles, change primary subtitle style and secondary subtitle position/scale
   (secondary color/bold warn non-fatally on current libmpv 0.42), subtitle visibility/`U`, cue
   navigation `Ctrl+Left`/`Ctrl+Right`, preferred languages and manual encoding override; confirm
   live visual changes and a clean restart. Adjust delay with `Z`/`X`
   and use Write Delay to Subtitle File on an `.srt`/`.vtt`/`.ass` sidecar: expected atomic
   timestamp shift, reload, `sub-delay` returns to zero, and a read-only/extracted-cache/zero-cue
   target is refused with a localized message.
3. Open Subtitle Search from the Subtitles/command menu with a video that has an OpenSubtitles API key
   configured (or verify the missing-key message). Expected: bounded search results, language
   badges, download-to-folder-then-load, and unsafe redirect/proxy/download failure shows an
   actionable error without writing a corrupt subtitle.
4. Open an audio file with a sidecar `.lrc` or embedded lyrics. Expected: synced lyrics highlight
   and click-to-seek, `Alt+[`/`Alt+]` adjust offset only for synced lyrics, Save/Fetch Online Lyrics
   work with cache fallback and never overwrite a local sidecar; unsynced lyrics show the Unsynced
   badge and plain Save/Clear controls.

### 2. Audio engine

1. On `album.flac`/`album.cue`, open Settings → Audio/Playback and cycle EQ presets (including
   Bass Boost/Electronic/custom), enable loudness normalization, channel mix modes, ReplayGain
   Off/Track/Album with preamp, gapless modes and crossfade > 0. Expected: audible changes, values
   persist in `config.toml`, CUE track switches are seamless and crossfade does not run on
   contiguous CUE tracks/repeat-one/video.
2. Open the audio-only view and enable the visualizer/backdrop: expected spectrum/waveform reacts
   while playing, idles when paused/stopped/video, and artwork-derived backdrop remains readable.
3. Open the audio output device menu/RefreshAudioDevices and confirm the active device list updates
   and switching works if a second device exists.

### 3. Video transforms / crop / rotate / deinterlace

1. Play `movie.mkv` and use Video menu/Stage context menu/gestures (`Ctrl+=`/`Ctrl+-`/`Ctrl+0`,
   arrow pan, swipe seek, pinch/Ctrl-scroll zoom, right-drag gestures). Expected: smooth zoom/pan
   with OSD readout, swipe seek with deadzone, and normal right-click still opens the clamped
   context menu.
2. Apply rotation 90/180/270, H/V flip, aspect override, crop presets `AutoDetect`/`2.35:1`/`16:9`/
   `4:3`/`Custom`, and deinterlace Off/Auto/On. Expected: the rendered frame visibly changes and
   composes correctly; changing files resets per-file transforms/crop while session color
   adjustments remain.
3. Pause, step frames with `.`/`,`, seek chapters, set an A-B loop and take both screenshot modes.
   Expected: frames step each direction, A-B loop seeks back to A, screenshots write valid files in
   the configured directory/format, and an audio-only file reports the screenshot error.

### 4. HDR / tone mapping / color

1. With an HDR PQ/HLG clip if available (otherwise a normal SDR video), cycle tone mapping modes
   in Settings/Video menu and adjust brightness/contrast/saturation/gamma/hue. Expected: live
   changes, `I`/Media Info show color/HDR transfer, deinterlace and tone-mapping fields, and values
   restore when cleared.
2. On an SDR-only display, record the actual visible tone-mapping effect; macOS SDR-only v1 HDR is
   documented `Partial` and this Linux check does not require an HDR monitor to pass the command/
   config contract.

### 5. GLSL shaders / mpv-only filters

1. Add a minimal `.glsl`/`.hook` shader and a nonexistent shader file via Settings → Playback
   shader manager/presets. Expected: valid shader applies, missing file warns non-fatally and is
   skipped, active count/preset pills update, and Clear All removes the stack. Toggle deband
   (`Shift+D`) and motion interpolation; on the software renderer confirm the OSD hint.
2. Add `[advanced] extra_mpv_options` entries including an accepted option and blocklisted `vo`/
   `vid`/`idle`; restart. Expected: accepted option applies, blocklisted/unknown entries warn
   non-fatally and playback still renders.

### 6. Seek thumbnails

1. Hover and scrub the seek bar over `movie.mkv` with chapters/bookmarks. Expected: timestamp/
   chapter/bookmark preview appears, local video thumbnails load lazily (200x112-ish compact
   card) without stalling playback, cache evicts cleanly, and disabling `seek_thumbnails` stops
   thumbnail requests. On a network stream/audio file only the timestamp/chapter pill appears.

### 7. Danmaku

1. With `movie.xml` beside `movie.mkv` and danmaku enabled, play the video. Expected: scrolling and
   fixed comments render smoothly with deterministic non-overlapping lanes, `Shift+N` toggles,
   Settings → Subtitles opacity/font scale/region/scroll duration/blocklist apply live, and
   paused/empty/disabled states do no work. Try manual picker/drag-drop `.xml` and a blocked
   keyword; verify blocked text does not render and invalid files clear/report safely.

### 8. yt-dlp stream resolution

1. Open a local loopback `http://127.0.0.1:<port>/movie.mkv` URL and (if available) an external
   HTTPS/HLS URL with Play Now and Enqueue. Expected: playback works without yt-dlp installed.
2. If `yt-dlp` is installed, open a playlist URL in Open URL, click Resolve Playlist (yt-dlp), and
   verify titled/duration queue items and bounded timeout/error OSD. Configure proxy/UA/Referer/
   headers in Settings → Network, confirm masking/plain-text notice and no secret logging; change
   stream quality on an active URI and verify paused/CUE title/range preservation.

### 9. Export / contact sheets / burn-in

1. Set a short A-B loop or position, open Export Clip, choose Copy MKV, Audio Only MKA, MP4, GIF
   and WebP where `ffmpeg` supports it, with progress/cancel. Expected: output files are valid
   playable media, progress reaches 100%, cancel removes placeholders/temp files and never
   overwrites an existing destination.
2. Enable subtitle burn-in (external and embedded text track; test delay/style/encoding and
   bilingual secondary toggle with ASS override on/off). Expected: signs, styling and timing
   appear in the exported video and temporary embedded subtitle files are cleaned up.
3. Generate contact sheets 3x3/4x4/5x5 and inspect header/tile timestamps. Expected: PNG opens and
   matches grid dimensions. Export bookmarks from the Bookmarks menu/command palette to Anki TSV,
   CSV and Markdown and verify escaping/atomic replacement.

### 10. Playback profiles / smart chapter skip / bookmarks

1. In Settings → Playback create/edit/duplicate/reorder profiles and starter templates (Anime,
   HDR Cinema, Music); play matching/non-matching media and verify auto-match/specificity/pin
   badge, Ctrl+P cycle, Save Current, and clean override restore/queue reset. Connect a profile to
   an HDR-only/media-kind/path pattern and verify match timing on MediaLoaded/late HDR stats.
2. Create chapters titled Intro/Middle/Outro and verify Prompt/Auto-Skip/Off modes, skip pill/`G`/
   dismiss, anti-loop on manual seek-back, and final-outro watched/resume behavior. Add/rename/
   delete timestamp and segment bookmarks, jump, load as A-B loop, edit notes, and verify SQLite
   persistence across restart.

### 11. Sleep timer / watch stats / continue watching

1. Open Sleep Timer (`Ctrl+T`), set a short countdown, extend `+15m`, cancel, and test EOF mode
   with Pause/Quit/Suspend/Lock actions. Expected: amber pill/HUD/context menu status, EOF stops
   auto-advance, resume continues correctly, and unavailable suspend/lock backends show a
   non-fatal localized message.
2. Play/seek several items, open Settings → Stats and verify watch-time/plays/unique/library/
   favorites/bookmarks/Top 5 values, reset confirmation and reset result; exit and relaunch, then
   verify Welcome Continue Watching shows up to four clickable resume cards with progress and
   remaining duration.

## Local manual verification record (2026-12-19, GNOME Wayland/Mutter)

Environment: Arch Linux x86_64; live GNOME/Mutter Wayland (`DISPLAY=:0`,
`WAYLAND_DISPLAY=wayland-0`), NVIDIA RTX 3050/Intel GPUs, libmpv 0.42.0, ffmpeg
(libx264/libwebp/gif/aac), dbus-daemon, PipeWire-Pulse; `yt-dlp`, `playerctl`, `niri` and a
StatusNotifier tray watcher host were absent. The release binary was launched with isolated
`LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR`/`LUMINA_SOCKET`; evidence logs/sessions are under
`/tmp/anchor-linux-verify/manual/session{1..5}/` and `/tmp/anchor-linux-verify/logs/`. The full
P1/P2 observations are recorded in `docs/LINUX_P1_ACCEPTANCE.md` and
`docs/LINUX_P2_ACCEPTANCE.md`.

P3-relevant observations from the running app:

- Default renderer logged `renderer="EGL/OpenGL (FBO + double PBO)"` with OpenGL 3.3.0 on the
  NVIDIA RTX 3050 and continuous frame publication; `LUMINA_RENDERER=sw` logged
  `Software (libmpv SW)` and played/quit cleanly.
- Local file, tagged audio, local HTTP loopback and queue playback worked through MPRIS/CLI with
  active PipeWire `mpv` sink-input, metadata/artwork publication and clean shutdown. No audible
  quality, GPU-shader/HDR visuals, subtitle rendering or export GUI was observed.
- Local libmpv 0.42 startup warns (non-fatally) that `secondary-sub-color`/`secondary-sub-bold`
  are unavailable and logs deprecated `video-aspect-override`/missing `@lumina_eq`/`@lumina_norm`
  filter labels; playback and styling commands continued without backend failure.
- Not executed/observed: real hardware decode (VA-API/NVDEC/Vulkan), HDR PQ/HLG appearance or
  display tone mapping, GPU shader visual effect, rendered subtitle/danmaku/thumbnail pixels, video
  transforms/crop/deinterlace/screenshot visuals, external HTTPS/HLS/yt-dlp/OpenSubtitles/LRCLIB,
  Export modal/contact-sheet UI, profile/skip-pill/bookmark dialogs, sleep-timer/stats/Welcome UI,
  real suspend/lock (intentionally not triggered), desktop shell media widget/hardware media keys,
  and compositor/window/mouse/keyboard interactions (no screenshot or synthetic-input capability
  was available to this worker).

## Known automated coverage gaps and platform comparison notes

- `lumina-ui` has pure helper/model tests for profiles, export modal, transcript panel, danmaku
  overlay, lyrics bar, gestures, context menu, settings capability gates, sleep timer, Media Info
  text and HUD; GPUI widget/window/GPU pixel tests for live theme/shader/danmaku/thumbnail
  rendering, real mouse/trackpad events, native dialogs and real audio output are Prism-owned
  shared UI gaps or platform manual items. Add shared widget tests in `lumina-ui` rather than
  claiming these manual checks are automated.
- Linux manual P3 checks were not executed in this docs-only change; the Linux reference contract
  is the observable behavior + automated test mapping above. Windows/macOS P3 runtime remains
  compile/CI-verified but device-unverified (and macOS HDR/SDR is `Partial`). Mobile platforms must
  apply the owner-approved exemptions above with graceful capability degradation and must match
  all other P3 criteria; their device/simulator runtime remains their own verification evidence.
- Shared docs cross-links (`docs/TESTING.md`, `docs/PARITY.md`, `docs/VERIFICATION.md`) are
  Beacon-owned; updates to register this P3 acceptance contract are via Helm/Beacon (Item 16), not
  made here.
