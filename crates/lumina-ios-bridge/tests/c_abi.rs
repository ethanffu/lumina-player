use std::ffi::{CStr, CString};
use std::sync::{Mutex, OnceLock};

use lumina_ios_bridge::{
    lumina_ios_bridge_version, lumina_ios_capabilities, lumina_ios_dispatch,
    lumina_ios_free_string, lumina_ios_init, lumina_ios_on_host_event, lumina_ios_poll_events,
    lumina_ios_poll_ops, lumina_ios_shutdown, lumina_ios_snapshot,
};
use serde_json::{Value, json};

// All C ABI calls share one process-wide singleton and mutate the process
// environment during init; serialize tests in this binary.
static TEST_LOCK: Mutex<()> = Mutex::new(());

fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

unsafe fn take_json(ptr: *mut std::ffi::c_char) -> Value {
    assert!(!ptr.is_null(), "bridge returned a null pointer");
    let text = unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .expect("bridge response must be UTF-8 JSON")
        .to_owned();
    unsafe { lumina_ios_free_string(ptr) };
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("invalid JSON response: {err}: {text}"))
}

fn c_string(value: &str) -> CString {
    CString::new(value).expect("test input must not contain NUL")
}

fn call_with_arg(
    function: unsafe extern "C" fn(*const std::ffi::c_char) -> *mut std::ffi::c_char,
    arg: &str,
) -> Value {
    let input = c_string(arg);
    unsafe { take_json(function(input.as_ptr())) }
}

fn fresh_temp() -> &'static tempfile::TempDir {
    // lumina-core's AppPaths injection is process-wide (OnceLock), so every
    // successful init in this test binary shares the same four directories;
    // clean their contents before each test to keep tests independent.
    static ROOT: OnceLock<tempfile::TempDir> = OnceLock::new();
    let root = ROOT.get_or_init(|| tempfile::tempdir().expect("shared tempdir"));
    if let Ok(entries) = std::fs::read_dir(root.path()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    root
}

fn init_options(temp: &tempfile::TempDir) -> Value {
    json!({
        "config_dir": temp.path().join("config"),
        "data_dir": temp.path().join("data"),
        "cache_dir": temp.path().join("cache"),
        "temp_dir": temp.path().join("tmp"),
    })
}

fn init(temp: &tempfile::TempDir) -> Value {
    call_with_arg(lumina_ios_init, &init_options(temp).to_string())
}

fn reset() {
    unsafe {
        let _ = take_json(lumina_ios_shutdown());
    }
}

