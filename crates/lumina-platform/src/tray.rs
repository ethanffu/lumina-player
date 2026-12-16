//! Lightweight Linux StatusNotifierItem system tray service over `zbus`.
//!
//! Exposes a `org.kde.StatusNotifierItem` object at `/StatusNotifierItem` and
//! a minimal `com.canonical.dbusmenu` at `/MenuBar` with Show/Hide,
//! Play/Pause, Next, Previous and Quit actions. When no
//! `org.kde.StatusNotifierWatcher` is present the service starts normally and
//! simply registers nothing (graceful no-op).

use std::collections::HashMap;
use std::thread::{self, JoinHandle};

use crossbeam_channel::Sender;
use parking_lot::Mutex;
use tokio::sync::oneshot;
use zbus::{OwnedObjectPath, OwnedVariant};

use crate::PlatformCommand;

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
    /// Label shown in the tray menu.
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

fn root_layout() -> MenuLayout {
    let mut properties = HashMap::new();
    properties.insert("children-display".to_string(), string_variant("submenu"));
    let children = tray_menu_entries()
        .into_iter()
        .map(|entry| struct_variant(item_layout(entry)))
        .collect();
    (0, properties, children)
}

fn item_layout(entry: TrayMenuEntry) -> MenuLayout {
    (
        entry.id,
        menu_item_properties(entry.label(), true),
        Vec::new(),
    )
}

fn layout_for(id: i32, recursion_depth: i32) -> MenuLayout {
    if id == 0 {
        let mut layout = root_layout();
        if recursion_depth == 0 {
            layout.2.clear();
        }
        layout
    } else {
        tray_action_for_id(id)
            .map(|action| item_layout(TrayMenuEntry { id, action }))
            .unwrap_or_else(|| (id, HashMap::new(), Vec::new()))
    }
}

fn properties_for(id: i32) -> HashMap<String, OwnedVariant> {
    if id == 0 {
        let mut properties = HashMap::new();
        properties.insert("children-display".to_string(), string_variant("submenu"));
        properties
    } else {
        tray_action_for_id(id)
            .map(|action| menu_item_properties(action.label(), true))
            .unwrap_or_default()
    }
}

struct TrayMenu {
    commands: Sender<PlatformCommand>,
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
        (1, layout_for(parent_id, recursion_depth))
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
        ids.into_iter().map(|id| (id, properties_for(id))).collect()
    }

    fn get_property(&self, id: i32, property: String) -> zbus::fdo::Result<OwnedVariant> {
        properties_for(id)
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
        "Lumina Player"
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
        (
            String::new(),
            Vec::new(),
            "Lumina Player".to_string(),
            "Media player".to_string(),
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
}

impl TrayService {
    /// Start the tray service thread.
    pub fn start(commands: Sender<PlatformCommand>) -> Self {
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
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
                    if let Err(err) = run_service(commands, shutdown_rx).await {
                        tracing::debug!(%err, "system tray unavailable");
                    }
                });
            })
            .ok();
        Self {
            shutdown: Mutex::new(Some(shutdown_tx)),
            thread: Mutex::new(thread),
        }
    }

    /// Stop the tray worker and release its bus name.
    pub fn shutdown(&mut self) {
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
    mut shutdown_rx: oneshot::Receiver<()>,
) -> zbus::Result<()> {
    let menu_path = OwnedObjectPath::try_from(MENU_PATH).expect("valid menu path");
    let item = StatusNotifierItem {
        commands: commands.clone(),
        menu_path,
    };
    let menu = TrayMenu { commands };
    let service_name = tray_bus_name(std::process::id());
    let connection = zbus::connection::Builder::session()
        .name(service_name.clone())
        .serve_at(ITEM_PATH, item)
        .serve_at(MENU_PATH, menu)
        .build()
        .await?;
    register_with_watcher(&connection, &service_name).await;

    // Re-register whenever the StatusNotifierWatcher appears or restarts.
    let dbus = zbus::fdo::DBusProxy::new(&connection).await?;
    let mut owner_changes = Box::pin(
        dbus.receive_name_owner_changed_with_args(&[(0, WATCHER_SERVICE)])
            .await?,
    );
    loop {
        tokio::select! {
            _ = &mut shutdown_rx => break,
            signal = next_signal(owner_changes.as_mut()) => match signal {
                Some(signal) => {
                    let should_register = signal
                        .args()
                        .map(|args| {
                            args.name() == WATCHER_SERVICE && args.new_owner().is_some()
                        })
                        .unwrap_or(false);
                    if should_register {
                        tracing::debug!(
                            %service_name,
                            "StatusNotifierWatcher owner changed; re-registering tray item"
                        );
                        register_with_watcher(&connection, &service_name).await;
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
        assert_eq!(entries[0].label(), "Show / Hide");
        assert_eq!(entries[1].label(), "Play / Pause");
        for entry in &entries {
            assert_eq!(tray_action_for_id(entry.id), Some(entry.action));
            assert!(!entry.label().trim().is_empty());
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
            let menu = TrayMenu { commands: tx };
            menu.get_layout(0, -1, Vec::new())
        };
        assert_eq!(revision, 1);
        assert_eq!(layout.0, 0);
        assert_eq!(layout.2.len(), 5);
        let leaf = layout_for(MENU_ID_QUIT, -1);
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
        let menu = TrayMenu { commands: tx };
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
        let menu = TrayMenu { commands: tx };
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
        std::thread::sleep(std::time::Duration::from_millis(50));
        service.shutdown();
        service.shutdown();
    }
}
