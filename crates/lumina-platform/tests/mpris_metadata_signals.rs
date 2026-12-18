//! Isolated-bus integration coverage for MPRIS metadata signals.
//!
//! The test starts a private `dbus-daemon --session` instance and points the
//! in-process MPRIS service at it through `DBUS_SESSION_BUS_ADDRESS`, so it
//! never touches a user or CI session bus.

#![cfg(all(target_os = "linux", not(target_env = "ohos")))]

use std::collections::HashMap;
use std::future::poll_fn;
use std::io::{BufRead, BufReader};
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use lumina_core::{MediaMetadata, MediaSource, PlaybackStatus, PlayerSnapshot, Playlist};
use lumina_platform::mpris::{MprisService, MprisState};
use mpris_server::zbus::connection::Builder as ConnectionBuilder;
use mpris_server::zbus::export::futures_core::Stream;
use mpris_server::zbus::fdo::{PropertiesChangedStream, PropertiesProxy};
use mpris_server::zbus::names::InterfaceName;
use mpris_server::zbus::{OwnedObjectPath, OwnedVariant};

const SERVICE: &str = "org.mpris.MediaPlayer2.lumina_player";
const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";

struct PrivateBus {
    address: String,
    child: Child,
    previous_address: Option<String>,
}

impl PrivateBus {
    /// Starts an isolated session bus. Returns `None` only when `dbus-daemon`
    /// is not installed so the test can skip in minimal containers; once the
    /// process has spawned, startup failures still panic.
    fn start() -> Option<Self> {
        let mut child = match Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("skipping MPRIS metadata signal test: dbus-daemon is not installed");
                return None;
            }
            Err(err) => panic!("spawn private dbus-daemon: {err}"),
        };
        let stdout = child.stdout.take().expect("dbus-daemon stdout");
        let mut reader = BufReader::new(stdout);
        let mut address = String::new();
        reader
            .read_line(&mut address)
            .expect("read private bus address");
        let address = address.trim().to_string();
        assert!(
            address.starts_with("unix:"),
            "unexpected private bus address: {address:?}"
        );
        let previous_address = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
        // SAFETY: this integration-test binary contains this single test and
        // no other threads read the environment before the MPRIS thread starts.
        unsafe {
            std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address);
        }
        Some(Self {
            address,
            child,
            previous_address,
        })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        // SAFETY: see `PrivateBus::start`; the test restores the environment
        // before the process exits.
        unsafe {
            match &self.previous_address {
                Some(address) => std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address),
                None => std::env::remove_var("DBUS_SESSION_BUS_ADDRESS"),
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn snapshot_with_metadata(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
) -> PlayerSnapshot {
    PlayerSnapshot {
        status: PlaybackStatus::Playing,
        source: Some(MediaSource::Uri("https://stream.example/radio".into())),
        title: title.into(),
        duration: 0.0,
        metadata: Some(MediaMetadata {
            title: title.into(),
            artist: artist.map(str::to_string),
            album: album.map(str::to_string),
            has_audio: true,
            ..MediaMetadata::default()
        }),
        ..PlayerSnapshot::default()
    }
}

fn mpris_state(snapshot: &PlayerSnapshot) -> MprisState {
    MprisState::from_snapshot(snapshot, &Playlist::new())
}

/// Returns `None` on timeout/closed stream, `Some(None)` for a
/// `PropertiesChanged` without `Metadata`, and `Some(Some(fields))` for a
/// Metadata change decoded from the signal body.
async fn next_metadata_changed(
    stream: &mut PropertiesChangedStream,
    timeout: Duration,
) -> Option<Option<HashMap<String, OwnedVariant>>> {
    let signal = tokio::time::timeout(timeout, poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)))
        .await
        .ok()??;
    let args = signal.args().ok()?;
    let Some(value) = args.changed_properties().get("Metadata") else {
        return Some(None);
    };
    let owned = OwnedVariant::try_from(value).ok()?;
    let fields = HashMap::<String, OwnedVariant>::try_from(owned).ok()?;
    Some(Some(fields))
}

async fn wait_for_metadata_changed(
    stream: &mut PropertiesChangedStream,
    timeout: Duration,
) -> HashMap<String, OwnedVariant> {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            panic!("timed out waiting for MPRIS Metadata PropertiesChanged");
        }
        match next_metadata_changed(stream, remaining).await {
            Some(Some(fields)) => return fields,
            Some(None) => continue,
            None => panic!("MPRIS PropertiesChanged stream ended before Metadata update"),
        }
    }
}

async fn collect_metadata_changes(
    stream: &mut PropertiesChangedStream,
    duration: Duration,
) -> Vec<HashMap<String, OwnedVariant>> {
    let deadline = Instant::now() + duration;
    let mut changes = Vec::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match next_metadata_changed(stream, remaining).await {
            Some(Some(fields)) => changes.push(fields),
            Some(None) => continue,
            None => break,
        }
    }
    changes
}

fn field_string(fields: &HashMap<String, OwnedVariant>, key: &str) -> Option<String> {
    let value = fields.get(key)?.try_clone().ok()?;
    String::try_from(value).ok()
}

