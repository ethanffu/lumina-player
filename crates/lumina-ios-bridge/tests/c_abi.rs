use std::ffi::{CStr, CString};
use std::sync::Mutex;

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

fn init(temp: &tempfile::TempDir) -> Value {
    let config_dir = temp.path().join("config");
    let data_dir = temp.path().join("data");
    let options = json!({
        "config_dir": config_dir,
        "data_dir": data_dir,
    });
    call_with_arg(lumina_ios_init, &options.to_string())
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
        let dispatch_null = take_json(lumina_ios_dispatch(std::ptr::null()));
        assert_eq!(dispatch_null["error"], "null_pointer: action_json is null");
        let event_null = take_json(lumina_ios_on_host_event(std::ptr::null()));
        assert_eq!(event_null["error"], "null_pointer: event_json is null");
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
    assert_eq!(capabilities["supports_ass_styling"], false);
    assert_eq!(
        capabilities["hwdec_modes"],
        json!(["auto-safe", "videotoolbox"])
    );
    reset();
}

#[test]
fn init_dispatch_poll_snapshot_host_event_and_shutdown_roundtrip() {
    let _lock = test_lock();
    reset();
    let temp = tempfile::tempdir().unwrap();

    let init_response = init(&temp);
    assert_eq!(init_response["ok"], true);
    assert_eq!(init_response["bridgeVersion"], "0.1.0");
    assert_eq!(init_response["coreVersion"], "0.1.0");
    assert_eq!(init_response["capabilities"]["api_version"], 1);
    assert_eq!(
        init_response["capabilities"]["supported_commands"][0],
        "load"
    );

    // Double init fails with already_initialized (also with different dirs).
    let second = init(&temp);
    assert!(
        second["error"]
            .as_str()
            .unwrap()
            .starts_with("already_initialized:")
    );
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

    let reinit = init(&temp);
    assert_eq!(reinit["ok"], true);
    reset();
}

#[test]
fn malformed_inputs_and_camel_case_options() {
    let _lock = test_lock();
    reset();
    let temp = tempfile::tempdir().unwrap();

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
    let bad_action = call_with_arg(lumina_ios_dispatch, r#"{"action":"nope"}"#);
    assert!(
        bad_action["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid_action:")
    );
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
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    // A directory at the library.db path makes SQLite open fail after the
    // data directory itself is created successfully.
    std::fs::create_dir_all(data_dir.join("library.db")).unwrap();
    let options = json!({
        "config_dir": temp.path().join("config"),
        "data_dir": data_dir,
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
    let temp = tempfile::tempdir().unwrap();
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