#[test]
fn version_is_static_c_string_and_null_safety() {
    let _lock = test_lock();
    reset();

    let version = unsafe { CStr::from_ptr(lumina_ios_bridge_version()) }
        .to_str()
        .unwrap();
    assert_eq!(version, "0.1.0");
    // The static version string must not be freed; freeing NULL is a no-op.
    unsafe { lumina_ios_free_string(std::ptr::null_mut()) };

    // Null arguments return stable error prefixes on every string entry point.
    unsafe {
        let init_null = take_json(lumina_ios_init(std::ptr::null()));
        assert_eq!(init_null["error"], "null_pointer: options_json is null");
        assert_eq!(init_null["errorCode"], "invalid_input");
        let dispatch_null = take_json(lumina_ios_dispatch(std::ptr::null()));
        assert_eq!(dispatch_null["error"], "null_pointer: action_json is null");
        assert_eq!(dispatch_null["errorCode"], "invalid_input");
        let event_null = take_json(lumina_ios_on_host_event(std::ptr::null()));
        assert_eq!(event_null["error"], "null_pointer: event_json is null");
        assert_eq!(event_null["errorCode"], "invalid_input");
    }

    // Before init, stateful calls fail with not_initialized while
    // capabilities remain available.
    unsafe {
        let snapshot = take_json(lumina_ios_snapshot());
        assert!(
            snapshot["error"]
                .as_str()
                .unwrap()
                .starts_with("not_initialized:")
        );
        assert_eq!(snapshot["errorCode"], "not_initialized");
        let dispatch = call_with_arg(lumina_ios_dispatch, r#"{"action":"play"}"#);
        assert!(
            dispatch["error"]
                .as_str()
                .unwrap()
                .starts_with("not_initialized:")
        );
        let events = take_json(lumina_ios_poll_events());
        assert!(
            events["error"]
                .as_str()
                .unwrap()
                .starts_with("not_initialized:")
        );
        let ops = take_json(lumina_ios_poll_ops());
        assert!(
            ops["error"]
                .as_str()
                .unwrap()
                .starts_with("not_initialized:")
        );
        let event = call_with_arg(
            lumina_ios_on_host_event,
            r#"{"generation":1,"type":"completed"}"#,
        );
        assert!(
            event["error"]
                .as_str()
                .unwrap()
                .starts_with("not_initialized:")
        );
    }

    let capabilities = unsafe { take_json(lumina_ios_capabilities()) };
    assert_eq!(capabilities["api_version"], 1);
    assert_eq!(capabilities["volume_max_percent"], 100);
    assert_eq!(capabilities["supports_external_subtitle"], true);
    assert_eq!(capabilities["supports_subtitle_style"], true);
    assert_eq!(capabilities["supports_themes"], true);
    assert_eq!(capabilities["supports_locale"], true);
    assert_eq!(capabilities["supports_shortcuts"], true);
    assert_eq!(capabilities["supports_subtitle_delay"], false);
    assert_eq!(capabilities["supports_chapters"], false);
    assert_eq!(capabilities["supports_screenshot"], false);
    assert_eq!(capabilities["supports_video_transform"], false);
    assert_eq!(capabilities["supports_video_adjustments"], false);
    assert_eq!(capabilities["supports_stats"], false);
    assert_eq!(capabilities["supports_background_audio"], false);
    assert_eq!(capabilities["supports_picture_in_picture"], false);
    assert_eq!(capabilities["supports_ab_loop"], true);
    assert_eq!(capabilities["supports_ass_styling"], false);
    assert_eq!(capabilities["supports_track_select"], true);
    assert_eq!(
        capabilities["hwdec_modes"],
        json!(["auto-safe", "videotoolbox"])
    );
    let generic = &capabilities["playbackCapabilities"];
    assert_eq!(generic["volume_min"], 0.0);
    assert_eq!(generic["volume_max"], 100.0);
    assert_eq!(generic["speed_range"], json!({"min": 0.25, "max": 4.0}));
    assert_eq!(generic["revision"], 0);
    assert_eq!(
        generic["hwdec"]["modes"],
        json!(["auto-safe", "videotoolbox"])
    );
    let features = generic["features"].as_array().unwrap();
    for expected in [
        "local_path_source",
        "network_uri_source",
        "audio_track_selection",
        "subtitle_track_selection",
        "external_subtitles",
        "subtitle_style",
        "ab_loop",
    ] {
        assert!(
            features.iter().any(|feature| feature == expected),
            "missing generic feature {expected}"
        );
    }
    for absent in [
        "file_descriptor_source",
        "volume_boost",
        "secondary_subtitle",
        "subtitle_delay",
        "chapters",
        "screenshot",
        "video_transform",
        "video_adjustments",
        "stats",
        "audio_equalizer",
        "glsl_shaders",
        "network_config",
    ] {
        assert!(
            !features.iter().any(|feature| feature == absent),
            "unsupported generic feature {absent} must be absent"
        );
    }
    assert!(
        capabilities["supported_commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|command| command == "set_audio_track")
    );
    assert!(
        capabilities["supported_commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|command| command == "set_subtitle_track")
    );
    assert_eq!(
        capabilities["parityCapabilities"]["features"],
        json!([
            "subtitle_discovery",
            "subtitle_basic_styling",
            "library_scan",
            "library_resume",
            "history",
            "playlists",
            "favorites",
            "search",
            "themes",
            "locale",
            "shortcuts"
        ])
    );
    assert_eq!(capabilities["p2Capabilities"]["themes_locale"], true);
    assert_eq!(capabilities["p2Capabilities"]["media_library"], true);
    assert_eq!(
        capabilities["p2Capabilities"]["history_playlists_favorites_search"],
        true
    );
    assert_eq!(
        capabilities["p2Capabilities"]["keyboard_pointer_shortcuts"],
        true
    );
    assert_eq!(
        capabilities["exemptions"]["glsl_shaders_mpv_filters"]["supported"],
        false
    );
    assert_eq!(
        capabilities["exemptions"]["ytdlp_stream_resolution"]["supported"],
        false
    );
    assert_eq!(
        capabilities["exemptions"]["ffmpeg_cli_dependent_features"]["supported"],
        false
    );
    for present in ["add_external_subtitle", "update_subtitle_style"] {
        assert!(
            capabilities["supported_commands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|command| command == present),
            "supported command {present} must be advertised"
        );
    }
    for absent in [
        "seek_chapter",
        "take_screenshot",
        "set_video_transform",
        "set_video_adjustments",
    ] {
        assert!(
            !capabilities["supported_commands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|command| command == absent),
            "unsupported command {absent} must not be advertised"
        );
    }
    reset();
}

#[test]
fn init_dispatch_poll_snapshot_host_event_and_shutdown_roundtrip() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();

    let init_response = init(temp);
    assert_eq!(init_response["ok"], true);
    assert_eq!(init_response["bridgeVersion"], "0.1.0");
    assert_eq!(init_response["coreVersion"], "0.1.0");
    assert_eq!(init_response["capabilities"]["api_version"], 1);
    assert_eq!(
        init_response["capabilities"]["supported_commands"][0],
        "load"
    );

    // Double init fails with already_initialized (also with different dirs).
    let second = init(temp);
    assert!(
        second["error"]
            .as_str()
            .unwrap()
            .starts_with("already_initialized:")
    );
    assert_eq!(second["errorCode"], "already_initialized");

    // All four explicit directories are created and installed as AppPaths.
    for path in [
        temp.path().join("config"),
        temp.path().join("data"),
        temp.path().join("cache"),
        temp.path().join("tmp"),
    ] {
        assert!(path.is_dir(), "missing directory {}", path.display());
    }
    let app_paths = lumina_core::app_paths().expect("AppPaths must be injected");
    assert_eq!(app_paths.config_dir, temp.path().join("config"));
    assert_eq!(app_paths.data_dir, temp.path().join("data"));
    assert_eq!(app_paths.cache_dir, temp.path().join("cache"));
    assert_eq!(app_paths.temp_dir, temp.path().join("tmp"));
    let other = tempfile::tempdir().unwrap();
    let other_response = init(&other);
    assert!(
        other_response["error"]
            .as_str()
            .unwrap()
            .starts_with("already_initialized:")
    );

    // Capabilities JSON is identical before/after init.
    let capabilities = unsafe { take_json(lumina_ios_capabilities()) };
    assert_eq!(capabilities, init_response["capabilities"]);

    // Open a real file through dispatch and poll the queued host ops.
    let media_path = temp.path().join("clip.mp4");
    std::fs::write(&media_path, b"").unwrap();
    let open_action = json!({
        "action": "open_source",
        "source": {"local_path": media_path},
    });
    let dispatch = call_with_arg(lumina_ios_dispatch, &open_action.to_string());
    assert!(dispatch["events"].is_array());
    assert!(
        dispatch["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["event"] == "playlist_changed")
    );

    // Production canonicalizes existing local files before storing them
    // (the tempdir may sit behind a symlink, e.g. /var -> /private/var on
    // macOS), so mirror that runtime result here.
    let expected_path = Value::String(
        std::fs::canonicalize(&media_path)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    let ops = unsafe { take_json(lumina_ios_poll_ops()) };
    let ops_array = ops.as_array().expect("poll_ops returns an array");
    assert_eq!(ops_array.len(), 1);
    assert_eq!(ops_array[0]["seq"], 1);
    assert_eq!(ops_array[0]["generation"], 1);
    assert_eq!(ops_array[0]["op"], "load");
    assert_eq!(ops_array[0]["source"]["local_path"], expected_path);
    // Ops drain on poll.
    let drained = unsafe { take_json(lumina_ios_poll_ops()) };
    assert_eq!(drained, json!([]));

    // Snapshot reflects the loading state.
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["status"], "loading");
    assert_eq!(snapshot["source"]["local_path"], expected_path);
    assert_eq!(snapshot["viewport"], json!({"width": 1280, "height": 720}));
    assert!(snapshot["playlist"]["items"].is_array());

    // Host prepared event advances the controller to playing.
    let prepared = call_with_arg(
        lumina_ios_on_host_event,
        r#"{
            "generation": 1,
            "type": "prepared",
            "duration_secs": 42.0,
            "width": 1280,
            "height": 720,
            "has_video": true,
            "has_audio": true,
            "title": "Clip"
        }"#,
    );
    assert!(prepared["events"].is_array());
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["status"], "playing");
    assert_eq!(snapshot["title"], "Clip");
    assert_eq!(snapshot["duration"], 42.0);

    // Dispatch volume and confirm the controller event plus host op.
    let volume = call_with_arg(
        lumina_ios_dispatch,
        r#"{"action":"set_volume","volume":80.0}"#,
    );
    assert!(volume["events"].as_array().unwrap().iter().any(|event| {
        event["event"] == "osd" && event["kind"] == "volume" && event["text"] == "Volume 80%"
    }));
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["volume"], 80.0);
    let ops = unsafe { take_json(lumina_ios_poll_ops()) };
    assert_eq!(ops.as_array().unwrap().len(), 1);
    assert_eq!(ops[0]["op"], "set_volume");
    assert_eq!(ops[0]["volume_percent"], 80.0);

    // poll_events drains backend markers into controller events.
    let polled = unsafe { take_json(lumina_ios_poll_events()) };
    assert!(polled["events"].is_array());

    // Stopping via dispatch drains cleanly and host events for stale
    // generations are ignored without error.
    let stop = call_with_arg(lumina_ios_dispatch, r#"{"action":"stop"}"#);
    assert!(stop["events"].is_array());
    let stale = call_with_arg(
        lumina_ios_on_host_event,
        r#"{"generation":1,"type":"completed"}"#,
    );
    assert_eq!(stale, json!({"events": []}));

    // Shutdown is idempotent and resets the singleton; init works again.
    let shutdown = unsafe { take_json(lumina_ios_shutdown()) };
    assert_eq!(shutdown, json!({"ok": true}));
    let shutdown_again = unsafe { take_json(lumina_ios_shutdown()) };
    assert_eq!(shutdown_again, json!({"ok": true}));
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert!(
        snapshot["error"]
            .as_str()
            .unwrap()
            .starts_with("not_initialized:")
    );

    let reinit = init(temp);
    assert_eq!(reinit["ok"], true);
    reset();
}

#[test]
fn malformed_inputs_and_camel_case_options() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();

    let bad_init = call_with_arg(lumina_ios_init, "{not json");
    assert!(
        bad_init["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_json:")
    );
    let missing_init = call_with_arg(lumina_ios_init, r#"{"config_dir":"/tmp"}"#);
    assert!(
        missing_init["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_json:")
    );
    let empty_init = call_with_arg(lumina_ios_init, r#"{"config_dir":"","data_dir":"/tmp/x"}"#);
    assert!(
        empty_init["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_json:")
    );

    // camelCase aliases are accepted for Swift-facing callers.
    let options = json!({
        "configDir": temp.path().join("config"),
        "dataDir": temp.path().join("data"),
        "cacheDir": temp.path().join("cache"),
        "tempDir": temp.path().join("tmp"),
    });
    let init_response = call_with_arg(lumina_ios_init, &options.to_string());
    assert_eq!(init_response["ok"], true);

    let bad_dispatch = call_with_arg(lumina_ios_dispatch, "{not json");
    assert!(
        bad_dispatch["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_json:")
    );
    assert_eq!(bad_dispatch["errorCode"], "invalid_input");
    let bad_action = call_with_arg(lumina_ios_dispatch, r#"{"action":"nope"}"#);
    assert!(
        bad_action["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_action:")
    );
    assert_eq!(bad_action["errorCode"], "invalid_input");
    let missing_field = call_with_arg(lumina_ios_dispatch, r#"{"action":"set_volume"}"#);
    assert!(
        missing_field["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_action:")
    );
    let bad_event = call_with_arg(lumina_ios_on_host_event, "[]");
    assert!(
        bad_event["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_json:")
    );
    let unknown_event = call_with_arg(
        lumina_ios_on_host_event,
        r#"{"generation":1,"type":"nope"}"#,
    );
    assert!(
        unknown_event["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_json:")
    );
    reset();
}

#[test]
fn init_falls_back_to_in_memory_db_when_library_db_cannot_open() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();
    let data_dir = temp.path().join("data");
    // A directory at the library.db path makes SQLite open fail after the
    // data directory itself is created successfully.
    std::fs::create_dir_all(data_dir.join("library.db")).unwrap();
    let options = json!({
        "config_dir": temp.path().join("config"),
        "data_dir": data_dir,
        "cache_dir": temp.path().join("cache"),
        "temp_dir": temp.path().join("tmp"),
    });
    let init_response = call_with_arg(lumina_ios_init, &options.to_string());
    assert_eq!(init_response["ok"], true);

    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["status"], "idle");
    assert_eq!(snapshot["playlist"]["items"], json!([]));
    reset();
}

#[test]
fn init_reports_core_errors_for_unwritable_directories() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();
    let blocked = temp.path().join("not_a_dir");
    std::fs::write(&blocked, b"file").unwrap();
    let options = json!({
        "config_dir": blocked.join("config"),
        "data_dir": temp.path().join("data"),
    });
    let init_response = call_with_arg(lumina_ios_init, &options.to_string());
    assert!(
        init_response["error"]
            .as_str()
            .unwrap()
            .starts_with("core:")
    );
    assert_eq!(init_response["errorCode"], "io");

    // Failed init left the singleton uninitialized.
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert!(
        snapshot["error"]
            .as_str()
            .unwrap()
            .starts_with("not_initialized:")
    );
    reset();
}

#[test]
fn track_selection_and_playlist_roundtrip_through_c_abi() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();
    let init_response = init(temp);
    assert_eq!(init_response["ok"], true);
    assert_eq!(
        init_response["capabilities"]["playbackCapabilities"]["revision"],
        0
    );

    let media_path = temp.path().join("clip.mkv");
    std::fs::write(&media_path, b"").unwrap();
    let open_action = json!({
        "action": "open_source",
        "source": {"local_path": media_path},
    });
    let dispatch = call_with_arg(lumina_ios_dispatch, &open_action.to_string());
    assert!(dispatch["events"].is_array());
    let ops = unsafe { take_json(lumina_ios_poll_ops()) };
    let load = &ops.as_array().unwrap()[0];
    assert_eq!(load["op"], "load");
    let generation = load["generation"].as_u64().unwrap();

    let prepared = call_with_arg(
        lumina_ios_on_host_event,
        &json!({
            "generation": generation,
            "type": "prepared",
            "duration_secs": 60.0,
            "width": 640,
            "height": 360,
            "has_video": true,
            "has_audio": true,
            "title": "Clip"
        })
        .to_string(),
    );
    assert!(prepared["events"].is_array());

    let tracks = call_with_arg(
        lumina_ios_on_host_event,
        &json!({
            "generation": generation,
            "type": "tracks",
            "audio": [{
                "id": 1,
                "track_type": "audio",
                "title": "English",
                "lang": "en",
                "codec": null,
                "selected": true,
                "external": false,
                "external_filename": null,
                "default": true
            }, {
                "id": 2,
                "track_type": "audio",
                "title": "Japanese",
                "lang": "ja",
                "codec": null,
                "selected": false,
                "external": false,
                "external_filename": null,
                "default": false
            }],
            "subtitle": [{
                "id": 1,
                "track_type": "subtitle",
                "title": "English",
                "lang": "en",
                "codec": null,
                "selected": false,
                "external": false,
                "external_filename": null,
                "default": false
            }]
        })
        .to_string(),
    );
    assert!(tracks["events"].is_array());

    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["audio_tracks"].as_array().unwrap().len(), 2);
    assert_eq!(snapshot["subtitle_tracks"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["active_audio_track"], 1);

    let select_audio = call_with_arg(
        lumina_ios_dispatch,
        r#"{"action":"set_audio_track","track_id":2}"#,
    );
    assert!(select_audio["events"].is_array());
    let select_subtitle = call_with_arg(
        lumina_ios_dispatch,
        r#"{"action":"set_subtitle_track","track_id":1}"#,
    );
    assert!(select_subtitle["events"].is_array());
    let ops = unsafe { take_json(lumina_ios_poll_ops()) };
    let ops = ops.as_array().unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0]["op"], "set_audio_track");
    assert_eq!(ops[0]["track_id"], 2);
    assert_eq!(ops[1]["op"], "set_subtitle_track");
    assert_eq!(ops[1]["track_id"], 1);

    // Queue actions via the bridge: enqueue a second source, clear the queue.
    let second = temp.path().join("second.mp4");
    std::fs::write(&second, b"").unwrap();
    let enqueue = call_with_arg(
        lumina_ios_dispatch,
        &json!({
            "action": "enqueue_sources",
            "sources": [{"local_path": second}]
        })
        .to_string(),
    );
    assert!(enqueue["events"].is_array());
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["playlist"]["items"].as_array().unwrap().len(), 2);
    let clear = call_with_arg(lumina_ios_dispatch, r#"{"action":"clear_playlist"}"#);
    assert!(clear["events"].is_array());
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["playlist"]["items"], json!([]));
    assert_eq!(snapshot["status"], "idle");
    reset();
}

