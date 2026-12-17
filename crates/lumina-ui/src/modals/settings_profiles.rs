//! Playback profile condition editor embedded in Settings → Playback.

use std::collections::HashSet;

use super::*;

/// Editable text/number/toggle state for a profile draft. Kept free of GPUI
/// entities so it can be validated and round-tripped in unit tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProfileDraft {
    pub name: String,
    pub media_kind: Option<MediaKind>,
    pub path_patterns: String,
    pub min_height: String,
    pub hdr_only: bool,
    pub network_only: bool,
}

impl ProfileDraft {
    pub(crate) fn from_profile(profile: Option<&PlaybackProfile>) -> Self {
        let Some(profile) = profile else {
            return Self::default();
        };
        Self {
            name: profile.name.clone(),
            media_kind: profile.conditions.media_kind,
            path_patterns: format_profile_path_patterns(&profile.conditions.path_patterns),
            min_height: profile
                .conditions
                .min_height
                .map(|height| height.to_string())
                .unwrap_or_default(),
            hdr_only: profile.conditions.hdr_only,
            network_only: profile.conditions.network_only,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProfileDraftError {
    NameEmpty,
    DuplicateName(String),
    InvalidMinHeight,
    MissingProfile(String),
}

impl ProfileDraftError {
    pub(crate) fn message(&self, locale: Locale) -> String {
        match self {
            Self::NameEmpty => i18n::translate(locale, Key::ProfileNameEmpty).to_string(),
            Self::DuplicateName(name) => locale.fmt(Key::ProfileNameDuplicate, &[name]),
            Self::InvalidMinHeight => {
                i18n::translate(locale, Key::ProfileMinHeightInvalid).to_string()
            }
            Self::MissingProfile(name) => locale.fmt(Key::ProfileNotFound, &[name]),
        }
    }
}

/// Live editing state for the inline profile form, including its GPUI inputs.
pub(crate) struct ProfileEditorDraft {
    pub editing_index: Option<usize>,
    pub name_input: Entity<InputState>,
    pub path_patterns_input: Entity<InputState>,
    pub min_height_input: Entity<InputState>,
    pub media_kind: Option<MediaKind>,
    pub hdr_only: bool,
    pub network_only: bool,
    pub error: Option<String>,
    pub _subscriptions: Vec<Subscription>,
}

/// Escape a single path pattern for the comma/newline-separated editor field.
/// Commas and backslashes are escaped so patterns containing commas (such as
/// `/media/Movies, 2024/*`) or Windows path separators round-trip losslessly.
fn escape_profile_path_pattern(pattern: &str) -> String {
    let mut escaped = String::with_capacity(pattern.len());
    for ch in pattern.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            ',' => escaped.push_str("\\,"),
            '\r' | '\n' => escaped.push(' '),
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// Format stored path patterns for editing in the Settings profile editor.
pub(crate) fn format_profile_path_patterns(patterns: &[String]) -> String {
    patterns
        .iter()
        .map(|pattern| escape_profile_path_pattern(pattern))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Split comma/newline-separated path patterns, trimming blanks and
/// de-duplicating case-insensitively while preserving the first spelling.
/// Backslash escapes `,` and `\`; any other backslash is kept verbatim for
/// compatibility with hand-written Windows paths.
pub(crate) fn parse_profile_path_patterns(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut patterns = Vec::new();
    let mut current = String::new();
    let mut chars = raw.chars().peekable();
    let push_current =
        |current: &mut String, seen: &mut HashSet<String>, patterns: &mut Vec<String>| {
            let trimmed = current.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_lowercase()) {
                patterns.push(trimmed.to_string());
            }
            current.clear();
        };
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.peek().copied() {
                Some(next @ (',' | '\\')) => {
                    current.push(next);
                    chars.next();
                }
                _ => current.push('\\'),
            },
            ',' | '\n' | '\r' => push_current(&mut current, &mut seen, &mut patterns),
            _ => current.push(ch),
        }
    }
    push_current(&mut current, &mut seen, &mut patterns);
    patterns
}

/// Parse an optional positive integer minimum height.
pub(crate) fn parse_profile_min_height(raw: &str) -> Result<Option<u32>, ProfileDraftError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ProfileDraftError::InvalidMinHeight);
    }
    let value: u32 = trimmed
        .parse()
        .map_err(|_| ProfileDraftError::InvalidMinHeight)?;
    if value == 0 {
        return Err(ProfileDraftError::InvalidMinHeight);
    }
    Ok(Some(value))
}

