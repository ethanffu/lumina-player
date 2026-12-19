//! Native macOS menu bar status item adapter backed by `NSStatusItem`/`NSMenu`.
//!
//! This module bridges the pure model in [`super::menu_bar`] to AppKit. It is
//! compiled only on macOS (`#[cfg(target_os = "macos")]`).
//!
//! * [`install`] creates the status item (`NSStatusBar.systemStatusBar`) on the
//!   main thread and registers a Finder-style menu. It is called from
//!   `crates/lumina-app/src/macos.rs::install` after the `gpui::Application`
//!   (and therefore `NSApplication`) exists. Calling it again is a no-op.
//! * [`update_state`] / [`update_from_shared`] rebuild the menu when the pure
//!   [`MenuBarState`] changes: Show/Hide, Play/Pause, Next, Previous, a
//!   separator and Quit, using the localized `TrayLabels`; the button uses a
//!   template SF Symbol and a tooltip derived from track metadata. Updates are
//!   applied only on the main thread; an off-main-thread update is stored and
//!   applied by the next main-thread update.
//! * Menu item actions target a retained Objective-C object (`define_class!`)
//!   that maps the item tag through the pure model and sends the shared
//!   `PlatformCommand` on the UI command channel.
//! * [`shutdown`] removes the status item from the system status bar and drops
//!   the retained menu/target objects. Idempotent.
//!
//! The status item uses the regular application activation policy (GPUI's
//! default); this adapter does not hide the Dock icon. Real menu bar
//! appearance, dark/light template rendering and click behavior remain
//! UNVERIFIED without macOS runtime access.

use std::cell::RefCell;
use std::sync::Mutex;

use crossbeam_channel::Sender;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSImage, NSImageNameStatusAvailable, NSMenu, NSMenuItem, NSStatusBar,
    NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::NSString;

use crate::PlatformCommand;

use super::menu_bar::{
    MenuBarEntry, MenuBarState, MenuCommand, MenuLabels, action_for_menu_id, build_menu_entries,
    format_tooltip, state_from_shared, status_image_symbol,
};

struct MenuActionTargetIvars {
    sender: Sender<PlatformCommand>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and
    // `MenuActionTarget` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "LuminaMenuBarActionTarget"]
    #[ivars = MenuActionTargetIvars]
    struct MenuActionTarget;

    impl MenuActionTarget {
        #[unsafe(method(luminaMenuAction:))]
        fn menu_action(&self, sender: &NSMenuItem) {
            let Some(action) = action_for_menu_id(sender.tag()) else {
                tracing::debug!(tag = sender.tag(), "unknown menu bar item tag");
                return;
            };
            let command = platform_command(action.menu_command());
            if self.ivars().sender.send(command).is_err() {
                tracing::debug!("menu bar action dropped: UI command channel closed");
            }
        }
    }
);

impl MenuActionTarget {
    fn new(sender: Sender<PlatformCommand>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(MenuActionTargetIvars { sender });
        // SAFETY: `NSObject`'s `init` is its designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

struct StatusItemRuntime {
    status_item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    target: Retained<MenuActionTarget>,
    applied: Option<MenuBarState>,
}

#[derive(Default)]
struct SharedState {
    desired: MenuBarState,
    installed: bool,
}

static STATE: Mutex<Option<SharedState>> = Mutex::new(None);

thread_local! {
    static RUNTIME: RefCell<Option<StatusItemRuntime>> = const { RefCell::new(None) };
}

fn with_shared<R>(f: impl FnOnce(&mut SharedState) -> R) -> R {
    let mut guard = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = guard.get_or_insert_with(SharedState::default);
    f(state)
}

fn platform_command(command: MenuCommand) -> PlatformCommand {
    match command {
        MenuCommand::ToggleWindow => PlatformCommand::ToggleWindow,
        MenuCommand::TogglePlayPause => PlatformCommand::TogglePlayPause,
        MenuCommand::Next => PlatformCommand::Next,
        MenuCommand::Previous => PlatformCommand::Previous,
        MenuCommand::Quit => PlatformCommand::Quit,
    }
}

fn menu_labels_from_shared(labels: &crate::TrayLabels) -> MenuLabels {
    MenuLabels {
        show: labels.show.clone(),
        hide: labels.hide.clone(),
        play: labels.play.clone(),
        pause: labels.pause.clone(),
        next: labels.next.clone(),
        previous: labels.previous.clone(),
        quit: labels.quit.clone(),
        tooltip_title: labels.tooltip_title.clone(),
        tooltip_description: labels.tooltip_description.clone(),
    }
}

/// Create the menu bar status item on the main thread.
///
/// Returns `Err` when called off the main thread or when AppKit cannot provide
/// the status item button. Repeated calls after successful installation are
/// no-ops that return `Ok(())`. The first state update installs the default
/// Show/Hide, Play/Pause, Next, Previous and Quit menu.
pub fn install(sender: Sender<PlatformCommand>) -> Result<(), String> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Err("menu bar status item must be installed on the main thread".to_string());
    };
    if RUNTIME.with(|slot| slot.borrow().is_some()) {
        return Ok(());
    }

