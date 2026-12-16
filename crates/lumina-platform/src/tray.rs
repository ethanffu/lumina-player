//! Lightweight Linux StatusNotifierItem system tray service over `zbus`.
//!
//! Exposes a `org.kde.StatusNotifierItem` object at `/StatusNotifierItem` and
//! a minimal `com.canonical.dbusmenu` at `/MenuBar` with dynamic Show/Hide,
//! Play/Pause, Next, Previous and Quit actions. When no
//! `org.kde.StatusNotifierWatcher` is present the service starts normally and
//! simply registers nothing (graceful no-op).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use crossbeam_channel::Sender;
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use zbus::{OwnedObjectPath, OwnedVariant};

use crate::{PlatformCommand, TrayLabels};

/// Object path of the StatusNotifierItem interface.
pub const ITEM_PATH: &str = "/StatusNotifierItem";
/// Object path of the DBusMenu interface.
pub const MENU_PATH: &str = "/MenuBar";
/// Well-known watch service for tray watchers (KDE, GNOME extension, sway).
pub const WATCHER_SERVICE: &str = "org.kde.StatusNotifierWatcher";
/// Object path of the StatusNotifierWatcher.
pub const WATCHER_PATH: &str = "/StatusNotifierWatcher";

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
        (1, layout_for(parent_id, recursion_depth, &state))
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
    fn title(&self) -> String {
        self.state.lock().tooltip_title.clone()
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
        "lumina-player"
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<TrayPixmap> {
        Vec::new()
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

/// Handle to the background tray service. Never fails: missing D-Bus or
/// missing StatusNotifierWatcher simply disables tray registration.
pub struct TrayService {
    shutdown: Mutex<Option<oneshot::Sender<()>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    state_tx: Mutex<Option<UnboundedSender<TrayState>>>,
    watcher_active: Arc<AtomicBool>,
}

impl TrayService {
    /// Start the tray service thread with default labels/state.
    pub fn start(commands: Sender<PlatformCommand>) -> Self {
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let (state_tx, state_rx) = unbounded_channel::<TrayState>();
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
            })
            .ok();
        Self {
            shutdown: Mutex::new(Some(shutdown_tx)),
            thread: Mutex::new(thread),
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

    /// True when a `org.kde.StatusNotifierWatcher` owner is currently present.
    /// Reads an atomic flag updated by the tray worker; never blocks on D-Bus.
    pub fn is_watcher_active(&self) -> bool {
        self.watcher_active.load(Ordering::Relaxed)
    }

    /// Stop the tray worker and release its bus name.
    pub fn shutdown(&mut self) {
        self.state_tx.lock().take();
        if let Some(tx) = self.shutdown.lock().take() {
            let _ = tx.send(());
        }
        if let Some(thread) = self.thread.lock().take() {
            let _ = thread.join();
        }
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
    let menu_path = OwnedObjectPath::try_from(MENU_PATH).expect("valid menu path");
    let state = Arc::new(Mutex::new(initial_state));
    let item = StatusNotifierItem {
        commands: commands.clone(),
        menu_path,
        state: state.clone(),
    };
    let menu = TrayMenu {
        commands,
        state: state.clone(),
    };
    let service_name = tray_bus_name(std::process::id());
    let connection = zbus::connection::Builder::session()
        .name(service_name.clone())
        .serve_at(ITEM_PATH, item)
        .serve_at(MENU_PATH, menu)
        .build()
        .await?;
    let dbus = zbus::fdo::DBusProxy::new(&connection).await?;
    let watcher_name =
        zbus::names::BusName::try_from(WATCHER_SERVICE).expect("static watcher bus name");
    let has_watcher = dbus.name_has_owner(watcher_name).await.unwrap_or(false);
    watcher_active.store(has_watcher, Ordering::Relaxed);
    register_with_watcher(&connection, &service_name).await;

    // Re-register whenever the StatusNotifierWatcher appears or restarts.
    let mut owner_changes = Box::pin(
        dbus.receive_name_owner_changed_with_args(&[(0, WATCHER_SERVICE)])
            .await?,
    );
    loop {
        tokio::select! {
            _ = &mut shutdown_rx => break,
            next_state = state_rx.recv() => match next_state {
                Some(next_state) => {
                    let changed = {
                        let mut guard = state.lock();
                        if *guard == next_state {
                            false
                        } else {
                            *guard = next_state;
                            true
                        }
                    };
                    if changed {
                        let _ = connection
                            .emit_signal(
                                None::<()>,
                                MENU_PATH,
                                "com.canonical.dbusmenu",
                                "LayoutUpdated",
                                &(1i32, 0i32),
                            )
                            .await;
                        let _ = connection
                            .emit_signal(
                                None::<()>,
                                ITEM_PATH,
                                "org.kde.StatusNotifierItem",
                                "NewToolTip",
                                &(),
                            )
                            .await;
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
                        watcher_active.store(present, Ordering::Relaxed);
                        if present {
                            tracing::debug!(
                                %service_name,
                                "StatusNotifierWatcher owner changed; re-registering tray item"
                            );
                            register_with_watcher(&connection, &service_name).await;
                        }
                    }
                }
                None => break,
            }
        }
    }
    Ok(())
}

async fn register_with_watcher(connection: &zbus::Connection, service_name: &str) {
    match StatusNotifierWatcherProxy::builder(connection)
        .build()
        .await
    {
        Ok(watcher) => match watcher.register_status_notifier_item(service_name).await {
            Ok(()) => tracing::debug!(%service_name, "registered system tray item"),
            Err(err) => tracing::debug!(
                %err,
                "StatusNotifierWatcher unavailable; tray item remains inactive"
            ),
        },
        Err(err) => tracing::debug!(%err, "StatusNotifierWatcher proxy unavailable"),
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
            };
            menu.get_layout(0, -1, Vec::new())
        };
        assert_eq!(revision, 1);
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
    fn tray_service_lifecycle_is_graceful() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let mut service = TrayService::start(tx);
        service.update(TrayState::default());
        std::thread::sleep(std::time::Duration::from_millis(50));
        let _ = service.is_watcher_active();
        service.shutdown();
        service.shutdown();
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
        };
        let props =
            menu.get_group_properties(vec![MENU_ID_SHOW_HIDE, MENU_ID_PLAY_PAUSE], Vec::new());
        assert_eq!(props[0].1.get("label"), Some(&string_variant("显示")));
        assert_eq!(props[1].1.get("label"), Some(&string_variant("暂停")));
    }

    #[test]
    fn tray_tooltip_combines_title_and_artist() {
        assert_eq!(tray_tooltip_text("Song", "Artist"), "Song — Artist");
        assert_eq!(tray_tooltip_text(" Song ", "  "), "Song");
        assert_eq!(tray_tooltip_text("", "Artist"), "Artist");
    }
}
