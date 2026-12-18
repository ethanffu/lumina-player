//! Lightweight Linux StatusNotifierItem system tray service over `zbus`.
//!
//! Exposes a `org.kde.StatusNotifierItem` object at `/StatusNotifierItem` and
//! a minimal `com.canonical.dbusmenu` at `/MenuBar` with dynamic Show/Hide,
//! Play/Pause, Next, Previous and Quit actions. When no
//! `org.kde.StatusNotifierWatcher` is present the service starts normally and
//! simply registers nothing (graceful no-op).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::Sender;
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use zbus::{OwnedObjectPath, OwnedVariant};

use crate::{PlatformCommand, TrayLabels};

const DBUS_METHOD_TIMEOUT: Duration = Duration::from_millis(500);
const DBUS_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const SHUTDOWN_WAIT_TIMEOUT: Duration = Duration::from_millis(500);

/// Track metadata mirrored to the StatusNotifierItem tooltip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TrayDisplayMetadata {
    title: String,
    artist: Option<String>,
    album: Option<String>,
}

impl TrayDisplayMetadata {
    pub(crate) fn from_parts(title: &str, artist: Option<&str>, album: Option<&str>) -> Self {
        let clean = |value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let title = title.trim();
        Self {
            title: if title.is_empty() {
                String::new()
            } else {
                title.to_string()
            },
            artist: clean(artist),
            album: clean(album),
        }
    }

    pub(crate) fn title(&self) -> String {
        if self.title.is_empty() {
            "Lumina Player".to_string()
        } else {
            self.title.clone()
        }
    }

    pub(crate) fn description(&self) -> String {
        let mut parts = Vec::new();
        if let Some(artist) = &self.artist {
            parts.push(artist.as_str());
        }
        if let Some(album) = &self.album {
            parts.push(album.as_str());
        }
        if parts.is_empty() {
            "Media player".to_string()
        } else {
            parts.join(" · ")
        }
    }

    /// Resolve the StatusNotifierItem tooltip title/description using the
    /// localized fallback labels when the stream has no title or tags.
    pub(crate) fn tooltip_fields(&self, labels: &TrayLabels) -> (String, String) {
        let title = if self.title.is_empty() {
            labels.tooltip_title.clone()
        } else {
            self.title()
        };
        let description = if self.artist.is_none() && self.album.is_none() {
            labels.tooltip_description.clone()
        } else {
            self.description()
        };
        (title, description)
    }
}

/// Object path of the StatusNotifierItem interface.
pub const ITEM_PATH: &str = "/StatusNotifierItem";
/// Object path of the DBusMenu interface.
pub const MENU_PATH: &str = "/MenuBar";
/// Well-known watch service for tray watchers (KDE, GNOME extension, sway).
pub const WATCHER_SERVICE: &str = "org.kde.StatusNotifierWatcher";
/// Object path of the StatusNotifierWatcher.
pub const WATCHER_PATH: &str = "/StatusNotifierWatcher";
/// Initial menu revision reported before any layout change.
pub const MENU_REVISION: u32 = 1;
/// Stable StatusNotifierItem title; the current track is carried in the
/// tooltip instead so title changes never require a `NewTitle` signal.
pub const APP_TITLE: &str = "Lumina Player";

/// Menu action identifiers.
pub const MENU_ID_SHOW_HIDE: i32 = 1;
pub const MENU_ID_PLAY_PAUSE: i32 = 2;
pub const MENU_ID_NEXT: i32 = 3;
pub const MENU_ID_PREVIOUS: i32 = 4;
pub const MENU_ID_QUIT: i32 = 5;

/// Actions offered by the system tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowHide,
    PlayPause,
    Next,
    Previous,
    Quit,
}

impl TrayAction {
    /// Default English label shown in the tray menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::ShowHide => "Show / Hide",
            Self::PlayPause => "Play / Pause",
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::Quit => "Quit",
        }
    }

    /// Platform command routed to the UI when this action is activated.
    pub fn command(self) -> PlatformCommand {
        match self {
            Self::ShowHide => PlatformCommand::ToggleWindow,
            Self::PlayPause => PlatformCommand::TogglePlayPause,
            Self::Next => PlatformCommand::Next,
            Self::Previous => PlatformCommand::Previous,
            Self::Quit => PlatformCommand::Quit,
        }
    }
}

/// One tray menu entry (id, action).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayMenuEntry {
    pub id: i32,
    pub action: TrayAction,
}

impl TrayMenuEntry {
    pub fn label(self) -> &'static str {
        self.action.label()
    }

    /// Label for the current tray state and active locale.
    pub fn localized_label(self, state: &TrayState) -> &str {
        state.action_label(self.action)
    }
}

/// Dynamic tray state pushed from the UI (labels, playback, visibility and
/// tooltip). Cheap to compare so D-Bus is only signalled when something changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    /// Whether the main window is currently visible.
    pub visible: bool,
    /// Whether playback is currently playing.
    pub playing: bool,
    pub tooltip_title: String,
    pub tooltip_description: String,
    pub labels: TrayLabels,
}

