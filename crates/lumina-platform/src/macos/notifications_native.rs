//! Native macOS track-change notification adapter.
//!
//! Uses the legacy Foundation `NSUserNotificationCenter` / `NSUserNotification`
//! API exposed by the already-declared `objc2-foundation` dependency (no new
//! crate or feature is needed; the crate's default features include
//! `NSUserNotification`). The `UNUserNotificationCenter` replacement would
//! require adding `objc2-user-notifications` to the target dependency table;
//! that migration is intentionally left for a follow-up request.
//!
//! The adapter is lazy: [`install`] only stores the UI command sender and does
//! not touch `NSUserNotificationCenter` or request authorization. The first
//! notification call runs the pure setup checks in
//! [`super::notifications::NotificationState`] (feature enabled, app bundle
//! identifier present, main thread), installs and retains the delegate, then
//! delivers the formatted payload. Delivery failures are best-effort and never
//! abort playback. Clicking a delivered notification sends
//! `PlatformCommand::Raise` through the stored sender.
//!
//! Local cover artwork is decoded best-effort through `NSImage` and attached
//! with the legacy `NSUserNotification.contentImage` property. The pure
//! [`super::notifications::decide_artwork_load`] policy bounds size/regular-file
//! checks; missing, oversized or undecodable artwork logs and still delivers
//! the metadata-only notification.
//!
//! Real notification delivery, permission prompts, artwork rendering and
//! Notification Center presentation remain UNVERIFIED without macOS runtime
//! access.

#![allow(deprecated)]

use std::cell::RefCell;
use std::sync::Mutex;

use crossbeam_channel::Sender;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::NSImage;
use objc2_foundation::{
    NSBundle, NSObjectProtocol, NSString, NSUserNotification, NSUserNotificationCenter,
    NSUserNotificationCenterDelegate,
};

use crate::PlatformCommand;

use super::notifications::{
    ArtworkFileInfo, ArtworkLoadDecision, NotificationAction, NotificationActivation,
    NotificationDelegateAction, NotificationDelegateState, NotificationSetupAction,
    NotificationState, TRACK_NOTIFICATION_IDENTIFIER, TrackNotification, decide_artwork_load,
    format_track_notification_with_fallback,
};

struct NotificationDelegateIvars {
    sender: Option<Sender<PlatformCommand>>,
    delegate_state: Mutex<NotificationDelegateState>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and
    // `NotificationDelegate` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "LuminaNotificationDelegate"]
    #[ivars = NotificationDelegateIvars]
    struct NotificationDelegate;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for NotificationDelegate {}

    // SAFETY: `NSUserNotificationCenterDelegate` has no safety requirements;
    // the implemented optional methods match the protocol signatures.
    unsafe impl NSUserNotificationCenterDelegate for NotificationDelegate {
        #[unsafe(method(userNotificationCenter:shouldPresentNotification:))]
        fn should_present_notification(
            &self,
            _center: &NSUserNotificationCenter,
            _notification: &NSUserNotification,
        ) -> bool {
            let state = self
                .ivars()
                .delegate_state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.should_present_notification(true)
        }

        #[unsafe(method(userNotificationCenter:didDeliverNotification:))]
        fn did_deliver_notification(
            &self,
            _center: &NSUserNotificationCenter,
            notification: &NSUserNotification,
        ) {
            let identifier = notification.identifier().map(|value| value.to_string());
            let mut state = self
                .ivars()
                .delegate_state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.on_did_deliver(identifier.as_deref());
        }

        #[unsafe(method(userNotificationCenter:didActivateNotification:))]
        fn did_activate_notification(
            &self,
            _center: &NSUserNotificationCenter,
            notification: &NSUserNotification,
        ) {
            let identifier = notification.identifier().map(|value| value.to_string());
            let activation = NotificationActivation::from_raw(notification.activationType().0);
            let action = {
                let mut state = self
                    .ivars()
                    .delegate_state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state.on_did_activate(identifier.as_deref(), activation)
            };
            if action == NotificationDelegateAction::RaiseWindow
                && let Some(sender) = &self.ivars().sender
            {
                let _ = sender.send(PlatformCommand::Raise);
            }
        }
    }
);