    // Ensure AppKit's shared NSApplication exists before touching NSStatusBar;
    // `crates/lumina-app/src/macos.rs::install` runs after creating GPUI's
    // Application, but the explicit sharedApplication call is idempotent.
    let _app = NSApplication::sharedApplication(mtm);
    let status_item =
        NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let target = MenuActionTarget::new(sender);
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    status_item.setMenu(Some(&menu));

    let desired = with_shared(|state| state.desired.clone());
    let mut runtime = StatusItemRuntime {
        status_item,
        menu,
        target,
        applied: None,
    };
    let has_button = runtime.status_item.button(mtm).is_some();
    apply_state(&mut runtime, &desired, mtm);
    RUNTIME.with(|slot| *slot.borrow_mut() = Some(runtime));
    with_shared(|state| state.installed = true);

    if !has_button {
        tracing::warn!("menu bar status item has no NSStatusBarButton; icon/tooltip skipped");
    }
    tracing::debug!("created macOS menu bar status item");
    Ok(())
}

/// True when the status item is currently installed in this process.
pub fn is_installed() -> bool {
    RUNTIME.with(|slot| slot.borrow().is_some())
}

/// Push a new pure menu bar state.
///
/// The desired state is always recorded. It is applied immediately when called
/// on the main thread with an installed status item; otherwise it is stored
/// for the next main-thread update. Returns `true` when AppKit was updated.
pub fn update_state(state: MenuBarState) -> bool {
    with_shared(|shared| {
        shared.desired = state;
    });
    apply_desired()
}

/// Push the shared `TrayUpdate`/track metadata inputs into the menu bar.
///
/// This is the helper the shared `PlatformBridge::update` macOS arm should
/// call; labels are converted from the active locale's `TrayLabels` without
/// hardcoding user-facing strings.
pub fn update_from_shared(
    window_visible: bool,
    playing: bool,
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    labels: &crate::TrayLabels,
) -> bool {
    let state = state_from_shared(
        window_visible,
        playing,
        title,
        artist,
        album,
        menu_labels_from_shared(labels),
    );
    update_state(state)
}

/// Apply the stored desired state if the status item is installed and the
/// caller is on the main thread.
fn apply_desired() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        tracing::debug!("menu bar update deferred: not on the main thread");
        return false;
    };
    let installed = with_shared(|shared| shared.installed);
    if !installed {
        return false;
    }
    let desired = with_shared(|shared| shared.desired.clone());
    RUNTIME.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(runtime) = guard.as_mut() else {
            return false;
        };
        apply_state(runtime, &desired, mtm)
    })
}