#[test]
fn relative_and_empty_paths_are_rejected_with_invalid_input_code() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();

    let relative = json!({
        "config_dir": "relative/config",
        "data_dir": temp.path().join("data"),
        "cache_dir": temp.path().join("cache"),
        "temp_dir": temp.path().join("tmp"),
    });
    let rejected = call_with_arg(lumina_ios_init, &relative.to_string());
    assert!(
        rejected["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_json:")
    );
    assert_eq!(rejected["errorCode"], "invalid_input");

    let empty_cache = json!({
        "config_dir": temp.path().join("config"),
        "data_dir": temp.path().join("data"),
        "cache_dir": "",
        "temp_dir": temp.path().join("tmp"),
    });
    let rejected = call_with_arg(lumina_ios_init, &empty_cache.to_string());
    assert!(
        rejected["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_json:")
    );
    assert_eq!(rejected["errorCode"], "invalid_input");

    // Failed validation must not initialize the singleton.
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["errorCode"], "not_initialized");
    reset();
}

#[test]
fn conflicting_reinit_after_shutdown_returns_already_initialized() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();
    let first = init(temp);
    assert_eq!(first["ok"], true);
    let shutdown = unsafe { take_json(lumina_ios_shutdown()) };
    assert_eq!(shutdown, json!({"ok": true}));

    let other = json!({
        "config_dir": temp.path().join("other/config"),
        "data_dir": temp.path().join("other/data"),
        "cache_dir": temp.path().join("other/cache"),
        "temp_dir": temp.path().join("other/tmp"),
    });
    let conflict = call_with_arg(lumina_ios_init, &other.to_string());
    assert!(
        conflict["error"]
            .as_str()
            .unwrap()
            .starts_with("already_initialized:")
    );
    assert_eq!(conflict["errorCode"], "already_initialized");
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["errorCode"], "not_initialized");

    // Re-initializing with the original directories works after shutdown.
    let reinit = init(temp);
    assert_eq!(reinit["ok"], true);
    reset();
}