fn field_strings(fields: &HashMap<String, OwnedVariant>, key: &str) -> Vec<String> {
    fields
        .get(key)
        .and_then(|value| value.try_clone().ok())
        .and_then(|value| Vec::<String>::try_from(value).ok())
        .unwrap_or_default()
}

fn field_track_id(fields: &HashMap<String, OwnedVariant>) -> Option<String> {
    let value = fields.get("mpris:trackid")?.try_clone().ok()?;
    let path = OwnedObjectPath::try_from(value).ok()?;
    Some(path.as_str().to_string())
}

#[tokio::test]
async fn mpris_emits_same_uri_metadata_changes_without_redundant_signals() {
    let Some(bus) = PrivateBus::start() else {
        return;
    };
    let (commands_tx, _commands_rx) = crossbeam_channel::unbounded();
    let mut service = MprisService::start(commands_tx).expect("start MPRIS on private bus");

    let connection = ConnectionBuilder::address(bus.address.as_str())
        .build()
        .await
        .expect("connect client to private bus");
    let properties = PropertiesProxy::builder(&connection)
        .destination(SERVICE)
        .path(OBJECT_PATH)
        .build()
        .await
        .expect("create Properties proxy");
    let mut changed = properties
        .receive_properties_changed()
        .await
        .expect("subscribe to PropertiesChanged");

    // Initial metadata arrives as a signal; no client polling is involved.
    let first = snapshot_with_metadata("Song One", Some("Artist One"), Some("Album One"));
    service.update(mpris_state(&first));
    let fields = wait_for_metadata_changed(&mut changed, Duration::from_secs(5)).await;
    assert_eq!(
        field_string(&fields, "xesam:title").as_deref(),
        Some("Song One")
    );
    assert_eq!(
        field_strings(&fields, "xesam:artist"),
        vec!["Artist One".to_string()]
    );
    assert_eq!(
        field_string(&fields, "xesam:album").as_deref(),
        Some("Album One")
    );
    let first_track_id = field_track_id(&fields).expect("trackid in initial metadata");

    // Same URI and title, different artist: clients must receive a Metadata
    // signal while the track identity stays stable.
    let artist_only = snapshot_with_metadata("Song One", Some("Artist Two"), Some("Album One"));
    service.update(mpris_state(&artist_only));
    let fields = wait_for_metadata_changed(&mut changed, Duration::from_secs(5)).await;
    assert_eq!(
        field_string(&fields, "xesam:title").as_deref(),
        Some("Song One")
    );
    assert_eq!(
        field_strings(&fields, "xesam:artist"),
        vec!["Artist Two".to_string()]
    );
    assert_eq!(
        field_track_id(&fields).as_deref(),
        Some(first_track_id.as_str())
    );

    // Same URI with a new stream title: metadata and track identity update.
    let title_changed = snapshot_with_metadata("Song Two", Some("Artist Two"), Some("Album One"));
    service.update(mpris_state(&title_changed));
    let fields = wait_for_metadata_changed(&mut changed, Duration::from_secs(5)).await;
    assert_eq!(
        field_string(&fields, "xesam:title").as_deref(),
        Some("Song Two")
    );
    assert_eq!(
        field_strings(&fields, "xesam:artist"),
        vec!["Artist Two".to_string()]
    );
    let second_track_id = field_track_id(&fields).expect("trackid in updated metadata");
    assert_ne!(first_track_id, second_track_id);

    // Re-emitting the identical state must not produce redundant Metadata
    // signals, even from a periodic-style refresh.
    service.update(mpris_state(&title_changed));
    let duplicate_changes =
        collect_metadata_changes(&mut changed, Duration::from_millis(350)).await;
    assert!(
        duplicate_changes.is_empty(),
        "duplicate state emitted Metadata PropertiesChanged: {duplicate_changes:?}"
    );

    // Clearing tags emits a Metadata signal with the stale keys removed.
    let cleared = snapshot_with_metadata("Song Two", None, None);
    service.update(mpris_state(&cleared));
    let fields = wait_for_metadata_changed(&mut changed, Duration::from_secs(5)).await;
    assert_eq!(
        field_string(&fields, "xesam:title").as_deref(),
        Some("Song Two")
    );
    assert!(field_strings(&fields, "xesam:artist").is_empty());
    assert_eq!(field_string(&fields, "xesam:album"), None);
    assert_eq!(
        field_track_id(&fields).as_deref(),
        Some(second_track_id.as_str())
    );

    // Property getter agrees with the signaled values on a fresh connection.
    let metadata = properties
        .get(
            InterfaceName::try_from(PLAYER_INTERFACE).unwrap(),
            "Metadata",
        )
        .await
        .expect("get Metadata property");
    let metadata =
        HashMap::<String, OwnedVariant>::try_from(metadata).expect("decode Metadata property");
    assert_eq!(
        field_string(&metadata, "xesam:title").as_deref(),
        Some("Song Two")
    );
    assert!(field_strings(&metadata, "xesam:artist").is_empty());

    service.shutdown();
    drop(bus);
}