fn apply_state(
    runtime: &mut StatusItemRuntime,
    state: &MenuBarState,
    mtm: MainThreadMarker,
) -> bool {
    if runtime.applied.as_ref() == Some(state) {
        return false;
    }

    runtime.menu.removeAllItems();
    for entry in build_menu_entries(state) {
        match entry {
            MenuBarEntry::Separator => {
                runtime.menu.addItem(&NSMenuItem::separatorItem(mtm));
            }
            MenuBarEntry::Action { action, label } => {
                let item = NSMenuItem::new(mtm);
                item.setTitle(&NSString::from_str(&label));
                item.setEnabled(true);
                let target: &AnyObject = &runtime.target;
                // SAFETY: `target` is retained by `runtime` for as long as the
                // menu items exist, `sel!(luminaMenuAction:)` is implemented by
                // `MenuActionTarget`, and the tag maps through the pure model.
                unsafe {
                    item.setTag(action.menu_id());
                    item.setTarget(Some(target));
                    item.setAction(Some(sel!(luminaMenuAction:)));
                }
                runtime.menu.addItem(&item);
            }
        }
    }

    if let Some(button) = runtime.status_item.button(mtm) {
        let symbol_name = NSString::from_str(status_image_symbol(state.playing));
        let description = NSString::from_str(&state.tooltip_title);
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &symbol_name,
            Some(&description),
        )
        .or_else(|| {
            // SAFETY: `NSImageNameStatusAvailable` is an immutable AppKit
            // constant valid for the process lifetime.
            NSImage::imageNamed(unsafe { NSImageNameStatusAvailable })
        });
        if let Some(image) = image {
            image.setTemplate(true);
            button.setImage(Some(&image));
        } else {
            tracing::debug!("macOS status item symbol image unavailable; using text-only button");
        }
        let tooltip = format_tooltip(state);
        let tooltip = NSString::from_str(&tooltip);
        button.setToolTip(Some(&tooltip));
    }

    runtime.applied = Some(state.clone());
    true
}

/// Remove the status item from the system status bar and release retained
/// AppKit objects. Idempotent; off-main-thread calls skip the AppKit teardown
/// and mark the item uninstalled.
pub fn shutdown() {
    with_shared(|shared| {
        shared.installed = false;
        shared.desired = MenuBarState::default();
    });
    if MainThreadMarker::new().is_none() {
        tracing::debug!("menu bar shutdown skipped: not on the main thread");
        return;
    }
    RUNTIME.with(|slot| {
        if let Some(runtime) = slot.borrow_mut().take() {
            runtime.status_item.setMenu(None);
            let status_bar = NSStatusBar::systemStatusBar();
            status_bar.removeStatusItem(&runtime.status_item);
            tracing::debug!("removed macOS menu bar status item");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::menu_bar::MenuBarAction;
    use super::*;

    #[test]
    fn menu_commands_map_to_shared_platform_commands() {
        assert_eq!(
            platform_command(MenuCommand::ToggleWindow),
            PlatformCommand::ToggleWindow
        );
        assert_eq!(
            platform_command(MenuCommand::TogglePlayPause),
            PlatformCommand::TogglePlayPause
        );
        assert_eq!(platform_command(MenuCommand::Next), PlatformCommand::Next);
        assert_eq!(
            platform_command(MenuCommand::Previous),
            PlatformCommand::Previous
        );
        assert_eq!(platform_command(MenuCommand::Quit), PlatformCommand::Quit);

        let actions = [
            MenuBarAction::ShowHide,
            MenuBarAction::PlayPause,
            MenuBarAction::Next,
            MenuBarAction::Previous,
            MenuBarAction::Quit,
        ];
        for action in actions {
            assert_eq!(
                action_for_menu_id(action.menu_id()),
                Some(action),
                "menu tag must round-trip"
            );
        }
    }

    #[test]
    fn shared_tray_labels_convert_to_menu_labels() {
        let labels = crate::TrayLabels::default();
        let converted = menu_labels_from_shared(&labels);
        assert_eq!(converted.show, "Show");
        assert_eq!(converted.hide, "Hide");
        assert_eq!(converted.play, "Play");
        assert_eq!(converted.pause, "Pause");
        assert_eq!(converted.next, "Next");
        assert_eq!(converted.previous, "Previous");
        assert_eq!(converted.quit, "Quit");
        assert_eq!(converted.tooltip_title, "Lumina Player");
        assert_eq!(converted.tooltip_description, "Media player");
        assert_eq!(converted, MenuLabels::default());
    }
}