#[test]
fn subtitle_discovery_overlay_style_and_appearance_persist_through_c_abi() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();
    let init_response = init(temp);
    assert_eq!(init_response["ok"], true);

    let media_path = temp.path().join("movie.mp4");
    std::fs::write(&media_path, b"video").unwrap();
    let subtitle_path = temp.path().join("movie.en.srt");
    std::fs::write(
        &subtitle_path,
        "1\n00:00:01,000 --> 00:00:02,000\nFirst line\n\n2\n00:00:03,000 --> 00:00:04,000\nSecond line\n",
    )
    .unwrap();

    let open = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "open_source", "source": {"local_path": media_path}}).to_string(),
    );
    assert!(open["events"].is_array());
    let ops = unsafe { take_json(lumina_ios_poll_ops()) };
    let generation = ops.as_array().unwrap()[0]["generation"].as_u64().unwrap();
    let prepared = call_with_arg(
        lumina_ios_on_host_event,
        &json!({
            "generation": generation,
            "type": "prepared",
            "duration_secs": 10.0,
            "width": 640,
            "height": 360,
            "has_video": true,
            "has_audio": true,
            "title": "Movie"
        })
        .to_string(),
    );
    assert!(prepared["events"].is_array());

    // Discovery returns candidate DTOs additively on the dispatch response.
    let discovery = call_with_arg(
        lumina_ios_dispatch,
        &json!({
            "action": "discover_external_subtitles",
            "media_uri": media_path.to_string_lossy(),
            "preferred_languages": ["en"]
        })
        .to_string(),
    );
    let candidates = discovery["subtitle_discovery"]["candidates"]
        .as_array()
        .expect("subtitle discovery response");
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["display_name"], "movie.en.srt");
    assert_eq!(candidates[0]["language"], "en");
    assert_eq!(candidates[0]["format"], "srt");
    assert_eq!(candidates[0]["match_score"], 100);
    assert_eq!(discovery["subtitle_discovery"]["scanned_directories"], 1);

    // Invalid subtitle paths warn instead of emitting a success OSD.
    let bad = call_with_arg(
        lumina_ios_dispatch,
        &json!({
            "action": "add_external_subtitle",
            "path": temp.path().join("missing.srt")
        })
        .to_string(),
    );
    let bad_events = bad["events"].as_array().unwrap();
    assert!(bad_events.iter().any(|event| {
        event["event"] == "osd"
            && event["kind"] == "warning"
            && event["text"]
                .as_str()
                .is_some_and(|text| text.starts_with("ios:"))
    }));
    assert!(!bad_events.iter().any(|event| {
        event["event"] == "osd"
            && event["text"]
                .as_str()
                .is_some_and(|text| text.starts_with("Subtitle loaded:"))
    }));

    // Loading a valid external subtitle parses cues and enqueues the host op.
    let loaded = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "add_external_subtitle", "path": subtitle_path}).to_string(),
    );
    assert!(loaded["events"].as_array().unwrap().iter().any(|event| {
        event["event"] == "osd" && event["text"] == "Subtitle loaded: movie.en.srt"
    }));
    assert!(
        loaded["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| { event["event"] == "subtitle_changed" && event["cue_count"] == 2 })
    );
    let ops = unsafe { take_json(lumina_ios_poll_ops()) };
    assert!(ops.as_array().unwrap().iter().any(|op| {
        op["op"] == "add_external_subtitle"
            && op["path"] == subtitle_path.to_string_lossy().as_ref()
    }));

    // Position events drive the Rust-computed active cue in the snapshot.
    let positioned = call_with_arg(
        lumina_ios_on_host_event,
        &json!({
            "generation": generation,
            "type": "position",
            "position_secs": 3.5,
            "duration_secs": 10.0
        })
        .to_string(),
    );
    assert!(positioned["events"].is_array());
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["position"], 3.5);
    assert_eq!(snapshot["subtitle_overlay"]["cue_count"], 2);
    assert_eq!(
        snapshot["subtitle_overlay"]["active_cue"]["text"],
        "Second line"
    );
    assert_eq!(snapshot["subtitle_overlay"]["active_cue"]["index"], 1);
    assert_eq!(
        snapshot["subtitle_candidates"][0]["display_name"],
        "movie.en.srt"
    );

    // Style changes persist into config.toml and the snapshot.
    let style = json!({
        "action": "set_subtitle_style",
        "style": {
            "font_family": "Helvetica",
            "font_scale_percent": 150.0,
            "text_color_rgb": 16707072,
            "background_color_rgb": 0,
            "background_opacity_percent": 60.0,
            "outline_color_rgb": 1193046,
            "outline_enabled": true,
            "bold": true,
            "italic": false,
            "alignment": "middle",
            "vertical_margin_percent": 12.0
        }
    });
    let styled = call_with_arg(lumina_ios_dispatch, &style.to_string());
    assert!(
        styled["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| { event["event"] == "subtitle_style_changed" })
    );
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["subtitle_style"]["font_scale_percent"], 150.0);
    assert_eq!(snapshot["subtitle_style"]["bold"], true);
    assert_eq!(
        snapshot["subtitle_style"]["background_opacity_percent"],
        60.0
    );
    let config_text = std::fs::read_to_string(temp.path().join("config/config.toml")).unwrap();
    assert!(config_text.contains("scale = 1.5"), "{config_text}");
    assert!(config_text.contains("bold = true"), "{config_text}");

    // Selecting null disables the external overlay.
    let disabled = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "select_external_subtitle", "path": null}).to_string(),
    );
    assert!(
        disabled["events"].as_array().unwrap().iter().any(|event| {
            event["event"] == "osd" && event["text"] == "External subtitle disabled"
        })
    );
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert!(snapshot.get("subtitle_overlay").is_none());

    // Appearance changes persist and are projected in the snapshot.
    let appearance = call_with_arg(
        lumina_ios_dispatch,
        &json!({
            "action": "set_appearance",
            "language": "zh_cn",
            "theme_mode": "dark",
            "accent_color": "violet"
        })
        .to_string(),
    );
    assert!(
        appearance["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| {
                event["event"] == "appearance_changed"
                    && event["language"] == "zh_cn"
                    && event["theme_mode"] == "dark"
                    && event["accent_color"] == "violet"
            })
    );
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["appearance"]["language"], "zh_cn");
    assert_eq!(snapshot["appearance"]["theme_mode"], "dark");
    assert_eq!(snapshot["appearance"]["accent_color"], "violet");

    // Re-init reloads persisted style and appearance from config.toml.
    let shutdown = unsafe { take_json(lumina_ios_shutdown()) };
    assert_eq!(shutdown, json!({"ok": true}));
    let reinit = init(temp);
    assert_eq!(reinit["ok"], true);
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["subtitle_style"]["font_scale_percent"], 150.0);
    assert_eq!(snapshot["subtitle_style"]["bold"], true);
    assert_eq!(snapshot["subtitle_style"]["vertical_margin_percent"], 12.0);
    assert_eq!(snapshot["appearance"]["language"], "zh_cn");
    assert_eq!(snapshot["appearance"]["theme_mode"], "dark");
    assert_eq!(snapshot["appearance"]["accent_color"], "violet");
    reset();
}