impl Default for TrayState {
    fn default() -> Self {
        let labels = TrayLabels::default();
        Self {
            visible: true,
            playing: false,
            tooltip_title: labels.tooltip_title.clone(),
            tooltip_description: labels.tooltip_description.clone(),
            labels,
        }
    }
}

impl TrayState {
    /// Resolve the label for a tray action given playback/visibility state.
    pub fn action_label(&self, action: TrayAction) -> &str {
        match action {
            TrayAction::ShowHide => {
                if self.visible {
                    &self.labels.hide
                } else {
                    &self.labels.show
                }
            }
            TrayAction::PlayPause => {
                if self.playing {
                    &self.labels.pause
                } else {
                    &self.labels.play
                }
            }
            TrayAction::Next => &self.labels.next,
            TrayAction::Previous => &self.labels.previous,
            TrayAction::Quit => &self.labels.quit,
        }
    }
}

/// Format the tray tooltip as `Title — Artist`, falling back to the title
/// alone when no artist is available.
pub fn tray_tooltip_text(title: &str, artist: &str) -> String {
    let title = title.trim();
    let artist = artist.trim();
    if artist.is_empty() {
        title.to_string()
    } else if title.is_empty() {
        artist.to_string()
    } else {
        format!("{title} — {artist}")
    }
}

/// Payload emitted with `com.canonical.dbusmenu.LayoutUpdated`.
pub fn layout_updated_args(revision: u32) -> (u32, i32) {
    (revision, 0)
}

/// Signals to emit after a tray state transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct TraySignals {
    layout_updated: bool,
    new_tooltip: bool,
}

fn tray_signals_for_change(previous: &TrayState, next: &TrayState) -> TraySignals {
    TraySignals {
        layout_updated: previous.visible != next.visible
            || previous.playing != next.playing
            || previous.labels != next.labels,
        new_tooltip: previous.tooltip_title != next.tooltip_title
            || previous.tooltip_description != next.tooltip_description,
    }
}

/// Apply a state update, advancing the layout revision when the menu changes.
/// Holding the state mutex while publishing the revision keeps `GetLayout`
/// observations consistent with emitted `LayoutUpdated` signals.
fn update_tray_state(
    state: &Mutex<TrayState>,
    revision: &AtomicU32,
    next_state: TrayState,
) -> Option<(TraySignals, u32)> {
    let mut guard = state.lock();
    if *guard == next_state {
        return None;
    }
    let previous = std::mem::replace(&mut *guard, next_state);
    let signals = tray_signals_for_change(&previous, &guard);
    let revision = if signals.layout_updated {
        revision.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    } else {
        revision.load(Ordering::Acquire)
    };
    Some((signals, revision))
}

/// Ordered tray menu entries.
pub fn tray_menu_entries() -> Vec<TrayMenuEntry> {
    vec![
        TrayMenuEntry {
            id: MENU_ID_SHOW_HIDE,
            action: TrayAction::ShowHide,
        },
        TrayMenuEntry {
            id: MENU_ID_PLAY_PAUSE,
            action: TrayAction::PlayPause,
        },
        TrayMenuEntry {
            id: MENU_ID_NEXT,
            action: TrayAction::Next,
        },
        TrayMenuEntry {
            id: MENU_ID_PREVIOUS,
            action: TrayAction::Previous,
        },
        TrayMenuEntry {
            id: MENU_ID_QUIT,
            action: TrayAction::Quit,
        },
    ]
}

/// Map a DBusMenu item id back to its tray action.
pub fn tray_action_for_id(id: i32) -> Option<TrayAction> {
    tray_menu_entries()
        .into_iter()
        .find(|entry| entry.id == id)
        .map(|entry| entry.action)
}

/// Stable D-Bus bus name for this process's StatusNotifierItem.
pub fn tray_bus_name(pid: u32) -> String {
    format!("org.kde.StatusNotifierItem-{pid}-1")
}

fn string_variant(value: impl Into<String>) -> OwnedVariant {
    OwnedVariant::try_from(zbus::Variant::from(value.into())).expect("string variant")
}

fn struct_variant(value: MenuLayout) -> OwnedVariant {
    OwnedVariant::try_from(zbus::Variant::from(value)).expect("menu layout variant")
}

/// Build the D-Bus menu properties map for one item.
pub fn menu_item_properties(label: &str, enabled: bool) -> HashMap<String, OwnedVariant> {
    let mut properties = HashMap::new();
    properties.insert("label".to_string(), string_variant(label));
    properties.insert("enabled".to_string(), OwnedVariant::from(enabled));
    properties.insert("visible".to_string(), OwnedVariant::from(true));
    properties.insert("type".to_string(), string_variant("standard"));
    properties
}

