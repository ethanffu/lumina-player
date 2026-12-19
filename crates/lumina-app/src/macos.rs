//! macOS application startup hooks for Lumina Player.
//!
//! Call [`install`] on the main thread after constructing the `gpui::Application`
//! and before `Application::run(...)`:
//!
//! ```ignore
//! mod macos;
//! // ...
//! let app = application().with_assets(gpui_kit_assets::AllAssets);
//! #[cfg(target_os = "macos")]
//! macos::install(&app, macos_platform_sender);
//! app.run(move |cx| { /* ... */ });
//! ```
//!
//! GPUI's macOS platform owns the process-wide `NSApplicationDelegate`
//! (`GPUIApplicationDelegate`) and installs it during `Platform::run`; it
//! already implements `application:openURLs:` and
//! `applicationShouldHandleReopen:hasVisibleWindows:` (Finder file opens arrive
//! through `application:openURLs:`; AppKit does not call legacy
//! `application:openFiles:` when the URL variant is implemented). Its public
//! `Application::on_open_urls` and `Application::on_reopen` hooks are the
//! supported way to receive those Apple Events without replacing GPUI's
//! delegate. Both callbacks run on the main thread and are registered before
//! the run loop starts, so early Finder launch events are queued on the
//! unbounded platform command channel until the UI consumes them.
//!
//! Incoming URLs/paths are normalized and routed through the pure
//! `lumina_platform::macos::open_file::route_open_inputs` decision layer, then
//! delivered as `PlatformCommand::OpenPaths { paths, enqueue: false }` followed
//! by `PlatformCommand::Raise`. Reopen events send `PlatformCommand::Raise`.
//! CLI IPC and launch-flag rejection stay in `main.rs`; this module never
//! forwards `--hwdec` or `--software-render`.
//!
//! [`install`] also creates the Tiller-owned macOS menu bar `NSStatusItem` via
//! `lumina_platform::macos::menu_bar_native::install` (on the AppKit main
//! thread after `NSApplication` exists) and registers the shared command
//! sender for notification-click raise commands through
//! `lumina_platform::macos::notifications_native::install`. Notification
//! delivery and its delegate remain lazy until the UI requests a track-change
//! notification, so startup never prompts for notification permission.

use crossbeam_channel::Sender;
use gpui::Application;
use lumina_platform::PlatformCommand;
use lumina_platform::macos::open_file::{
    InvocationRole, LaunchFlags, OpenIntent, OpenRouteOutcome, route_open_inputs,
};

/// Install macOS open-URL and reopen handlers on `app`.
///
/// Must be called on the main thread after creating the `gpui::Application` and
/// before calling `Application::run`. `sender` is the existing platform command
/// channel shared with the UI and `PlatformBridge`.
pub fn install(app: &Application, sender: Sender<PlatformCommand>) {
    // GPUI has created NSApplication by this point; create the menu bar status
    // item on the main thread using the shared platform command channel.
    if let Err(err) = lumina_platform::macos::menu_bar_native::install(sender.clone()) {
        tracing::warn!(%err, "failed to create macOS menu bar status item");
    }
    // Store the command sender for notification-click Raise commands. The
    // notification center delegate is installed lazily on the first track
    // notification, so no permission prompt happens at startup.
    lumina_platform::macos::notifications_native::install(sender.clone());
    let open_sender = sender.clone();
    app.on_open_urls(move |urls| {
        let _ = handle_open_inputs(&open_sender, &urls);
    });
    let reopen_sender = sender;
    app.on_reopen(move |_cx| {
        let _ = handle_open_inputs(&reopen_sender, &[]);
    });
}

/// Route raw open inputs as a primary Apple Event and push the resulting
/// commands into the platform channel.
///
/// Uses `InvocationRole::Primary`, `enqueue = false`, and
/// `LaunchFlags::none()`; startup-only CLI flags are never forwarded through
/// open events. Returns the pure routing outcome for tests/logging.
pub fn handle_open_inputs(
    sender: &Sender<PlatformCommand>,
    raw_inputs: &[String],
) -> OpenRouteOutcome {
    let outcome = route_open_inputs(
        InvocationRole::Primary,
        raw_inputs,
        false,
        &LaunchFlags::none(),
    );
    match &outcome {
        OpenRouteOutcome::Commands(intents) => {
            for intent in intents {
                let command = match intent {
                    OpenIntent::OpenPaths { paths, enqueue } => PlatformCommand::OpenPaths {
                        paths: paths.clone(),
                        enqueue: *enqueue,
                    },
                    OpenIntent::Raise => PlatformCommand::Raise,
                };
                if let Err(err) = sender.send(command) {
                    tracing::warn!(?err, "failed to send macOS open command to the UI");
                    break;
                }
            }
        }
        OpenRouteOutcome::Rejected(message) => {
            tracing::warn!(%message, "rejected macOS open request");
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_urls_route_paths_then_raise() {
        let (sender, receiver) = crossbeam_channel::unbounded();
        let outcome = handle_open_inputs(
            &sender,
            &[
                "file:///tmp/Intro%20Song.flac".to_string(),
                "file:///tmp/Intro%20Song.flac".to_string(),
                "file:///tmp/movie.mkv".to_string(),
            ],
        );
        assert!(matches!(outcome, OpenRouteOutcome::Commands(_)));
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![
                PlatformCommand::OpenPaths {
                    paths: vec![
                        "/tmp/Intro Song.flac".to_string(),
                        "/tmp/movie.mkv".to_string(),
                    ],
                    enqueue: false,
                },
                PlatformCommand::Raise,
            ]
        );
    }

    #[test]
    fn reopen_routes_to_raise_only() {
        let (sender, receiver) = crossbeam_channel::unbounded();
        let outcome = handle_open_inputs(&sender, &[]);
        assert_eq!(outcome, OpenRouteOutcome::Commands(vec![OpenIntent::Raise]));
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![PlatformCommand::Raise]
        );
    }
}
