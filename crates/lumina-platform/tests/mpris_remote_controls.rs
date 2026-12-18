//! Isolated-bus integration coverage for MPRIS2 remote control and state
//! publication.
//!
//! The test starts a private `dbus-daemon --session` instance and points the
//! in-process MPRIS service at it through `DBUS_SESSION_BUS_ADDRESS`, so it
//! never touches a user or CI session bus.

#![cfg(all(target_os = "linux", not(target_env = "ohos")))]

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use lumina_core::{
    MediaMetadata, MediaSource, PlaybackStatus, PlayerSnapshot, Playlist, PlaylistItem, RepeatMode,
};
use lumina_platform::mpris::{MprisService, MprisState};
use lumina_platform::{PlatformCommand, snapshot_track_identity};
use mpris_server::zbus::connection::Builder as ConnectionBuilder;
use mpris_server::zbus::{OwnedObjectPath, OwnedVariant, Proxy, Type};

const SERVICE: &str = "org.mpris.MediaPlayer2.lumina_player";
const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const ROOT_INTERFACE: &str = "org.mpris.MediaPlayer2";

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
                eprintln!("skipping MPRIS remote controls test: dbus-daemon is not installed");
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

fn playing_snapshot() -> PlayerSnapshot {
    PlayerSnapshot {
        status: PlaybackStatus::Playing,
        source: Some(MediaSource::Uri("https://example.com/movie.mkv".into())),
        title: "Movie".into(),
        position: 42.5,
        duration: 120.0,
        volume: 80.0,
        speed: 1.25,
        repeat_mode: RepeatMode::RepeatOne,
        metadata: Some(MediaMetadata {
            title: "Movie".into(),
            artist: Some("Artist One".into()),
            album: Some("Album One".into()),
            has_audio: true,
            ..MediaMetadata::default()
        }),
        ..PlayerSnapshot::default()
    }
}

fn playlist() -> Playlist {
    let mut playlist = Playlist::new();
    playlist.push(PlaylistItem::with_title(
        MediaSource::Uri("https://example.com/one".into()),
        "One",
    ));
    playlist.push(PlaylistItem::with_title(
        MediaSource::Uri("https://example.com/two".into()),
        "Two",
    ));
    playlist.push(PlaylistItem::with_title(
        MediaSource::Uri("https://example.com/three".into()),
        "Three",
    ));
    playlist.select(1);
    playlist
}

async fn call_no_args(player: &Proxy<'_>, method: &str) {
    let _: () = player
        .call(method, &())
        .await
        .unwrap_or_else(|err| panic!("{method} failed: {err}"));
}