/// Validate a draft and write it into `profiles`, creating a new profile or
/// updating the profile at `editing_index` while preserving its overrides.
pub(crate) fn apply_profile_draft(
    profiles: &mut Vec<PlaybackProfile>,
    editing_index: Option<usize>,
    draft: &ProfileDraft,
) -> Result<String, ProfileDraftError> {
    let name = draft.name.trim().to_string();
    if name.is_empty() {
        return Err(ProfileDraftError::NameEmpty);
    }
    if profiles.iter().enumerate().any(|(index, profile)| {
        Some(index) != editing_index
            && lumina_core::config::profile_names_equal(&profile.name, &name)
    }) {
        return Err(ProfileDraftError::DuplicateName(name));
    }
    let min_height = parse_profile_min_height(&draft.min_height)?;
    let mut conditions = lumina_core::ProfileConditions {
        media_kind: draft.media_kind,
        path_patterns: parse_profile_path_patterns(&draft.path_patterns),
        min_height,
        hdr_only: draft.hdr_only,
        network_only: draft.network_only,
    };
    conditions.validate();
    let overrides = match editing_index {
        Some(index) => {
            let existing = profiles
                .get(index)
                .ok_or_else(|| ProfileDraftError::MissingProfile(name.clone()))?;
            existing.overrides.clone()
        }
        None => lumina_core::ProfileOverrides::default(),
    };
    let mut profile = PlaybackProfile::new(name, conditions, overrides);
    profile.validate();
    let saved_name = profile.name.clone();
    match editing_index {
        Some(index) => profiles[index] = profile,
        None => profiles.push(profile),
    }
    Ok(saved_name)
}

/// Remove the profile at `index`, returning whether a row was removed.
pub(crate) fn remove_profile_at(profiles: &mut Vec<PlaybackProfile>, index: usize) -> bool {
    if index < profiles.len() {
        profiles.remove(index);
        true
    } else {
        false
    }
}

pub(crate) fn render_profile_editor_panel(
    editor: &ProfileEditorDraft,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let kind_choices = [
        (None, Key::ProfileMediaAny),
        (Some(MediaKind::Video), Key::Video),
        (Some(MediaKind::Audio), Key::Audio),
    ];
    let kind_chips = kind_choices
        .into_iter()
        .enumerate()
        .map(|(index, (kind, key))| {
            let selected = editor.media_kind == kind;
            choice_button(
                ("profile-editor-kind", index),
                i18n::translate(locale, key),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal
                    && let Some(editor) = settings.profile_editor.as_mut()
                {
                    editor.media_kind = kind;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let title = if editor.editing_index.is_some() {
        i18n::translate(locale, Key::ProfileEditorEdit)
    } else {
        i18n::translate(locale, Key::ProfileEditorNew)
    };

    let field = |label: &str, input: &Entity<InputState>| -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(TEXT_MUTED)
                    .child(label.to_string()),
            )
            .child(Input::new(input).small().w_full().cleanable(true))
            .into_any_element()
    };

    let mut panel = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(10.))
        .rounded_md()
        .border_1()
        .border_color(palette.accent_border)
        .bg(hsla(0.0, 0.0, 1.0, 0.04))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(TEXT)
                .child(title),
        )
        .child(field(
            i18n::translate(locale, Key::ProfileNameLabel),
            &editor.name_input,
        ))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::ProfileConditions)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::ProfileMediaKind)),
                )
                .children(kind_chips),
        )
        .child(field(
            i18n::translate(locale, Key::ProfilePathPatterns),
            &editor.path_patterns_input,
        ))
        .child(
            div()
                .text_size(px(10.))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::ProfilePathPatternsHint)),
        )
        .child(field(
            i18n::translate(locale, Key::ProfileMinHeight),
            &editor.min_height_input,
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::ProfileHdrOnly)),
                        )
                        .child(
                            Switch::new("profile-editor-hdr-only")
                                .checked(editor.hdr_only)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal
                                        && let Some(editor) = settings.profile_editor.as_mut()
                                    {
                                        editor.hdr_only = *checked;
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::ProfileNetworkOnly)),
                        )
                        .child(
                            Switch::new("profile-editor-network-only")
                                .checked(editor.network_only)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal
                                        && let Some(editor) = settings.profile_editor.as_mut()
                                    {
                                        editor.network_only = *checked;
                                    }
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(
            div()
                .text_size(px(10.))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::ProfileConditionsHint)),
        );
    if editor.editing_index.is_some() {
        panel = panel.child(
            div()
                .text_size(px(10.))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::ProfileOverridesKept)),
        );
    }
    if let Some(error) = &editor.error {
        panel = panel.child(
            div()
                .text_size(px(10.5))
                .text_color(DANGER)
                .child(error.clone()),
        );
    }
    panel
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(div().ml_auto())
                .child(
                    modal_button(
                        "profile-editor-cancel",
                        i18n::translate(locale, Key::Cancel),
                        false,
                        palette,
                    )
                    .h(px(24.))
                    .px(px(8.))
                    .text_size(px(10.5))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.cancel_profile_editor(cx);
                    })),
                )
                .child(
                    modal_button(
                        "profile-editor-save",
                        i18n::translate(locale, Key::Save),
                        true,
                        palette,
                    )
                    .h(px(24.))
                    .px(px(8.))
                    .text_size(px(10.5))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.save_profile_editor(cx);
                    })),
                ),
        )
        .into_any_element()
}

