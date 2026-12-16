//! Modal for capturing the current playback setup as a named profile.

use super::*;

pub(crate) struct SaveProfileModal {
    pub input: Entity<InputState>,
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
        self.close_modal(window, cx);
        let events = self.controller.capture_current_as_profile(name);
        self.apply_and_show(events, cx);
    }
}