type MenuProperties = HashMap<String, OwnedVariant>;
type MenuChildren = Vec<OwnedVariant>;
type MenuLayout = (i32, MenuProperties, MenuChildren);
type TrayPixmap = (i32, i32, Vec<u8>);
type TrayToolTip = (String, Vec<TrayPixmap>, String, String);

fn tray_icon_pixmaps() -> Vec<TrayPixmap> {
    static ICONS: std::sync::OnceLock<Vec<TrayPixmap>> = std::sync::OnceLock::new();
    ICONS
        .get_or_init(|| {
            [
                include_bytes!("../../../assets/icons/lumina-player-tray-32.png").as_slice(),
                include_bytes!("../../../assets/icons/lumina-player-tray-64.png").as_slice(),
            ]
            .into_iter()
            .filter_map(|png| {
                let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
                    .ok()?
                    .into_rgba8();
                let (width, height) = image.dimensions();
                let mut bytes = image.into_raw();
                // StatusNotifierItem pixmaps use ARGB32 in network byte order.
                for pixel in bytes.as_chunks_mut::<4>().0 {
                    pixel.rotate_right(1);
                }
                Some((width as i32, height as i32, bytes))
            })
            .collect()
        })
        .clone()
}

fn root_layout(state: &TrayState) -> MenuLayout {
    let mut properties = HashMap::new();
    properties.insert("children-display".to_string(), string_variant("submenu"));
    let children = tray_menu_entries()
        .into_iter()
        .map(|entry| struct_variant(item_layout(entry, state)))
        .collect();
    (0, properties, children)
}

fn item_layout(entry: TrayMenuEntry, state: &TrayState) -> MenuLayout {
    (
        entry.id,
        menu_item_properties(entry.localized_label(state), true),
        Vec::new(),
    )
}

fn layout_for(id: i32, recursion_depth: i32, state: &TrayState) -> MenuLayout {
    if id == 0 {
        let mut layout = root_layout(state);
        if recursion_depth == 0 {
            layout.2.clear();
        }
        layout
    } else {
        tray_action_for_id(id)
            .map(|action| item_layout(TrayMenuEntry { id, action }, state))
            .unwrap_or_else(|| (id, HashMap::new(), Vec::new()))
    }
}

fn properties_for(id: i32, state: &TrayState) -> HashMap<String, OwnedVariant> {
    if id == 0 {
        let mut properties = HashMap::new();
        properties.insert("children-display".to_string(), string_variant("submenu"));
        properties
    } else {
        tray_action_for_id(id)
            .map(|action| {
                menu_item_properties(TrayMenuEntry { id, action }.localized_label(state), true)
            })
            .unwrap_or_default()
    }
}

struct TrayMenu {
    commands: Sender<PlatformCommand>,
    state: Arc<Mutex<TrayState>>,
    revision: Arc<AtomicU32>,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl TrayMenu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> (u32, MenuLayout) {
        let state = self.state.lock();
        let revision = self.revision.load(Ordering::Acquire);
        (revision, layout_for(parent_id, recursion_depth, &state))
    }

    /// `com.canonical.dbusmenu` requires `a(ia{sv})` (an array of id/property
    /// structs), not a dictionary keyed by id.
    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        _property_names: Vec<String>,
    ) -> Vec<(i32, MenuProperties)> {
        let ids = if ids.is_empty() {
            tray_menu_entries()
                .into_iter()
                .map(|entry| entry.id)
                .collect()
        } else {
            ids
        };
        let state = self.state.lock();
        ids.into_iter()
            .map(|id| (id, properties_for(id, &state)))
            .collect()
    }

    fn get_property(&self, id: i32, property: String) -> zbus::fdo::Result<OwnedVariant> {
        let state = self.state.lock();
        properties_for(id, &state)
            .remove(&property)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("unknown property {property}")))
    }

    fn event(&self, id: i32, event_id: String, _data: OwnedVariant, _timestamp: u32) {
        if event_id == "clicked"
            && let Some(action) = tray_action_for_id(id)
        {
            let _ = self.commands.send(action.command());
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedVariant, u32)>) -> Vec<i32> {
        let mut errors = Vec::new();
        for (id, event_id, _data, _timestamp) in events {
            if event_id == "clicked" {
                match tray_action_for_id(id) {
                    Some(action) => {
                        let _ = self.commands.send(action.command());
                    }
                    None => errors.push(id),
                }
            }
        }
        errors
    }

    fn about_to_show(&self, _id: i32) -> bool {
        true
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }
}