impl PlayerView {
    pub(crate) fn open_profile_editor(
        &mut self,
        window: &mut Window,
        editing_index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
            return;
        };
        let draft = ProfileDraft::from_profile(
            editing_index.and_then(|index| settings.profiles.get(index)),
        );
        let name_placeholder = i18n::translate(locale, Key::SaveProfilePlaceholder).to_string();
        let path_placeholder =
            i18n::translate(locale, Key::ProfilePathPatternsPlaceholder).to_string();
        let height_placeholder =
            i18n::translate(locale, Key::ProfileMinHeightPlaceholder).to_string();
        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(name_placeholder)
                .default_value(draft.name)
        });
        let path_patterns_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(path_placeholder)
                .default_value(draft.path_patterns)
        });
        let min_height_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(height_placeholder)
                .default_value(draft.min_height)
        });
        let mut subscriptions = Vec::new();
        for input in [&name_input, &path_patterns_input, &min_height_input] {
            subscriptions.push(cx.subscribe(input, |_this, _, _: &InputEvent, cx| cx.notify()));
        }
        settings.profile_editor = Some(ProfileEditorDraft {
            editing_index,
            name_input: name_input.clone(),
            path_patterns_input,
            min_height_input,
            media_kind: draft.media_kind,
            hdr_only: draft.hdr_only,
            network_only: draft.network_only,
            error: None,
            _subscriptions: subscriptions,
        });
        name_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn cancel_profile_editor(&mut self, cx: &mut Context<Self>) {
        if let Some(Modal::Settings(settings)) = &mut self.modal {
            settings.profile_editor = None;
        }
        cx.notify();
    }

    pub(crate) fn save_profile_editor(&mut self, cx: &mut Context<Self>) {
        let locale = self.locale;
        let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
            return;
        };
        let Some(editor) = settings.profile_editor.as_ref() else {
            return;
        };
        let draft = ProfileDraft {
            name: editor.name_input.read(cx).value().to_string(),
            media_kind: editor.media_kind,
            path_patterns: editor.path_patterns_input.read(cx).value().to_string(),
            min_height: editor.min_height_input.read(cx).value().to_string(),
            hdr_only: editor.hdr_only,
            network_only: editor.network_only,
        };
        let editing_index = editor.editing_index;
        let mut profiles = settings.profiles.clone();
        let saved_name = match apply_profile_draft(&mut profiles, editing_index, &draft) {
            Ok(name) => name,
            Err(error) => {
                if let Some(Modal::Settings(settings)) = &mut self.modal
                    && let Some(editor) = settings.profile_editor.as_mut()
                {
                    editor.error = Some(error.message(locale));
                }
                cx.notify();
                return;
            }
        };
        match self.persist_profiles(profiles) {
            Ok(events) => {
                if let Some(Modal::Settings(settings)) = &mut self.modal {
                    settings.profiles = self.controller.config().profiles.clone();
                    settings.profile_editor = None;
                }
                self.apply_and_show(events, cx);
                let display = i18n::profile_name_label(locale, &saved_name);
                self.osd
                    .show(locale.fmt(Key::ProfileSaved, &[&display]), Instant::now());
                cx.notify();
            }
            Err(error) => {
                if let Some(Modal::Settings(settings)) = &mut self.modal
                    && let Some(editor) = settings.profile_editor.as_mut()
                {
                    editor.error = Some(locale.fmt(Key::FailedSaveSettings, &[&error]));
                }
                self.osd.show(
                    locale.fmt(Key::FailedSaveSettings, &[&error]),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
            }
        }
    }

    pub(crate) fn remove_profile_at(&mut self, index: usize, cx: &mut Context<Self>) {
        let locale = self.locale;
        let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
            return;
        };
        let mut profiles = settings.profiles.clone();
        let removed_name = profiles
            .get(index)
            .map(|profile| profile.name.clone())
            .unwrap_or_default();
        if !remove_profile_at(&mut profiles, index) {
            return;
        }
        match self.persist_profiles(profiles) {
            Ok(events) => {
                if let Some(Modal::Settings(settings)) = &mut self.modal {
                    settings.profiles = self.controller.config().profiles.clone();
                    settings.profile_editor = None;
                }
                self.apply_and_show(events, cx);
                let display = i18n::profile_name_label(locale, &removed_name);
                self.osd
                    .show(locale.fmt(Key::ProfileDeleted, &[&display]), Instant::now());
                cx.notify();
            }
            Err(error) => {
                self.osd.show(
                    locale.fmt(Key::FailedSaveSettings, &[&error]),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
            }
        }
    }

    fn persist_profiles(
        &mut self,
        profiles: Vec<PlaybackProfile>,
    ) -> Result<Vec<lumina_core::ControllerEvent>, String> {
        let mut next = self.controller.config().clone();
        next.profiles = profiles;
        next.validate_profile_names()
            .map_err(|error| error.to_string())?;
        self.controller
            .update_config(next)
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::{AudioEqPreset, ProfileConditions, ProfileOverrides};

    #[test]
    fn path_patterns_split_trim_and_dedupe_case_insensitively() {
        let patterns = parse_profile_path_patterns(
            " Anime , */Anime/*,\n[SubsPlease]\r\n, anime,, */ANIME/* ,\n",
        );
        assert_eq!(patterns, vec!["Anime", "*/Anime/*", "[SubsPlease]"]);
        assert!(parse_profile_path_patterns(" , \n , ").is_empty());
    }

    #[test]
    fn min_height_accepts_empty_and_positive_integers_only() {
        assert_eq!(parse_profile_min_height(""), Ok(None));
        assert_eq!(parse_profile_min_height("   "), Ok(None));
        assert_eq!(parse_profile_min_height(" 720 "), Ok(Some(720)));
        assert_eq!(parse_profile_min_height("2160"), Ok(Some(2160)));
        for invalid in [
            "0",
            "-1080",
            "+1080",
            "1080.5",
            "abc",
            "1080px",
            "99999999999999999999",
        ] {
            assert_eq!(
                parse_profile_min_height(invalid),
                Err(ProfileDraftError::InvalidMinHeight),
                "{invalid:?} should be rejected"
            );
        }
    }

    #[test]
    fn profile_draft_round_trip_creates_edits_deletes_and_preserves_overrides() {
        let mut profiles = Vec::new();
        let create = ProfileDraft {
            name: "  Anime  ".into(),
            media_kind: Some(MediaKind::Video),
            path_patterns: "anime, */Anime/*,\nANIME".into(),
            min_height: "1080".into(),
            hdr_only: true,
            network_only: false,
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, None, &create),
            Ok("Anime".to_string())
        );
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Anime");
        assert_eq!(profiles[0].conditions.media_kind, Some(MediaKind::Video));
        assert_eq!(
            profiles[0].conditions.path_patterns,
            vec!["anime".to_string(), "*/Anime/*".to_string()]
        );
        assert_eq!(profiles[0].conditions.min_height, Some(1080));
        assert!(profiles[0].conditions.hdr_only);
        assert!(profiles[0].overrides.is_empty());

        profiles[0].overrides = ProfileOverrides {
            speed: Some(1.25),
            eq_preset: Some(AudioEqPreset::Vocal),
            shaders: Some(vec!["/tmp/anime.glsl".into()]),
            ..ProfileOverrides::default()
        };
        let edit_from = ProfileDraft::from_profile(Some(&profiles[0]));
        assert_eq!(edit_from.name, "Anime");
        assert_eq!(edit_from.path_patterns, "anime, */Anime/*");
        assert_eq!(edit_from.min_height, "1080");
        let edit = ProfileDraft {
            name: " Anime HDR ".into(),
            media_kind: Some(MediaKind::Audio),
            path_patterns: "*.flac, *.FLAC, /music/*".into(),
            min_height: "".into(),
            hdr_only: false,
            network_only: true,
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &edit),
            Ok("Anime HDR".to_string())
        );
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Anime HDR");
        assert_eq!(profiles[0].conditions.media_kind, Some(MediaKind::Audio));
        assert_eq!(
            profiles[0].conditions.path_patterns,
            vec!["*.flac".to_string(), "/music/*".to_string()]
        );
        assert_eq!(profiles[0].conditions.min_height, None);
        assert!(!profiles[0].conditions.hdr_only);
        assert!(profiles[0].conditions.network_only);
        assert_eq!(profiles[0].overrides.speed, Some(1.25));
        assert_eq!(profiles[0].overrides.eq_preset, Some(AudioEqPreset::Vocal));
        assert_eq!(
            profiles[0].overrides.shaders,
            Some(vec!["/tmp/anime.glsl".to_string()])
        );

        let create_second = ProfileDraft {
            name: "Manual".into(),
            ..ProfileDraft::default()
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, None, &create_second),
            Ok("Manual".to_string())
        );
        assert_eq!(profiles.len(), 2);
        assert!(profiles[1].conditions == ProfileConditions::default());
        assert!(remove_profile_at(&mut profiles, 0));
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Manual");
        assert!(!remove_profile_at(&mut profiles, 5));
    }

    #[test]
    fn profile_draft_validation_rejects_invalid_names_duplicates_and_heights() {
        let mut profiles = vec![
            PlaybackProfile::new(
                "Anime",
                ProfileConditions::default(),
                ProfileOverrides::default(),
            ),
            PlaybackProfile::new(
                "Music",
                ProfileConditions::default(),
                ProfileOverrides::default(),
            ),
        ];
        let empty = ProfileDraft {
            name: "   ".into(),
            ..ProfileDraft::default()
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, None, &empty),
            Err(ProfileDraftError::NameEmpty)
        );

        let duplicate = ProfileDraft {
            name: " anime ".into(),
            ..ProfileDraft::default()
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, None, &duplicate),
            Err(ProfileDraftError::DuplicateName("anime".into()))
        );
        // Editing a profile may keep its own name (case-insensitively).
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &duplicate),
            Ok("anime".to_string())
        );
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(1), &duplicate),
            Err(ProfileDraftError::DuplicateName("anime".into()))
        );
        assert_eq!(profiles.len(), 2);

        let invalid_height = ProfileDraft {
            name: "New".into(),
            min_height: "0".into(),
            ..ProfileDraft::default()
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, None, &invalid_height),
            Err(ProfileDraftError::InvalidMinHeight)
        );
        let missing = ProfileDraft {
            name: "Ghost".into(),
            ..ProfileDraft::default()
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(9), &missing),
            Err(ProfileDraftError::MissingProfile("Ghost".into()))
        );
        assert_eq!(profiles.len(), 2);
        assert!(profiles.iter().all(|profile| profile.name != "Ghost"));
    }

    #[test]
    fn unicode_case_duplicate_profile_names_are_rejected() {
        let mut profiles = vec![PlaybackProfile::new(
            "Ä",
            ProfileConditions::default(),
            ProfileOverrides::default(),
        )];
        let duplicate = ProfileDraft {
            name: " ä ".into(),
            ..ProfileDraft::default()
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, None, &duplicate),
            Err(ProfileDraftError::DuplicateName("ä".into()))
        );
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Ä");
    }

    #[test]
    fn path_patterns_with_commas_and_backslashes_round_trip() {
        let patterns = vec![
            "/media/Movies, 2024/*".to_string(),
            r"C:\Media\Anime\*".to_string(),
            "plain".to_string(),
        ];
        let formatted = format_profile_path_patterns(&patterns);
        assert_eq!(
            formatted,
            r"/media/Movies\, 2024/*, C:\\Media\\Anime\\*, plain"
        );
        assert_eq!(parse_profile_path_patterns(&formatted), patterns);

        let mut profiles = Vec::new();
        let draft = ProfileDraft {
            name: "Comma".into(),
            path_patterns: formatted,
            ..ProfileDraft::default()
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, None, &draft),
            Ok("Comma".to_string())
        );
        assert_eq!(profiles[0].conditions.path_patterns, patterns);
        assert_eq!(
            ProfileDraft::from_profile(Some(&profiles[0])).path_patterns,
            r"/media/Movies\, 2024/*, C:\\Media\\Anime\\*, plain"
        );
    }
}