impl NotificationDelegate {
    fn new(sender: Option<Sender<PlatformCommand>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(NotificationDelegateIvars {
            sender,
            delegate_state: Mutex::new(NotificationDelegateState::new()),
        });
        // SAFETY: `NSObject`'s `init` is its designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

#[derive(Default)]
struct RuntimeState {
    state: NotificationState,
    sender: Option<Sender<PlatformCommand>>,
}

static STATE: Mutex<Option<RuntimeState>> = Mutex::new(None);

thread_local! {
    // The notification center delegate property is unretained/weak; keeping
    // the delegate here for the process lifetime keeps callbacks alive.
    static DELEGATE: RefCell<Option<Retained<NotificationDelegate>>> = const { RefCell::new(None) };
    static LAST_DELIVERED: RefCell<Option<Retained<NSUserNotification>>> =
        const { RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut RuntimeState) -> R) -> R {
    let mut guard = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = guard.get_or_insert_with(RuntimeState::default);
    f(state)
}

/// Store the UI command sender used to raise the window on notification click.
///
/// Does not touch `NSUserNotificationCenter` or request authorization.
pub fn install(sender: Sender<PlatformCommand>) {
    with_state(|state| {
        state.sender = Some(sender);
    });
}

/// Deliver a track-change notification and return the pure presenter decision.
///
/// Intended for the shared `PlatformBridge::notify_track_change` macOS arm.
/// Missing bundle identity, non-main-thread calls and shutdown skip delivery
/// cleanly; duplicate consecutive payloads are suppressed.
pub fn notify_track_change_with_outcome(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    now_playing_fallback: &str,
    art_url: Option<&str>,
) -> NotificationAction {
    let art_path = art_url
        .map(crate::source_from_arg)
        .and_then(|source| match source {
            lumina_core::MediaSource::LocalPath(path) => Some(path.to_string_lossy().into_owned()),
            _ => None,
        });
    let payload = format_track_notification_with_fallback(
        title,
        artist,
        album,
        now_playing_fallback,
        art_path.as_deref(),
    );
    deliver(&payload)
}

/// Convenience wrapper matching the shared `PlatformBridge::notify_track_change`
/// argument contract; returns no value for direct call-site parity.
pub fn notify_track_change(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    now_playing_fallback: &str,
    art_url: Option<&str>,
) {
    let _ = notify_track_change_with_outcome(title, artist, album, now_playing_fallback, art_url);
}

/// Best-effort attachment of a local artwork file to a legacy notification.
///
/// Stat checks and the size cap are pure policy; a decode failure or missing
/// file logs at debug/warn level and leaves the notification metadata-only.
fn attach_artwork(notification: &NSUserNotification, image_path: Option<&str>) {
    let Some(path) = image_path.map(str::trim).filter(|value| !value.is_empty()) else {
        return;
    };
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(err) => {
            tracing::debug!(
                %err,
                path,
                "macOS notification artwork unavailable; delivering metadata only"
            );
            return;
        }
    };
    let decision = decide_artwork_load(
        Some(path),
        Some(ArtworkFileInfo {
            is_regular_file: metadata.is_file(),
            len: metadata.len(),
        }),
    );
    match decision {
        ArtworkLoadDecision::Skip(reason) => {
            tracing::debug!(
                reason = reason.as_str(),
                path,
                "skipping macOS notification artwork; delivering metadata only"
            );
            return;
        }
        ArtworkLoadDecision::Decode => {}
    }

    let ns_path = NSString::from_str(path);
    let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &ns_path) else {
        tracing::warn!(
            path,
            "failed to decode macOS notification artwork; delivering metadata only"
        );
        return;
    };
    // SAFETY: `NSUserNotification.contentImage` takes an `NSImage` and the
    // notification copies/retains it; `image` stays alive for the call.
    let _: () = unsafe { msg_send![&*notification, setContentImage: &*image] };
    tracing::debug!(path, "attached macOS notification artwork");
}

fn deliver(payload: &TrackNotification) -> NotificationAction {
    let main_thread = MainThreadMarker::new().is_some();
    let bundle_identifier = NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|value| value.to_string());

    let setup = with_state(|runtime| {
        runtime
            .state
            .decide_setup(true, bundle_identifier.as_deref(), main_thread)
    });
    match setup {
        NotificationSetupAction::Disabled(reason) => {
            tracing::debug!(
                reason = reason.as_str(),
                bundle = bundle_identifier.as_deref().unwrap_or("<none>"),
                "macOS track notification skipped"
            );
            return NotificationAction::Disabled(reason);
        }
        NotificationSetupAction::InstallDelegate => {
            let sender = with_state(|runtime| runtime.sender.clone());
            let delegate = NotificationDelegate::new(sender);
            let center = NSUserNotificationCenter::defaultUserNotificationCenter();
            // SAFETY: the delegate is retained in `DELEGATE` for the process
            // lifetime and the call runs on the main thread.
            unsafe {
                center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            }
            DELEGATE.with(|slot| *slot.borrow_mut() = Some(delegate));
            tracing::debug!("installed NSUserNotificationCenter delegate");
        }
        NotificationSetupAction::Ready => {}
    }

    let action = with_state(|runtime| runtime.state.decide(payload));
    if let NotificationAction::Present { replace_previous } = action {
        let center = NSUserNotificationCenter::defaultUserNotificationCenter();
        if replace_previous {
            LAST_DELIVERED.with(|slot| {
                if let Some(previous) = slot.borrow().as_ref() {
                    center.removeDeliveredNotification(previous);
                }
            });
        }

        let notification = NSUserNotification::new();
        let summary = NSString::from_str(&payload.summary);
        let body = NSString::from_str(&payload.body);
        let identifier = NSString::from_str(TRACK_NOTIFICATION_IDENTIFIER);
        notification.setTitle(Some(&summary));
        notification.setInformativeText(Some(&body));
        notification.setIdentifier(Some(&identifier));
        attach_artwork(&notification, payload.image_path.as_deref());
        center.deliverNotification(&notification);

        LAST_DELIVERED.with(|slot| *slot.borrow_mut() = Some(notification));
        tracing::debug!(
            summary = %payload.summary,
            replace_previous,
            has_artwork_path = payload.image_path.is_some(),
            "macOS track notification delivered"
        );
    }
    action
}

/// Clear the delegate/retained notification state and make the presenter
/// terminal. Idempotent; off-main-thread calls skip AppKit teardown.
pub fn shutdown() {
    with_state(|runtime| runtime.state.shutdown());
    if MainThreadMarker::new().is_none() {
        tracing::debug!("macOS notification shutdown skipped: not on the main thread");
        return;
    }
    let had_delegate = DELEGATE.with(|slot| slot.borrow_mut().take().is_some());
    LAST_DELIVERED.with(|slot| {
        *slot.borrow_mut() = None;
    });
    if had_delegate {
        let center = NSUserNotificationCenter::defaultUserNotificationCenter();
        // SAFETY: clearing the delegate is safe; no further callbacks will be
        // delivered after the retained delegate was dropped.
        unsafe {
            center.setDelegate(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_and_shutdown_are_idempotent_in_host_tests() {
        let (sender, _receiver) = crossbeam_channel::unbounded();
        install(sender);
        shutdown();
        shutdown();
    }
}