struct StatusNotifierItem {
    commands: Sender<PlatformCommand>,
    menu_path: OwnedObjectPath,
    state: Arc<Mutex<TrayState>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierItem {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "io.github.ethanffu.LuminaPlayer"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        APP_TITLE
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        // Use the embedded icon even when the host cannot find a theme asset.
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<TrayPixmap> {
        tray_icon_pixmaps()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn tool_tip(&self) -> TrayToolTip {
        let state = self.state.lock();
        (
            String::new(),
            Vec::new(),
            state.tooltip_title.clone(),
            state.tooltip_description.clone(),
        )
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        self.menu_path.clone()
    }

    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.commands.send(PlatformCommand::ToggleWindow);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        let _ = self.commands.send(PlatformCommand::TogglePlayPause);
    }

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, delta: i32, orientation: &str) {
        if orientation.eq_ignore_ascii_case("vertical") && delta != 0 {
            let command = if delta > 0 {
                crate::PlatformCommand::Next
            } else {
                crate::PlatformCommand::Previous
            };
            let _ = self.commands.send(command);
        }
    }
}

#[zbus::proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
trait StatusNotifierWatcher {
    fn register_status_notifier_item(&self, service: &str) -> zbus::Result<()>;
    fn register_status_notifier_host(&self, service: &str) -> zbus::Result<()>;
}

/// Tracks whether the tray item has been successfully registered with a live
/// StatusNotifierWatcher. The atomic flag is only true after registration
/// succeeds, so close-to-tray hiding is gated on a tray that can restore the
/// window. Dropping the lifecycle (shutdown or any error path) resets it.
struct WatcherLifecycle {
    active_flag: Arc<AtomicBool>,
}

impl WatcherLifecycle {
    fn new(active_flag: Arc<AtomicBool>) -> Self {
        active_flag.store(false, Ordering::Release);
        Self { active_flag }
    }

    fn set_registration(&mut self, succeeded: bool) {
        self.active_flag.store(succeeded, Ordering::Release);
    }

    /// Reset on a watcher owner transition; returns true when a new watcher
    /// appeared or replaced the previous one and must be re-registered.
    fn owner_changed(&mut self, new_owner_present: bool) -> bool {
        self.set_registration(false);
        new_owner_present
    }

    fn reset(&mut self) {
        self.set_registration(false);
    }

    #[cfg(test)]
    fn is_active(&self) -> bool {
        self.active_flag.load(Ordering::Acquire)
    }
}

impl Drop for WatcherLifecycle {
    fn drop(&mut self) {
        self.reset();
    }
}

/// Handle to the background tray service. Never fails: missing D-Bus or
/// missing StatusNotifierWatcher simply disables tray registration.
pub struct TrayService {
    shutdown: Mutex<Option<oneshot::Sender<()>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    done_rx: Mutex<Option<Receiver<()>>>,
    state_tx: Mutex<Option<UnboundedSender<TrayState>>>,
    watcher_active: Arc<AtomicBool>,
}

