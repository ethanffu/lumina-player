//! Modal for capturing the current playback setup as a named profile.

use super::*;

pub(crate) struct SaveProfileModal {
    pub input: Entity<InputState>,
    pub return_to_settings: Option<Box<SettingsModal>>,
    pub _subscription: Subscription,
}

pub(crate) fn render_save_profile(
    view: &PlayerView,
    modal: &SaveProfileModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let active = view
        .controller
        .snapshot()
        .active_profile
        .clone()
        .map(|name| i18n::profile_name_label(locale, &name))
        .unwrap_or_else(|| i18n::translate(locale, Key::ProfileOff).to_string());
    let body = div()
        .px(px(18.))
        .pb(px(10.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::SaveProfileNameLabel)),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(locale.fmt(Key::ProfileBadge, &[&active])),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(div().ml_auto())
        .child(
            modal_button(
                "save-profile-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(
            modal_button(
                "save-profile-confirm",
                i18n::translate(locale, Key::Save),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_save_profile(window, cx);
            })),
        )
        .into_any_element();
    modal_shell(
        i18n::translate(locale, Key::SaveProfileTitle),
        Some(i18n::translate(locale, Key::SaveProfileSubtitle)),
        460.0,
        None,
        body,
        footer,
        palette,
    )
}

impl PlayerView {
    pub(crate) fn open_save_profile_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        let return_to_settings = match self.modal.take() {
            Some(Modal::Settings(settings)) => Some(settings),
            other => {
                self.modal = other;
                None
            }
        };
        let locale = self.locale;
        let placeholder = i18n::translate(locale, Key::SaveProfilePlaceholder);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.submit_save_profile(window, cx);
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );
        self.modal = Some(Modal::SaveProfile(SaveProfileModal {
            input: input.clone(),
            return_to_settings,
            _subscription: subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn submit_save_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = match self.modal.as_ref() {
            Some(Modal::SaveProfile(modal)) => modal.input.read(cx).value().trim().to_string(),
            _ => return,
        };
        if name.is_empty() {
            self.osd.show(
                i18n::translate(self.locale, Key::SaveProfileNameEmpty),
                Instant::now(),
            );
            cx.notify();
            return;
        }
        let return_to_settings = matches!(
            self.modal,
            Some(Modal::SaveProfile(ref modal)) if modal.return_to_settings.is_some()
        );
        let events = self.controller.capture_current_as_profile(name.clone());
        if profile_capture_failed(&events) {
            self.apply_and_show(events, cx);
            return;
        }
        if return_to_settings {
            let Some(mut settings) = (match self.modal.as_mut() {
                Some(Modal::SaveProfile(modal)) => modal.return_to_settings.take(),
                _ => None,
            }) else {
                return;
            };
            if let Some(profile) = self
                .controller
                .config()
                .profiles
                .iter()
                .find(|profile| lumina_core::config::profile_names_equal(&profile.name, &name))
                .cloned()
            {
                upsert_profile(&mut settings.profiles, profile);
            }
            self.modal = Some(Modal::Settings(settings));
            window.focus(&self.modal_focus_handle, cx);
            self.apply_and_show(events, cx);
            return;
        }
        self.close_modal(window, cx);
        self.apply_and_show(events, cx);
    }
}

fn profile_capture_failed(events: &[lumina_core::ControllerEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            lumina_core::ControllerEvent::Osd(
                lumina_core::OsdMessage::ProfileSaveFailed(_)
                    | lumina_core::OsdMessage::ProfileNameEmpty
            )
        )
    })
}

pub(crate) fn upsert_profile(
    profiles: &mut Vec<lumina_core::PlaybackProfile>,
    profile: lumina_core::PlaybackProfile,
) {
    if let Some(existing) = profiles
        .iter_mut()
        .find(|candidate| lumina_core::config::profile_names_equal(&candidate.name, &profile.name))
    {
        *existing = profile;
    } else {
        profiles.push(profile);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_draft_upsert_replaces_case_insensitively_without_dropping_others() {
        let mut profiles = vec![lumina_core::PlaybackProfile::new(
            "Anime",
            Default::default(),
            Default::default(),
        )];
        upsert_profile(
            &mut profiles,
            lumina_core::PlaybackProfile::new("anime", Default::default(), Default::default()),
        );
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "anime");
        upsert_profile(
            &mut profiles,
            lumina_core::PlaybackProfile::new("Custom", Default::default(), Default::default()),
        );
        assert_eq!(profiles.len(), 2);
        assert!(profiles.iter().any(|profile| profile.name == "Custom"));
    }

    #[test]
    fn profile_draft_upsert_replaces_unicode_case_variants() {
        let mut profiles = vec![lumina_core::PlaybackProfile::new(
            "Änime",
            Default::default(),
            Default::default(),
        )];
        upsert_profile(
            &mut profiles,
            lumina_core::PlaybackProfile::new("änime", Default::default(), Default::default()),
        );
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "änime");
    }

    #[test]
    fn profile_capture_failure_is_not_treated_as_success() {
        let failed = vec![lumina_core::ControllerEvent::Osd(
            lumina_core::OsdMessage::ProfileSaveFailed("denied".into()),
        )];
        assert!(profile_capture_failed(&failed));
        let saved = vec![lumina_core::ControllerEvent::Osd(
            lumina_core::OsdMessage::ProfileSaved("Anime".into()),
        )];
        assert!(!profile_capture_failed(&saved));
    }
}