#[test]
fn subtitle_style_boundary_clamps_and_persists_across_reinit() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();
    let init_response = init(temp);
    assert_eq!(init_response["ok"], true);

    let action = json!({
        "action": "set_subtitle_style",
        "style": {
            "font_family": "Helvetica",
            "font_scale_percent": 300.0,
            "text_color_rgb": 16772608,
            "background_color_rgb": 0,
            "background_opacity_percent": 100.0,
            "outline_color_rgb": 1193046,
            "outline_enabled": true,
            "bold": true,
            "italic": false,
            "alignment": "middle",
            "vertical_margin_percent": 50.0
        }
    });
    let response = call_with_arg(lumina_ios_dispatch, &action.to_string());
    assert!(response["events"].is_array());
    assert!(
        !response["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| { event["event"] == "osd" && event["kind"] == "warning" })
    );

    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["subtitle_style"]["font_scale_percent"], 250.0);
    assert_eq!(
        snapshot["subtitle_style"]["background_opacity_percent"],
        85.0
    );
    let config_text = std::fs::read_to_string(temp.path().join("config/config.toml")).unwrap();
    assert!(config_text.contains("scale = 2.5"), "{config_text}");
    assert!(config_text.contains("bg_opacity = 0.85"), "{config_text}");

    let shutdown = unsafe { take_json(lumina_ios_shutdown()) };
    assert_eq!(shutdown, json!({"ok": true}));
    let reinit = init(temp);
    assert_eq!(reinit["ok"], true);
    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["subtitle_style"]["font_scale_percent"], 250.0);
    assert_eq!(
        snapshot["subtitle_style"]["background_opacity_percent"],
        85.0
    );
    assert_eq!(snapshot["subtitle_style"]["bold"], true);
    assert_eq!(snapshot["subtitle_style"]["vertical_margin_percent"], 50.0);
    reset();
}