impl TrayService {
    /// Start the tray service thread with default labels/state.
    pub fn start(commands: Sender<PlatformCommand>) -> Self {
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let (state_tx, state_rx) = unbounded_channel::<TrayState>();
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let initial_state = TrayState::default();
        let watcher_active = Arc::new(AtomicBool::new(false));
        let watcher_flag = watcher_active.clone();
        let thread = thread::Builder::new()
            .name("lumina-tray".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(err) => {
                        tracing::debug!(%err, "tray runtime unavailable");
                        let _ = done_tx.send(());
                        return;
                    }
                };
                runtime.block_on(async move {
                    if let Err(err) =
                        run_service(commands, initial_state, state_rx, shutdown_rx, watcher_flag)
                            .await
                    {
                        tracing::debug!(%err, "system tray unavailable");
                    }
                });
                let _ = done_tx.send(());
            })
            .ok();
        Self {
            shutdown: Mutex::new(Some(shutdown_tx)),
            thread: Mutex::new(thread),
            done_rx: Mutex::new(Some(done_rx)),
            state_tx: Mutex::new(Some(state_tx)),
            watcher_active,
        }
    }

    /// Push new dynamic tray state (non-blocking; D-Bus runs on the tray thread).
    pub fn update(&self, state: TrayState) {
        if let Some(tx) = self.state_tx.lock().as_ref() {
            let _ = tx.send(state);
        }
    }

    /// True when the tray item is successfully registered with a live
    /// `org.kde.StatusNotifierWatcher`. Reads an atomic flag updated by the
    /// tray worker; never blocks on D-Bus.
    pub fn is_watcher_active(&self) -> bool {
        self.watcher_active.load(Ordering::Acquire)
    }

    /// Stop the tray worker and release its bus name. Waits only briefly for
    /// the worker and detaches it if a stuck D-Bus operation outlives the
    /// deadline so UI shutdown never hangs.
    pub fn shutdown(&mut self) {
        self.state_tx.lock().take();
        if let Some(tx) = self.shutdown.lock().take() {
            let _ = tx.send(());
        }
        let thread = self.thread.lock().take();
        let done_rx = self.done_rx.lock().take();
        if let Some(thread) = thread {
            let finished = match done_rx {
                Some(rx) => !matches!(
                    rx.recv_timeout(SHUTDOWN_WAIT_TIMEOUT),
                    Err(RecvTimeoutError::Timeout)
                ),
                None => false,
            };
            if finished {
                let _ = thread.join();
            } else {
                tracing::warn!(
                    timeout_ms = SHUTDOWN_WAIT_TIMEOUT.as_millis(),
                    "system tray worker did not stop before timeout; detaching"
                );
            }
        }
        self.watcher_active.store(false, Ordering::Release);
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn run_service(
    commands: Sender<PlatformCommand>,
    initial_state: TrayState,
    mut state_rx: UnboundedReceiver<TrayState>,
    mut shutdown_rx: oneshot::Receiver<()>,
    watcher_active: Arc<AtomicBool>,
) -> zbus::Result<()> {
    let mut watcher_lifecycle = WatcherLifecycle::new(watcher_active);
    let menu_path = OwnedObjectPath::try_from(MENU_PATH).expect("valid menu path");
    let state = Arc::new(Mutex::new(initial_state));
    let revision = Arc::new(AtomicU32::new(MENU_REVISION));
    let item = StatusNotifierItem {
        commands: commands.clone(),
        menu_path,
        state: state.clone(),
    };
    let menu = TrayMenu {
        commands,
        state: state.clone(),
        revision: revision.clone(),
    };
    let service_name = tray_bus_name(std::process::id());
    let connection = tokio::time::timeout(
        DBUS_CONNECT_TIMEOUT,
        zbus::connection::Builder::session()
            .name(service_name.clone())
            .serve_at(ITEM_PATH, item)
            .serve_at(MENU_PATH, menu)
            .method_timeout(DBUS_METHOD_TIMEOUT)
            .build(),
    )
    .await
    .map_err(|_| zbus::Error::Failure("system tray D-Bus connection timed out".into()))??;
    let dbus = zbus::fdo::DBusProxy::new(&connection).await?;
    // Subscribe before querying so a watcher replacement between the query
    // and the signal stream cannot be missed.
    let mut owner_changes = Box::pin(
        dbus.receive_name_owner_changed_with_args(&[(0, WATCHER_SERVICE)])
            .await?,
    );
    let watcher_name =
        zbus::names::BusName::try_from(WATCHER_SERVICE).expect("static watcher bus name");
    let has_watcher = dbus.name_has_owner(watcher_name).await.unwrap_or(false);
    if has_watcher {
        let registered = register_with_watcher(&connection, &service_name).await;
        watcher_lifecycle.set_registration(registered);
    } else {
        watcher_lifecycle.reset();
    }

    // Re-register whenever the StatusNotifierWatcher appears, restarts or is
    // replaced by a new owner.
    loop {
        tokio::select! {
            _ = &mut shutdown_rx => break,
            next_state = state_rx.recv() => match next_state {
                Some(next_state) => {
                    if let Some((signals, revision)) =
                        update_tray_state(&state, &revision, next_state)
                    {
                        if signals.layout_updated {
                            let _ = tokio::time::timeout(
                                DBUS_METHOD_TIMEOUT,
                                connection.emit_signal(
                                    None::<()>,
                                    MENU_PATH,
                                    "com.canonical.dbusmenu",
                                    "LayoutUpdated",
                                    &layout_updated_args(revision),
                                ),
                            )
                            .await;
                        }
                        if signals.new_tooltip {
                            let _ = tokio::time::timeout(
                                DBUS_METHOD_TIMEOUT,
                                connection.emit_signal(
                                    None::<()>,
                                    ITEM_PATH,
                                    "org.kde.StatusNotifierItem",
                                    "NewToolTip",
                                    &(),
                                ),
                            )
                            .await;
                        }
                    }
                }
                None => break,
            },
            signal = next_signal(owner_changes.as_mut()) => match signal {
                Some(signal) => {
                    let watcher_event = signal
                        .args()
                        .ok()
                        .filter(|args| args.name() == WATCHER_SERVICE);
                    if let Some(args) = watcher_event {
                        let present = args.new_owner().is_some();
                        if watcher_lifecycle.owner_changed(present) {
                            tracing::debug!(
                                %service_name,
                                "StatusNotifierWatcher owner changed; re-registering tray item"
                            );
                            let registered =
                                register_with_watcher(&connection, &service_name).await;
                            watcher_lifecycle.set_registration(registered);
                        }
                    }
                }
                None => break,
            }
        }
    }
    Ok(())
}

async fn register_with_watcher(connection: &zbus::Connection, service_name: &str) -> bool {
    match StatusNotifierWatcherProxy::builder(connection)
        .build()
        .await
    {
        Ok(watcher) => match watcher.register_status_notifier_item(service_name).await {
            Ok(()) => {
                tracing::debug!(%service_name, "registered system tray item");
                true
            }
            Err(err) => {
                tracing::debug!(
                    %err,
                    "StatusNotifierWatcher unavailable; tray item remains inactive"
                );
                false
            }
        },
        Err(err) => {
            tracing::debug!(%err, "StatusNotifierWatcher proxy unavailable");
            false
        }
    }
}

async fn next_signal<S>(mut stream: std::pin::Pin<&mut S>) -> Option<S::Item>
where
    S: zbus::export::futures_core::Stream,
{
    std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tray_icons_supply_big_endian_argb_pixels() {
        let pixmaps = tray_icon_pixmaps();
        assert_eq!(pixmaps.len(), 2);
        for ((width, height, bytes), expected) in pixmaps.iter().zip([32, 64]) {
            assert_eq!((*width, *height), (expected, expected));
            assert_eq!(bytes.len(), (4 * expected * expected) as usize);
            assert_eq!(bytes[bytes.len() - 4], 0, "transparent corner");
            let center = (4 * (expected * (expected / 2) + expected / 2)) as usize;
            assert_eq!(&bytes[center..center + 4], &[255, 255, 255, 255]);
            assert!(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] == 255 && p[1] != p[3])
            );
        }
    }

    #[test]
    fn tray_menu_payload_formatting_and_commands() {
        let entries = tray_menu_entries();
        assert_eq!(entries.len(), 5);
        assert_eq!(
            entries.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
        let state = TrayState::default();
        assert_eq!(entries[0].localized_label(&state), "Hide");
        assert_eq!(entries[1].localized_label(&state), "Play");
        for entry in &entries {
            assert_eq!(tray_action_for_id(entry.id), Some(entry.action));
            assert!(!entry.localized_label(&state).trim().is_empty());
        }
        assert_eq!(tray_action_for_id(999), None);
        assert_eq!(
            TrayAction::ShowHide.command(),
            PlatformCommand::ToggleWindow
        );
        assert_eq!(
            TrayAction::PlayPause.command(),
            PlatformCommand::TogglePlayPause
        );
        assert_eq!(TrayAction::Next.command(), PlatformCommand::Next);
        assert_eq!(TrayAction::Previous.command(), PlatformCommand::Previous);
        assert_eq!(TrayAction::Quit.command(), PlatformCommand::Quit);
    }

    #[test]
    fn bus_name_and_menu_layout_are_stable() {
        assert_eq!(tray_bus_name(42), "org.kde.StatusNotifierItem-42-1");
        let properties = menu_item_properties("Play / Pause", true);
        assert!(properties.contains_key("label"));
        assert!(properties.contains_key("enabled"));
        assert!(properties.contains_key("visible"));
        assert!(properties.contains_key("type"));
        let (revision, layout) = {
            let (tx, _rx) = crossbeam_channel::unbounded();
            let menu = TrayMenu {
                commands: tx,
                state: Arc::new(Mutex::new(TrayState::default())),
                revision: Arc::new(AtomicU32::new(MENU_REVISION)),
            };
            menu.get_layout(0, -1, Vec::new())
        };
        assert_eq!(revision, MENU_REVISION);
        assert_eq!(layout.0, 0);
        assert_eq!(layout.2.len(), 5);
        let leaf = layout_for(MENU_ID_QUIT, -1, &TrayState::default());
        assert_eq!(leaf.0, MENU_ID_QUIT);
        assert_eq!(leaf.1.get("label"), Some(&string_variant("Quit")));
    }

    #[test]
    fn group_properties_signature_matches_dbusmenu_spec() {
        type GroupProperties = Vec<(i32, MenuProperties)>;
        assert_eq!(
            <GroupProperties as zbus::zvariant::Type>::SIGNATURE,
            "a(ia{sv})"
        );
        let (tx, _rx) = crossbeam_channel::unbounded();
        let menu = TrayMenu {
            commands: tx,
            state: Arc::new(Mutex::new(TrayState::default())),
            revision: Arc::new(AtomicU32::new(MENU_REVISION)),
        };
        let properties = menu.get_group_properties(vec![MENU_ID_NEXT, 999], Vec::new());
        assert_eq!(properties.len(), 2);
        assert_eq!(properties[0].0, MENU_ID_NEXT);
        assert_eq!(properties[0].1.get("label"), Some(&string_variant("Next")));
        assert!(properties[1].1.is_empty());
        let all = menu.get_group_properties(Vec::new(), Vec::new());
        assert_eq!(
            all.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn dbusmenu_group_queries_use_array_signatures() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let menu = TrayMenu {
            commands: tx,
            state: Arc::new(Mutex::new(TrayState::default())),
            revision: Arc::new(AtomicU32::new(MENU_REVISION)),
        };
        let properties: Vec<(i32, MenuProperties)> =
            menu.get_group_properties(Vec::new(), Vec::new());
        assert_eq!(
            properties.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
        assert!(
            properties
                .iter()
                .all(|(_, props)| props.contains_key("label"))
        );
        assert_eq!(<Vec<i32> as zbus::zvariant::Type>::SIGNATURE, "ai");

        let events = vec![
            (
                MENU_ID_NEXT,
                "clicked".to_string(),
                OwnedVariant::from(0u32),
                0,
            ),
            (999, "clicked".to_string(), OwnedVariant::from(0u32), 0),
        ];
        let errors: Vec<i32> = menu.event_group(events);
        assert_eq!(errors, vec![999]);
        assert_eq!(rx.try_recv().ok(), Some(PlatformCommand::Next));
    }

    #[test]
    fn tray_metadata_formats_title_and_tooltip_and_clears_tags() {
        let tagged = TrayDisplayMetadata::from_parts(
            "  Live Song  ",
            Some(" Radio Artist "),
            Some(" Station Album "),
        );
        assert_eq!(tagged.title(), "Live Song");
        assert_eq!(tagged.description(), "Radio Artist · Station Album");

        let cleared = TrayDisplayMetadata::from_parts("Live Song", None, Some("  "));
        assert_eq!(cleared.title(), "Live Song");
        assert_eq!(cleared.description(), "Media player");

        let empty = TrayDisplayMetadata::from_parts("  ", None, None);
        assert_eq!(empty.title(), "Lumina Player");
        assert_eq!(empty.description(), "Media player");

        let zh_labels = TrayLabels {
            tooltip_title: "流明播放器".into(),
            tooltip_description: "媒体播放器".into(),
            ..TrayLabels::default()
        };
        let (title, description) = tagged.tooltip_fields(&zh_labels);
        assert_eq!(title, "Live Song");
        assert_eq!(description, "Radio Artist · Station Album");
        let (title, description) = empty.tooltip_fields(&zh_labels);
        assert_eq!(title, "流明播放器");
        assert_eq!(description, "媒体播放器");
        // Clearing live tags falls back to localized copy instead of English.
        let no_tags = TrayDisplayMetadata::from_parts("Live Song", None, None);
        let (title, description) = no_tags.tooltip_fields(&zh_labels);
        assert_eq!(title, "Live Song");
        assert_eq!(description, "媒体播放器");
    }

    #[test]
    fn tray_service_lifecycle_is_graceful() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let mut service = TrayService::start(tx);
        service.update(TrayState::default());
        std::thread::sleep(std::time::Duration::from_millis(50));
        service.shutdown();
        assert!(!service.is_watcher_active());
        service.shutdown();
    }

    #[test]
    fn watcher_lifecycle_gates_on_registration_and_resets_on_exit() {
        let flag = Arc::new(AtomicBool::new(true));
        {
            let mut lifecycle = WatcherLifecycle::new(flag.clone());
            assert!(!lifecycle.is_active());
            assert!(!flag.load(Ordering::Acquire));

            lifecycle.set_registration(false);
            assert!(!lifecycle.is_active());
            lifecycle.set_registration(true);
            assert!(lifecycle.is_active());
            assert!(flag.load(Ordering::Acquire));

            // A replacement owner arrives: hide stays gated until the new
            // registration succeeds.
            assert!(lifecycle.owner_changed(true));
            assert!(!lifecycle.is_active());
            assert!(!flag.load(Ordering::Acquire));
            lifecycle.set_registration(true);
            assert!(flag.load(Ordering::Acquire));

            // Watcher disappearance clears registration and must not retry.
            assert!(!lifecycle.owner_changed(false));
            assert!(!lifecycle.is_active());
            assert!(!flag.load(Ordering::Acquire));

            lifecycle.set_registration(true);
            assert!(flag.load(Ordering::Acquire));
            // Dropping the lifecycle models shutdown or any error exit path.
        }
        assert!(!flag.load(Ordering::Acquire));
    }

    #[test]
    fn layout_updated_payload_and_stable_title_are_consistent() {
        assert_eq!(<(u32, i32) as zbus::zvariant::Type>::SIGNATURE, "ui");
        let args = layout_updated_args(MENU_REVISION);
        assert_eq!(args.0, MENU_REVISION);
        assert_eq!(args.1, 0);

        let (tx, _rx) = crossbeam_channel::unbounded();
        let state = Arc::new(Mutex::new(TrayState::default()));
        let revision = Arc::new(AtomicU32::new(MENU_REVISION));
        let menu = TrayMenu {
            commands: tx.clone(),
            state: state.clone(),
            revision: revision.clone(),
        };
        let (current_revision, _) = menu.get_layout(0, -1, Vec::new());
        assert_eq!(current_revision, args.0);

        let item = StatusNotifierItem {
            commands: tx,
            menu_path: OwnedObjectPath::try_from(MENU_PATH).unwrap(),
            state,
        };
        assert_eq!(item.title(), APP_TITLE);
        assert_eq!(item.title(), "Lumina Player");

        let previous = TrayState::default();
        let mut tooltip_only = previous.clone();
        tooltip_only.tooltip_title = "Song — Artist".into();
        let tooltip_signals = tray_signals_for_change(&previous, &tooltip_only);
        assert!(!tooltip_signals.layout_updated);
        assert!(tooltip_signals.new_tooltip);

        let mut menu_only = previous.clone();
        menu_only.playing = true;
        let menu_signals = tray_signals_for_change(&previous, &menu_only);
        assert!(menu_signals.layout_updated);
        assert!(!menu_signals.new_tooltip);

        let mut unchanged = previous.clone();
        unchanged.tooltip_title = previous.tooltip_title.clone();
        assert_eq!(
            tray_signals_for_change(&previous, &unchanged),
            TraySignals::default()
        );
    }

    #[test]
    fn dynamic_labels_follow_playback_visibility_and_locale() {
        let mut state = TrayState {
            visible: true,
            playing: false,
            tooltip_title: "Lumina Player".into(),
            tooltip_description: "媒体播放器".into(),
            labels: TrayLabels {
                show: "显示".into(),
                hide: "隐藏".into(),
                play: "播放".into(),
                pause: "暂停".into(),
                next: "下一首".into(),
                previous: "上一首".into(),
                quit: "退出".into(),
                tooltip_title: "Lumina Player".into(),
                tooltip_description: "媒体播放器".into(),
            },
        };
        assert_eq!(state.action_label(TrayAction::ShowHide), "隐藏");
        assert_eq!(state.action_label(TrayAction::PlayPause), "播放");
        state.visible = false;
        state.playing = true;
        assert_eq!(state.action_label(TrayAction::ShowHide), "显示");
        assert_eq!(state.action_label(TrayAction::PlayPause), "暂停");
        assert_eq!(state.action_label(TrayAction::Quit), "退出");

        let (tx, _rx) = crossbeam_channel::unbounded();
        let menu = TrayMenu {
            commands: tx,
            state: Arc::new(Mutex::new(state)),
            revision: Arc::new(AtomicU32::new(MENU_REVISION)),
        };
        let props =
            menu.get_group_properties(vec![MENU_ID_SHOW_HIDE, MENU_ID_PLAY_PAUSE], Vec::new());
        assert_eq!(props[0].1.get("label"), Some(&string_variant("显示")));
        assert_eq!(props[1].1.get("label"), Some(&string_variant("暂停")));
    }

    #[test]
    fn layout_revision_advances_with_locale_playback_and_visibility() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let state = Arc::new(Mutex::new(TrayState::default()));
        let revision = Arc::new(AtomicU32::new(MENU_REVISION));
        let menu = TrayMenu {
            commands: tx,
            state: state.clone(),
            revision: revision.clone(),
        };
        let (mut current, _) = menu.get_layout(0, -1, Vec::new());
        assert_eq!(current, MENU_REVISION);

        let mut localized = state.lock().clone();
        localized.labels.show = "显示".into();
        localized.labels.hide = "隐藏".into();
        localized.labels.play = "播放".into();
        localized.labels.pause = "暂停".into();
        localized.labels.next = "下一首".into();
        localized.labels.previous = "上一首".into();
        localized.labels.quit = "退出".into();
        let (signals, emitted) =
            update_tray_state(&state, &revision, localized).expect("locale update applied");
        assert!(signals.layout_updated);
        assert_eq!(emitted, current + 1);
        current = emitted;
        let (observed, _) = menu.get_layout(0, -1, Vec::new());
        assert_eq!(observed, current);
        assert_eq!(layout_updated_args(observed), (emitted, 0));
        let props = menu.get_group_properties(vec![MENU_ID_PLAY_PAUSE], Vec::new());
        assert_eq!(props[0].1.get("label"), Some(&string_variant("播放")));

        let mut playing = state.lock().clone();
        playing.playing = true;
        let (signals, emitted) =
            update_tray_state(&state, &revision, playing).expect("playback update applied");
        assert!(signals.layout_updated);
        assert_eq!(emitted, current + 1);
        current = emitted;
        assert_eq!(menu.get_layout(0, -1, Vec::new()).0, current);

        let mut hidden = state.lock().clone();
        hidden.visible = false;
        let (signals, emitted) =
            update_tray_state(&state, &revision, hidden).expect("visibility update applied");
        assert!(signals.layout_updated);
        assert_eq!(emitted, current + 1);
        current = emitted;
        let (observed, _) = menu.get_layout(0, -1, Vec::new());
        assert_eq!(observed, current);
        assert_eq!(layout_updated_args(observed), (emitted, 0));

        let mut tooltip_only = state.lock().clone();
        tooltip_only.tooltip_title = "Song".into();
        let (signals, emitted) =
            update_tray_state(&state, &revision, tooltip_only).expect("tooltip update applied");
        assert!(!signals.layout_updated);
        assert!(signals.new_tooltip);
        assert_eq!(emitted, current);
        assert_eq!(menu.get_layout(0, -1, Vec::new()).0, current);
    }

    #[test]
    fn tray_tooltip_combines_title_and_artist() {
        assert_eq!(tray_tooltip_text("Song", "Artist"), "Song — Artist");
        assert_eq!(tray_tooltip_text(" Song ", "  "), "Song");
        assert_eq!(tray_tooltip_text("", "Artist"), "Artist");
    }
}