async fn wait_for_property<T>(player: &Proxy<'_>, name: &str, expected: T) -> T
where
    T: serde::de::DeserializeOwned + Type + PartialEq + std::fmt::Debug,
{
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(value) = player.get_property::<T>(name).await
            && value == expected
        {
            return value;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for MPRIS property {name} = {expected:?}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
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

fn field_track_id(fields: &HashMap<String, OwnedVariant>) -> Option<OwnedObjectPath> {
    let value = fields.get("mpris:trackid")?.try_clone().ok()?;
    OwnedObjectPath::try_from(value).ok()
}

#[tokio::test]
async fn mpris_remote_controls_and_state_publication_acceptance() {
    let Some(bus) = PrivateBus::start() else {
        return;
    };
    let (commands_tx, commands_rx) = crossbeam_channel::unbounded();
    let mut service = MprisService::start(commands_tx).expect("start MPRIS on private bus");

    let connection = ConnectionBuilder::address(bus.address.as_str())
        .build()
        .await
        .expect("connect client to private bus");
    let player = Proxy::new(&connection, SERVICE, OBJECT_PATH, PLAYER_INTERFACE)
        .await
        .expect("create MPRIS player proxy");
    let root = Proxy::new(&connection, SERVICE, OBJECT_PATH, ROOT_INTERFACE)
        .await
        .expect("create MPRIS root proxy");

    // Root interface commands.
    let _: () = root.call("Raise", &()).await.expect("Raise");
    assert_eq!(
        commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PlatformCommand::Raise
    );
    let _: () = root.call("Quit", &()).await.expect("Quit");
    assert_eq!(
        commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PlatformCommand::Quit
    );

    // Player transport commands route to the UI command channel.
    for (method, expected) in [
        ("Play", PlatformCommand::Play),
        ("Pause", PlatformCommand::Pause),
        ("PlayPause", PlatformCommand::TogglePlayPause),
        ("Stop", PlatformCommand::Stop),
        ("Next", PlatformCommand::Next),
        ("Previous", PlatformCommand::Previous),
    ] {
        call_no_args(&player, method).await;
        assert_eq!(
            commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            expected,
            "{method} should map to {expected:?}"
        );
    }

    let _: () = player.call("Seek", &(12_500_000i64,)).await.expect("Seek");
    assert_eq!(
        commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PlatformCommand::SeekRelativeMicros(12_500_000)
    );

    let _: () = player
        .call("OpenUri", &("https://example.com/next.mkv".to_string(),))
        .await
        .expect("OpenUri");
    assert_eq!(
        commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PlatformCommand::OpenUri("https://example.com/next.mkv".into())
    );

    // Publish playback state and verify the exposed MPRIS properties.
    let snapshot = playing_snapshot();
    let playlist = playlist();
    let state = MprisState::from_snapshot(&snapshot, &playlist);
    service.update(state.clone());

    wait_for_property::<String>(&player, "PlaybackStatus", "Playing".into()).await;
    wait_for_property::<f64>(&player, "Volume", 0.8).await;
    wait_for_property::<f64>(&player, "Rate", 1.25).await;
    wait_for_property::<String>(&player, "LoopStatus", "Track".into()).await;
    wait_for_property::<bool>(&player, "CanGoNext", true).await;
    wait_for_property::<bool>(&player, "CanGoPrevious", true).await;
    assert!(
        !player
            .get_property::<bool>("Shuffle")
            .await
            .expect("Shuffle property"),
        "RepeatOne maps to Shuffle = false"
    );

    let metadata = player
        .get_property::<HashMap<String, OwnedVariant>>("Metadata")
        .await
        .expect("Metadata property");
    assert_eq!(
        field_string(&metadata, "xesam:title").as_deref(),
        Some("Movie")
    );
    assert_eq!(
        field_strings(&metadata, "xesam:artist"),
        vec!["Artist One".to_string()]
    );
    assert_eq!(
        field_string(&metadata, "xesam:album").as_deref(),
        Some("Album One")
    );
    let track_path = field_track_id(&metadata).expect("mpris:trackid in metadata");
    let expected_track_id = lumina_platform::mpris::track_id_for(&state);
    assert_eq!(track_path.as_str(), expected_track_id.as_str());

    // Property setters route remote changes back into UI commands.
    player
        .set_property("Volume", 0.5_f64)
        .await
        .expect("Set Volume");
    match commands_rx.recv_timeout(Duration::from_secs(2)).unwrap() {
        PlatformCommand::SetVolumePercent(volume) => {
            assert!((volume - 50.0).abs() < 1e-9, "unexpected volume {volume}");
        }
        other => panic!("unexpected command for Volume set: {other:?}"),
    }
    player
        .set_property("Rate", 1.5_f64)
        .await
        .expect("Set Rate");
    assert_eq!(
        commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PlatformCommand::SetRate(1.5)
    );
    player
        .set_property("LoopStatus", "Playlist")
        .await
        .expect("Set LoopStatus");
    assert_eq!(
        commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PlatformCommand::SetLoopStatus(lumina_platform::LoopStatus::Playlist)
    );
    player
        .set_property("Shuffle", true)
        .await
        .expect("Set Shuffle");
    assert_eq!(
        commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PlatformCommand::SetShuffle(true)
    );

    // SetPosition requires the active track id and converts to track-relative
    // microseconds.
    let _: () = player
        .call("SetPosition", &(track_path.clone(), 12_500_000i64))
        .await
        .expect("SetPosition");
    assert_eq!(
        commands_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        PlatformCommand::SetPositionForTrackMicros {
            track_id: snapshot_track_identity(&snapshot),
            position_micros: 12_500_000,
        }
    );
    let stale_path = OwnedObjectPath::try_from("/io/github/lumina_player/track/t0000000000000000")
        .expect("valid stale track path");
    let _: () = player
        .call("SetPosition", &(stale_path, 12_500_000i64))
        .await
        .expect("stale SetPosition is ignored without D-Bus error");
    assert!(
        commands_rx
            .recv_timeout(Duration::from_millis(150))
            .is_err(),
        "SetPosition for a stale track must not emit a command"
    );

    // A paused, muted, shuffle update reflects the MPRIS mappings.
    let mut second = playing_snapshot();
    second.status = PlaybackStatus::Paused;
    second.muted = true;
    second.speed = 2.0;
    second.repeat_mode = RepeatMode::Shuffle;
    let second_state = MprisState::from_snapshot(&second, &playlist);
    service.update(second_state);
    wait_for_property::<String>(&player, "PlaybackStatus", "Paused".into()).await;
    wait_for_property::<f64>(&player, "Volume", 0.0).await;
    wait_for_property::<f64>(&player, "Rate", 2.0).await;
    wait_for_property::<String>(&player, "LoopStatus", "None".into()).await;
    wait_for_property::<bool>(&player, "Shuffle", true).await;

    service.shutdown();
    drop(bus);
}