#[test]
fn p2_content_persists_across_c_abi_shutdown_and_reinit() {
    let _lock = test_lock();
    reset();
    let temp = fresh_temp();
    let init_response = init(temp);
    assert_eq!(init_response["ok"], true);

    // Real sandbox media folder: nested video + root video + hidden/non-media.
    let library_dir = temp.path().join("media");
    std::fs::create_dir_all(library_dir.join("sub")).unwrap();
    std::fs::write(library_dir.join("ClipOne.mp4"), b"video-one").unwrap();
    std::fs::write(library_dir.join("sub/ClipTwo.mp4"), b"video-two").unwrap();
    std::fs::write(library_dir.join(".hidden.mp4"), b"hidden").unwrap();
    std::fs::write(library_dir.join("notes.txt"), b"notes").unwrap();
    let clip_one = library_dir.join("ClipOne.mp4");
    let clip_two = library_dir.join("sub/ClipTwo.mp4");

    let added = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "add_library_folder", "path": library_dir.to_string_lossy()}).to_string(),
    );
    assert_eq!(
        added["library_folders"][0]["path"],
        std::fs::canonicalize(&library_dir)
            .unwrap()
            .to_string_lossy()
            .as_ref()
    );
    assert!(
        added["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["event"] == "library_changed")
    );

    let scanned = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "scan_library"}).to_string(),
    );
    assert_eq!(scanned["library_folders"][0]["item_count"], 2);
    assert!(
        scanned["events"].as_array().unwrap().iter().any(|event| {
            event["event"] == "osd" && event["i18n_key"] == "OsdLibraryScanComplete"
        })
    );
    let page = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "query_library", "sort_by": "title_asc"}).to_string(),
    );
    assert_eq!(page["library_page"]["total"], 2);
    assert_eq!(page["library_page"]["items"][0]["title"], "ClipOne");
    let clip_one_uri = page["library_page"]["items"][0]["uri"]
        .as_str()
        .unwrap()
        .to_string();

    // Favorite one item.
    let favorited = call_with_arg(
        lumina_ios_dispatch,
        &json!({
            "action": "toggle_favorite",
            "uri": clip_one_uri,
            "title": "ClipOne",
            "media_kind": "video"
        })
        .to_string(),
    );
    assert!(
        favorited["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["event"] == "favorites_changed")
    );

    // Play ClipOne through host events so history + resume position persist.
    let opened = call_with_arg(
        lumina_ios_dispatch,
        &json!({
            "action": "open_source",
            "source": {"local_path": clip_one.to_string_lossy()}
        })
        .to_string(),
    );
    assert!(
        opened["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["event"] == "playlist_changed")
    );
    let ops = unsafe { take_json(lumina_ios_poll_ops()) };
    let load_op = ops
        .as_array()
        .unwrap()
        .iter()
        .find(|op| op["op"] == "load")
        .expect("load op queued");
    let generation = load_op["generation"].as_u64().unwrap();
    let prepared = call_with_arg(
        lumina_ios_on_host_event,
        &json!({
            "generation": generation,
            "type": "prepared",
            "duration_secs": 100.0,
            "width": 640,
            "height": 360,
            "has_video": true,
            "has_audio": true,
            "title": "ClipOne"
        })
        .to_string(),
    );
    assert!(prepared["events"].is_array());
    let _ = call_with_arg(
        lumina_ios_on_host_event,
        &json!({"generation": generation, "type": "state", "state": "playing"}).to_string(),
    );
    let _ = call_with_arg(
        lumina_ios_on_host_event,
        &json!({
            "generation": generation,
            "type": "position",
            "position_secs": 30.0,
            "duration_secs": 100.0
        })
        .to_string(),
    );
    let _ = call_with_arg(
        lumina_ios_on_host_event,
        &json!({"generation": generation, "type": "state", "state": "paused"}).to_string(),
    );
    // Save the queue (ClipOne + sibling ClipTwo discovered by open_source).
    let saved = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "save_queue_as_playlist", "name": "P2 Persist Mix"}).to_string(),
    );
    let playlists = saved["saved_playlists"].as_array().unwrap();
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0]["name"], "P2 Persist Mix");
    let playlist_id = playlists[0]["id"].as_i64().unwrap();
    assert_eq!(playlists[0]["item_count"], 2);
    let _ = call_with_arg(
        lumina_ios_dispatch,
        &json!({
            "action": "rename_saved_playlist",
            "playlist_id": playlist_id,
            "name": "P2 Renamed Mix"
        })
        .to_string(),
    );
    let _ = clip_two;

    // Custom smart playlist rules persist alongside saved playlists.
    let created_rule = call_with_arg(
        lumina_ios_dispatch,
        &json!({
            "action": "create_custom_smart_playlist",
            "draft": {
                "name": "P2 Persist Rule",
                "media_kind": "video",
                "query": "clip",
                "tag": "",
                "excluded_tags": "",
                "require_all_tags": true,
                "watched": "any",
                "resume": "any",
                "sort": "title",
                "limit": 25,
                "folder_ids": [],
                "folder_scope": "any"
            }
        })
        .to_string(),
    );
    assert_eq!(
        created_rule["custom_smart_playlists"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        created_rule["custom_smart_playlists"][0]["name"],
        "P2 Persist Rule"
    );
    let rule_id = created_rule["custom_smart_playlists"][0]["id"]
        .as_i64()
        .unwrap();
    assert_eq!(created_rule["custom_smart_playlists"][0]["item_count"], 2);

    // Shut down and re-initialize against the same injected sandbox dirs/DB.
    reset();
    let reinit = init(temp);
    assert_eq!(reinit["ok"], true);

    let snapshot = unsafe { take_json(lumina_ios_snapshot()) };
    assert_eq!(snapshot["library_folders"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["library_folders"][0]["item_count"], 2);
    assert!(
        snapshot["recent_in_progress"]
            .as_array()
            .is_some_and(|entries| !entries.is_empty()),
        "history/resume position must persist: {snapshot}"
    );

    let queried = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "query_library", "watched": "all"}).to_string(),
    );
    assert_eq!(queried["library_page"]["total"], 2);
    let items = queried["library_page"]["items"].as_array().unwrap();
    let clip_item = items
        .iter()
        .find(|item| item["title"] == "ClipOne")
        .expect("ClipOne persisted");
    assert_eq!(clip_item["favorite"], true);
    assert!(clip_item["progress"].as_f64().unwrap() > 0.0);

    let favorites = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "list_favorites", "query": ""}).to_string(),
    );
    assert_eq!(favorites["favorites"].as_array().unwrap().len(), 1);
    assert_eq!(favorites["favorites"][0]["title"], "ClipOne");

    let history = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "list_history", "limit": 10}).to_string(),
    );
    let entries = history["history"].as_array().unwrap();
    assert!(entries.iter().any(|entry| entry["title"] == "ClipOne"));
    let recent = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "recent_in_progress", "limit": 10}).to_string(),
    );
    assert!(
        recent["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["title"] == "ClipOne" && entry["resumable"] == true)
    );

    let listed = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "list_saved_playlists"}).to_string(),
    );
    let playlists = listed["saved_playlists"].as_array().unwrap();
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0]["name"], "P2 Renamed Mix");
    assert_eq!(playlists[0]["item_count"], 2);
    let persisted_id = playlists[0]["id"].as_i64().unwrap();
    let playlist_items = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "saved_playlist_items", "playlist_id": persisted_id}).to_string(),
    );
    assert_eq!(
        playlist_items["saved_playlist_items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let custom_rules = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "list_custom_smart_playlists"}).to_string(),
    );
    let rules = custom_rules["custom_smart_playlists"].as_array().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["id"], rule_id);
    assert_eq!(rules[0]["name"], "P2 Persist Rule");
    assert_eq!(rules[0]["limit"], 25);
    assert_eq!(rules[0]["sort"], "title");
    assert_eq!(rules[0]["item_count"], 2);
    let queried_rules = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "query_custom_smart_playlist", "id": rule_id}).to_string(),
    );
    assert_eq!(queried_rules["library_page"]["total"], 2);

    // Cooperative scan cancellation resets on the next scan and does not
    // poison the persisted library.
    let cancelled = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "cancel_library_scan"}).to_string(),
    );
    assert_eq!(cancelled["events"], json!([]));
    let rescanned = call_with_arg(
        lumina_ios_dispatch,
        &json!({"action": "scan_library"}).to_string(),
    );
    assert_eq!(rescanned["library_folders"][0]["item_count"], 2);
    reset();
}
