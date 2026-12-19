//! Playback profile condition/override editor embedded in Settings → Playback.

use std::collections::HashSet;

use super::*;

/// Editable override state for a profile draft. Kept free of GPUI entities so
/// it can be validated and round-tripped in unit tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProfileOverridesDraft {
    pub hwdec: Option<HwDecMode>,
    pub deinterlace: Option<DeinterlaceMode>,
    pub tone_mapping: Option<ToneMappingMode>,
    pub deband: Option<bool>,
    pub interpolation: Option<bool>,
    pub shaders_override: bool,
    pub shaders: String,
    pub audio_normalization: Option<AudioNormalization>,
    pub eq_preset: Option<lumina_core::AudioEqPreset>,
    pub speed: String,
    pub chapter_skip_mode: Option<SkipChapterMode>,
    pub subtitle_scale: String,
    pub preferred_audio_langs_override: bool,
    pub preferred_audio_langs: String,
    pub preferred_subtitle_langs_override: bool,
    pub preferred_subtitle_langs: String,
}

impl ProfileOverridesDraft {
    pub(crate) fn from_overrides(overrides: Option<&lumina_core::ProfileOverrides>) -> Self {
        let Some(overrides) = overrides else {
            return Self::default();
        };
        Self {
            hwdec: overrides.hwdec,
            deinterlace: overrides.deinterlace,
            tone_mapping: overrides.tone_mapping,
            deband: overrides.deband,
            interpolation: overrides.interpolation,
            shaders_override: overrides.shaders.is_some(),
            shaders: overrides
                .shaders
                .as_ref()
                .map(|shaders| shaders.join("\n"))
                .unwrap_or_default(),
            audio_normalization: overrides.audio_normalization,
            eq_preset: overrides.eq_preset,
            speed: overrides
                .speed
                .map(|speed| speed.to_string())
                .unwrap_or_default(),
            chapter_skip_mode: overrides.chapter_skip_mode,
            subtitle_scale: overrides
                .subtitle_scale
                .map(|scale| scale.to_string())
                .unwrap_or_default(),
            preferred_audio_langs_override: overrides.preferred_audio_langs.is_some(),
            preferred_audio_langs: overrides.preferred_audio_langs.clone().unwrap_or_default(),
            preferred_subtitle_langs_override: overrides.preferred_subtitle_langs.is_some(),
            preferred_subtitle_langs: overrides
                .preferred_subtitle_langs
                .clone()
                .unwrap_or_default(),
        }
    }
}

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
    pub overrides: ProfileOverridesDraft,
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
            overrides: ProfileOverridesDraft::from_overrides(Some(&profile.overrides)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProfileDraftError {
    NameEmpty,
    DuplicateName(String),
    InvalidMinHeight,
    InvalidSpeed,
    InvalidSubtitleScale,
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
            Self::InvalidSpeed => i18n::translate(locale, Key::ProfileSpeedInvalid).to_string(),
            Self::InvalidSubtitleScale => {
                i18n::translate(locale, Key::ProfileSubtitleScaleInvalid).to_string()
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
    pub overrides: ProfileOverridesDraft,
    pub speed_input: Entity<InputState>,
    pub subtitle_scale_input: Entity<InputState>,
    pub shaders_input: Entity<TextareaState>,
    pub preferred_audio_langs_input: Entity<InputState>,
    pub preferred_subtitle_langs_input: Entity<InputState>,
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

/// Parse an optional finite speed multiplier. Empty input inherits the base
/// speed; out-of-range values are clamped later by `ProfileOverrides::validate`.
pub(crate) fn parse_profile_speed(raw: &str) -> Result<Option<f64>, ProfileDraftError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: f64 = trimmed
        .parse()
        .map_err(|_| ProfileDraftError::InvalidSpeed)?;
    if !value.is_finite() {
        return Err(ProfileDraftError::InvalidSpeed);
    }
    Ok(Some(value))
}

/// Parse an optional finite subtitle scale. Empty input inherits the base scale.
pub(crate) fn parse_profile_subtitle_scale(raw: &str) -> Result<Option<f32>, ProfileDraftError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: f32 = trimmed
        .parse()
        .map_err(|_| ProfileDraftError::InvalidSubtitleScale)?;
    if !value.is_finite() {
        return Err(ProfileDraftError::InvalidSubtitleScale);
    }
    Ok(Some(value))
}

/// Split newline-separated shader paths, trimming blanks and preserving order.
/// Invalid, duplicate and empty entries are filtered by
/// `ProfileOverrides::validate`.
pub(crate) fn parse_profile_shaders(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Apply override edits on top of the profile's existing overrides so fields
/// not touched by the UI (including future/advanced fields) survive intact.
pub(crate) fn apply_profile_overrides_draft(
    base: &lumina_core::ProfileOverrides,
    draft: &ProfileOverridesDraft,
) -> Result<lumina_core::ProfileOverrides, ProfileDraftError> {
    let mut overrides = base.clone();
    overrides.hwdec = draft.hwdec;
    overrides.deinterlace = draft.deinterlace;
    overrides.tone_mapping = draft.tone_mapping;
    overrides.deband = draft.deband;
    overrides.interpolation = draft.interpolation;
    overrides.shaders = draft
        .shaders_override
        .then(|| parse_profile_shaders(&draft.shaders));
    overrides.audio_normalization = draft.audio_normalization;
    overrides.eq_preset = draft.eq_preset;
    overrides.speed = parse_profile_speed(&draft.speed)?;
    overrides.chapter_skip_mode = draft.chapter_skip_mode;
    overrides.subtitle_scale = parse_profile_subtitle_scale(&draft.subtitle_scale)?;
    overrides.preferred_audio_langs = draft
        .preferred_audio_langs_override
        .then(|| draft.preferred_audio_langs.trim().to_string());
    overrides.preferred_subtitle_langs = draft
        .preferred_subtitle_langs_override
        .then(|| draft.preferred_subtitle_langs.trim().to_string());
    Ok(overrides)
}

/// True when another profile already uses `name` (Unicode-aware,
/// case-insensitive, ignoring `exclude`).
pub(crate) fn profile_name_taken(
    profiles: &[PlaybackProfile],
    name: &str,
    exclude: Option<usize>,
) -> bool {
    profiles.iter().enumerate().any(|(index, profile)| {
        Some(index) != exclude && lumina_core::config::profile_names_equal(&profile.name, name)
    })
}

/// Validate a draft and write it into `profiles`, creating a new profile or
/// updating the profile at `editing_index`.
pub(crate) fn apply_profile_draft(
    profiles: &mut Vec<PlaybackProfile>,
    editing_index: Option<usize>,
    draft: &ProfileDraft,
) -> Result<String, ProfileDraftError> {
    let name = draft.name.trim().to_string();
    if name.is_empty() {
        return Err(ProfileDraftError::NameEmpty);
    }
    if profile_name_taken(profiles, &name, editing_index) {
        return Err(ProfileDraftError::DuplicateName(name));
    }
    let min_height = parse_profile_min_height(&draft.min_height)?;
    let base_overrides = match editing_index {
        Some(index) => profiles
            .get(index)
            .map(|profile| profile.overrides.clone())
            .ok_or_else(|| ProfileDraftError::MissingProfile(name.clone()))?,
        None => lumina_core::ProfileOverrides::default(),
    };
    let overrides = apply_profile_overrides_draft(&base_overrides, &draft.overrides)?;
    let mut conditions = lumina_core::ProfileConditions {
        media_kind: draft.media_kind,
        path_patterns: parse_profile_path_patterns(&draft.path_patterns),
        min_height,
        hdr_only: draft.hdr_only,
        network_only: draft.network_only,
    };
    conditions.validate();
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

/// Move the profile at `index` by `delta` positions, returning its new index.
pub(crate) fn move_profile_in_place(
    profiles: &mut [PlaybackProfile],
    index: usize,
    delta: isize,
) -> Option<usize> {
    if index >= profiles.len() {
        return None;
    }
    let target = index.checked_add_signed(delta)?;
    if target >= profiles.len() || target == index {
        return None;
    }
    profiles.swap(index, target);
    Some(target)
}

/// Remap an open editor's profile index after a move from `from` to `to`.
pub(crate) fn remap_profile_index_after_move(
    editing_index: Option<usize>,
    from: usize,
    to: usize,
) -> Option<usize> {
    editing_index.map(|index| {
        if index == from {
            to
        } else if from < to && index > from && index <= to {
            index - 1
        } else if to < from && index >= to && index < from {
            index + 1
        } else {
            index
        }
    })
}

/// Duplicate the profile at `index` with a unique "Copy" name, returning the
/// new profile's index and name.
pub(crate) fn duplicate_profile_at(
    profiles: &mut Vec<PlaybackProfile>,
    index: usize,
) -> Option<(usize, String)> {
    let source = profiles.get(index)?.clone();
    let base = source.name.trim();
    let base = if base.is_empty() { "Profile" } else { base };
    let mut candidate = format!("{base} Copy");
    let mut suffix = 2usize;
    while profile_name_taken(profiles, &candidate, None) {
        candidate = format!("{base} Copy {suffix}");
        suffix += 1;
    }
    let mut copy = source;
    copy.name = candidate;
    copy.validate();
    let name = copy.name.clone();
    profiles.push(copy);
    Some((profiles.len() - 1, name))
}

fn hwdec_label(locale: Locale, mode: HwDecMode) -> &'static str {
    match mode {
        HwDecMode::AutoSafe => i18n::translate(locale, Key::AutoSafe),
        HwDecMode::VaApi => i18n::translate(locale, Key::VaApi),
        HwDecMode::NvDec => i18n::translate(locale, Key::NvDec),
        HwDecMode::Vulkan => i18n::translate(locale, Key::VulkanVideo),
        HwDecMode::VideoToolbox => i18n::translate(locale, Key::VideoToolbox),
        HwDecMode::D3d11va => i18n::translate(locale, Key::D3d11va),
        HwDecMode::Off => i18n::translate(locale, Key::Software),
    }
}

/// Profile hwdec choices: inherit plus only modes supported by the active backend.
fn profile_hwdec_choices(
    capabilities: &HwDecCapabilities,
    locale: Locale,
) -> Vec<(Option<HwDecMode>, &'static str)> {
    let inherit = i18n::translate(locale, Key::ProfileInherit);
    std::iter::once((None, inherit))
        .chain(
            capabilities
                .effective_modes()
                .into_iter()
                .map(|mode| (Some(mode), hwdec_label(locale, mode))),
        )
        .collect()
}

fn override_option_row<T>(
    id: &'static str,
    label: String,
    current: Option<T>,
    choices: Vec<(Option<T>, &'static str)>,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
    apply: impl Fn(&mut ProfileOverridesDraft, Option<T>) + Copy + 'static,
) -> AnyElement
where
    T: Copy + PartialEq + 'static,
{
    let chips = choices
        .into_iter()
        .enumerate()
        .map(|(index, (value, text))| {
            let selected = current == value;
            choice_button((id, index), text, selected, palette)
                .h(px(22.))
                .px(px(7.))
                .text_size(px(10.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal
                        && let Some(editor) = settings.profile_editor.as_mut()
                    {
                        apply(&mut editor.overrides, value);
                    }
                    cx.notify();
                }))
        })
        .collect::<Vec<_>>();
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(label),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(4.))
                .children(chips),
        )
        .into_any_element()
}

fn override_toggle_row(
    id: &'static str,
    label: String,
    active: bool,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
    apply: impl Fn(&mut ProfileOverridesDraft, bool) + Copy + 'static,
) -> AnyElement {
    let inherit_apply = apply;
    let override_apply = apply;
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(label),
        )
        .child(
            choice_button(
                (id, 0usize),
                i18n::translate(locale, Key::ProfileInherit),
                !active,
                palette,
            )
            .h(px(22.))
            .px(px(7.))
            .text_size(px(10.))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal
                    && let Some(editor) = settings.profile_editor.as_mut()
                {
                    inherit_apply(&mut editor.overrides, false);
                }
                cx.notify();
            })),
        )
        .child(
            choice_button(
                (id, 1usize),
                i18n::translate(locale, Key::ProfileOverride),
                active,
                palette,
            )
            .h(px(22.))
            .px(px(7.))
            .text_size(px(10.))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal
                    && let Some(editor) = settings.profile_editor.as_mut()
                {
                    override_apply(&mut editor.overrides, true);
                }
                cx.notify();
            })),
        )
        .into_any_element()
}

pub(crate) fn render_profile_editor_panel(
    editor: &ProfileEditorDraft,
    locale: Locale,
    palette: UiPalette,
    hwdec_capabilities: &HwDecCapabilities,
    playback_capabilities: &PlaybackCapabilities,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let supported = |feature: BackendFeature| {
        capabilities::supports_feature_with_parity(playback_capabilities, None, feature)
    };
    let deinterlace_supported = supported(BackendFeature::Deinterlace);
    let tone_mapping_supported = supported(BackendFeature::ToneMapping);
    let deband_supported = supported(BackendFeature::Deband);
    let interpolation_supported = supported(BackendFeature::Interpolation);
    let shaders_supported = supported(BackendFeature::GlslShaders);
    let normalization_supported = supported(BackendFeature::AudioNormalization);
    let equalizer_supported = supported(BackendFeature::AudioEqualizer);
    let chapters_supported = supported(BackendFeature::Chapters);
    let subtitle_style_supported = supported(BackendFeature::SubtitleStyle);
    let preferred_languages_supported = supported(BackendFeature::PreferredLanguages);
    let profile_override_notices = capabilities::degrade_keys_for_missing_features(
        playback_capabilities,
        &[
            BackendFeature::Deinterlace,
            BackendFeature::ToneMapping,
            BackendFeature::Deband,
            BackendFeature::Interpolation,
            BackendFeature::GlslShaders,
            BackendFeature::AudioNormalization,
            BackendFeature::AudioEqualizer,
            BackendFeature::Chapters,
            BackendFeature::SubtitleStyle,
            BackendFeature::PreferredLanguages,
        ],
    );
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

    let input_only = |input: &Entity<InputState>| -> AnyElement {
        div()
            .child(Input::new(input).small().w_full().cleanable(true))
            .into_any_element()
    };

    let inherit = i18n::translate(locale, Key::ProfileInherit);
    let hwdec_choices = profile_hwdec_choices(hwdec_capabilities, locale);
    let deinterlace_choices = std::iter::once((None, inherit))
        .chain(
            DeinterlaceMode::ALL
                .into_iter()
                .map(|mode| (Some(mode), i18n::deinterlace_label(locale, mode))),
        )
        .collect::<Vec<_>>();
    let tone_mapping_choices = std::iter::once((None, inherit))
        .chain(
            ToneMappingMode::ALL
                .into_iter()
                .map(|mode| (Some(mode), i18n::tone_mapping_label(locale, mode))),
        )
        .collect::<Vec<_>>();
    let bool_choices = vec![
        (None, inherit),
        (Some(true), i18n::translate(locale, Key::On)),
        (Some(false), i18n::translate(locale, Key::Off)),
    ];
    let audio_norm_choices = std::iter::once((None, inherit))
        .chain(
            AudioNormalization::ALL
                .into_iter()
                .map(|mode| (Some(mode), i18n::audio_norm_label(locale, mode))),
        )
        .collect::<Vec<_>>();
    let eq_preset_choices = std::iter::once((None, inherit))
        .chain(
            lumina_core::AudioEqPreset::ALL
                .into_iter()
                .map(|preset| (Some(preset), i18n::eq_preset_label(locale, preset))),
        )
        .collect::<Vec<_>>();
    let chapter_skip_choices = std::iter::once((None, inherit))
        .chain(
            SkipChapterMode::ALL
                .into_iter()
                .map(|mode| (Some(mode), i18n::skip_chapter_mode_label(locale, mode))),
        )
        .collect::<Vec<_>>();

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
        );
    if let Some(index) = editor.editing_index {
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(
                    modal_button(
                        ("profile-editor-move-up", index),
                        i18n::translate(locale, Key::ProfileMoveUp),
                        false,
                        palette,
                    )
                    .h(px(22.))
                    .px(px(6.))
                    .text_size(px(10.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.move_profile_up(index, cx);
                    })),
                )
                .child(
                    modal_button(
                        ("profile-editor-move-down", index),
                        i18n::translate(locale, Key::ProfileMoveDown),
                        false,
                        palette,
                    )
                    .h(px(22.))
                    .px(px(6.))
                    .text_size(px(10.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.move_profile_down(index, cx);
                    })),
                )
                .child(
                    modal_button(
                        ("profile-editor-duplicate", index),
                        i18n::translate(locale, Key::ProfileDuplicate),
                        false,
                        palette,
                    )
                    .h(px(22.))
                    .px(px(6.))
                    .text_size(px(10.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.duplicate_profile(index, cx);
                    })),
                ),
        );
    }
    panel = panel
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
        )
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::ProfileOverrides)),
        )
        .child(
            div()
                .text_size(px(10.))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::ProfileOverridesHint)),
        )
        .when(!profile_override_notices.is_empty(), |panel| {
            panel.child(
                div().flex().flex_col().gap(px(4.)).children(
                    profile_override_notices
                        .iter()
                        .map(|key| capability_hint(locale, *key)),
                ),
            )
        })
        .child(override_option_row(
            "profile-editor-hwdec",
            i18n::translate(locale, Key::InfoHwDec).to_string(),
            editor.overrides.hwdec,
            hwdec_choices,
            palette,
            cx,
            |draft, value| draft.hwdec = value,
        ))
        .when(deinterlace_supported, |panel| {
            panel.child(override_option_row(
                "profile-editor-deinterlace",
                i18n::translate(locale, Key::Deinterlace).to_string(),
                editor.overrides.deinterlace,
                deinterlace_choices,
                palette,
                cx,
                |draft, value| draft.deinterlace = value,
            ))
        })
        .when(tone_mapping_supported, |panel| {
            panel.child(override_option_row(
                "profile-editor-tone-mapping",
                i18n::translate(locale, Key::HdrToneMapping).to_string(),
                editor.overrides.tone_mapping,
                tone_mapping_choices,
                palette,
                cx,
                |draft, value| draft.tone_mapping = value,
            ))
        })
        .when(deband_supported, |panel| {
            panel.child(override_option_row(
                "profile-editor-deband",
                i18n::translate(locale, Key::Debanding).to_string(),
                editor.overrides.deband,
                bool_choices.clone(),
                palette,
                cx,
                |draft, value| draft.deband = value,
            ))
        })
        .when(interpolation_supported, |panel| {
            panel.child(override_option_row(
                "profile-editor-interpolation",
                i18n::translate(locale, Key::MotionInterpolation).to_string(),
                editor.overrides.interpolation,
                bool_choices,
                palette,
                cx,
                |draft, value| draft.interpolation = value,
            ))
        })
        .when(shaders_supported, |panel| {
            panel
                .child(override_toggle_row(
                    "profile-editor-shaders-override",
                    i18n::translate(locale, Key::ProfileShaders).to_string(),
                    editor.overrides.shaders_override,
                    locale,
                    palette,
                    cx,
                    |draft, value| draft.shaders_override = value,
                ))
                .when(editor.overrides.shaders_override, |panel| {
                    panel.child(Textarea::new(&editor.shaders_input).w_full())
                })
        })
        .when(normalization_supported, |panel| {
            panel.child(override_option_row(
                "profile-editor-audio-norm",
                i18n::translate(locale, Key::AudioNormalization).to_string(),
                editor.overrides.audio_normalization,
                audio_norm_choices,
                palette,
                cx,
                |draft, value| draft.audio_normalization = value,
            ))
        })
        .when(equalizer_supported, |panel| {
            panel.child(override_option_row(
                "profile-editor-eq-preset",
                i18n::translate(locale, Key::InfoEqualizer).to_string(),
                editor.overrides.eq_preset,
                eq_preset_choices,
                palette,
                cx,
                |draft, value| draft.eq_preset = value,
            ))
        })
        .child(field(
            i18n::translate(locale, Key::ProfileSpeed),
            &editor.speed_input,
        ))
        .when(chapters_supported, |panel| {
            panel.child(override_option_row(
                "profile-editor-chapter-skip",
                i18n::translate(locale, Key::SettingsChapterSkip).to_string(),
                editor.overrides.chapter_skip_mode,
                chapter_skip_choices,
                palette,
                cx,
                |draft, value| draft.chapter_skip_mode = value,
            ))
        })
        .when(subtitle_style_supported, |panel| {
            panel.child(field(
                i18n::translate(locale, Key::ProfileSubtitleScale),
                &editor.subtitle_scale_input,
            ))
        })
        .when(preferred_languages_supported, |panel| {
            panel
                .child(override_toggle_row(
                    "profile-editor-preferred-audio-override",
                    i18n::translate(locale, Key::ProfilePreferredAudioLangs).to_string(),
                    editor.overrides.preferred_audio_langs_override,
                    locale,
                    palette,
                    cx,
                    |draft, value| draft.preferred_audio_langs_override = value,
                ))
                .when(editor.overrides.preferred_audio_langs_override, |panel| {
                    panel.child(input_only(&editor.preferred_audio_langs_input))
                })
                .child(override_toggle_row(
                    "profile-editor-preferred-subtitle-override",
                    i18n::translate(locale, Key::ProfilePreferredSubtitleLangs).to_string(),
                    editor.overrides.preferred_subtitle_langs_override,
                    locale,
                    palette,
                    cx,
                    |draft, value| draft.preferred_subtitle_langs_override = value,
                ))
                .when(
                    editor.overrides.preferred_subtitle_langs_override,
                    |panel| panel.child(input_only(&editor.preferred_subtitle_langs_input)),
                )
        });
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
        let hwdec_capabilities = self.controller.snapshot().hwdec_capabilities.clone();
        let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
            return;
        };
        let mut draft = ProfileDraft::from_profile(
            editing_index.and_then(|index| settings.profiles.get(index)),
        );
        if let Some(mode) = draft.overrides.hwdec {
            draft.overrides.hwdec = Some(hwdec_capabilities.resolve(mode));
        }
        let name_placeholder = i18n::translate(locale, Key::SaveProfilePlaceholder).to_string();
        let path_placeholder =
            i18n::translate(locale, Key::ProfilePathPatternsPlaceholder).to_string();
        let height_placeholder =
            i18n::translate(locale, Key::ProfileMinHeightPlaceholder).to_string();
        let speed_placeholder = i18n::translate(locale, Key::ProfileSpeedPlaceholder).to_string();
        let subtitle_scale_placeholder =
            i18n::translate(locale, Key::ProfileSubtitleScalePlaceholder).to_string();
        let shaders_placeholder =
            i18n::translate(locale, Key::ProfileShadersPlaceholder).to_string();
        let langs_placeholder =
            i18n::translate(locale, Key::ProfilePreferredLangsPlaceholder).to_string();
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
        let speed_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(speed_placeholder)
                .default_value(draft.overrides.speed.clone())
        });
        let subtitle_scale_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(subtitle_scale_placeholder)
                .default_value(draft.overrides.subtitle_scale.clone())
        });
        let shaders_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder(shaders_placeholder)
                .default_value(draft.overrides.shaders.clone())
        });
        let preferred_audio_langs_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(langs_placeholder.clone())
                .default_value(draft.overrides.preferred_audio_langs.clone())
        });
        let preferred_subtitle_langs_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(langs_placeholder)
                .default_value(draft.overrides.preferred_subtitle_langs.clone())
        });
        let mut subscriptions = Vec::new();
        for input in [
            &name_input,
            &path_patterns_input,
            &min_height_input,
            &speed_input,
            &subtitle_scale_input,
            &preferred_audio_langs_input,
            &preferred_subtitle_langs_input,
        ] {
            subscriptions.push(cx.subscribe(input, |_this, _, _: &InputEvent, cx| cx.notify()));
        }
        subscriptions
            .push(cx.subscribe(&shaders_input, |_this, _, _: &InputEvent, cx| cx.notify()));
        settings.profile_editor = Some(ProfileEditorDraft {
            editing_index,
            name_input: name_input.clone(),
            path_patterns_input,
            min_height_input,
            media_kind: draft.media_kind,
            hdr_only: draft.hdr_only,
            network_only: draft.network_only,
            overrides: draft.overrides,
            speed_input,
            subtitle_scale_input,
            shaders_input,
            preferred_audio_langs_input,
            preferred_subtitle_langs_input,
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
        let mut overrides = editor.overrides.clone();
        overrides.speed = editor.speed_input.read(cx).value().to_string();
        overrides.subtitle_scale = editor.subtitle_scale_input.read(cx).value().to_string();
        overrides.shaders = editor.shaders_input.read(cx).value().to_string();
        overrides.preferred_audio_langs = editor
            .preferred_audio_langs_input
            .read(cx)
            .value()
            .to_string();
        overrides.preferred_subtitle_langs = editor
            .preferred_subtitle_langs_input
            .read(cx)
            .value()
            .to_string();
        let draft = ProfileDraft {
            name: editor.name_input.read(cx).value().to_string(),
            media_kind: editor.media_kind,
            path_patterns: editor.path_patterns_input.read(cx).value().to_string(),
            min_height: editor.min_height_input.read(cx).value().to_string(),
            hdr_only: editor.hdr_only,
            network_only: editor.network_only,
            overrides,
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

    pub(crate) fn move_profile_up(&mut self, index: usize, cx: &mut Context<Self>) {
        self.move_profile(index, -1, cx);
    }

    pub(crate) fn move_profile_down(&mut self, index: usize, cx: &mut Context<Self>) {
        self.move_profile(index, 1, cx);
    }

    fn move_profile(&mut self, index: usize, delta: isize, cx: &mut Context<Self>) {
        let locale = self.locale;
        let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
            return;
        };
        let mut profiles = settings.profiles.clone();
        let Some(new_index) = move_profile_in_place(&mut profiles, index, delta) else {
            return;
        };
        match self.persist_profiles(profiles) {
            Ok(events) => {
                if let Some(Modal::Settings(settings)) = &mut self.modal {
                    settings.profiles = self.controller.config().profiles.clone();
                    if let Some(editor) = settings.profile_editor.as_mut() {
                        editor.editing_index =
                            remap_profile_index_after_move(editor.editing_index, index, new_index);
                    }
                }
                self.apply_and_show(events, cx);
                self.osd.show(
                    i18n::translate(locale, Key::ProfileOrderUpdated),
                    Instant::now(),
                );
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

    pub(crate) fn duplicate_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        let locale = self.locale;
        let Some(Modal::Settings(settings)) = self.modal.as_ref() else {
            return;
        };
        let mut profiles = settings.profiles.clone();
        let Some((_, name)) = duplicate_profile_at(&mut profiles, index) else {
            return;
        };
        match self.persist_profiles(profiles) {
            Ok(events) => {
                if let Some(Modal::Settings(settings)) = &mut self.modal {
                    settings.profiles = self.controller.config().profiles.clone();
                }
                self.apply_and_show(events, cx);
                let display = i18n::profile_name_label(locale, &name);
                self.osd.show(
                    locale.fmt(Key::ProfileDuplicated, &[&display]),
                    Instant::now(),
                );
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
    use lumina_core::{
        AudioEqPreset, AudioNormalization, DeinterlaceMode, HwDecMode, ProfileConditions,
        ProfileMatchContext, ProfileOverrides, SkipChapterMode, ToneMappingMode,
        best_matching_profile_index,
    };

    #[test]
    fn profile_hwdec_choices_filter_by_capabilities_and_fallback_to_all() {
        let macos = lumina_core::HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off],
        };
        let choices = profile_hwdec_choices(&macos, Locale::En);
        assert_eq!(
            choices.iter().map(|(mode, _)| *mode).collect::<Vec<_>>(),
            vec![
                None,
                Some(HwDecMode::AutoSafe),
                Some(HwDecMode::VideoToolbox),
                Some(HwDecMode::Off)
            ]
        );

        let legacy = profile_hwdec_choices(&lumina_core::HwDecCapabilities::default(), Locale::En);
        assert_eq!(legacy.len(), HwDecMode::ALL.len() + 1);
        assert_eq!(legacy[0].0, None);
        assert!(
            HwDecMode::ALL
                .iter()
                .all(|mode| { legacy.iter().any(|(choice, _)| *choice == Some(*mode)) })
        );
    }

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
            overrides: ProfileOverridesDraft::default(),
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
        let mut edit = edit_from.clone();
        edit.name = " Anime HDR ".into();
        edit.media_kind = Some(MediaKind::Audio);
        edit.path_patterns = "*.flac, *.FLAC, /music/*".into();
        edit.min_height = "".into();
        edit.hdr_only = false;
        edit.network_only = true;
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
    fn profile_overrides_draft_round_trips_all_fields_and_explicit_empties() {
        let original = ProfileOverrides {
            hwdec: Some(HwDecMode::NvDec),
            deinterlace: Some(DeinterlaceMode::Auto),
            tone_mapping: Some(ToneMappingMode::Spline),
            deband: Some(true),
            interpolation: Some(false),
            shaders: Some(vec!["/tmp/a.glsl".into(), "/tmp/b.hook".into()]),
            audio_normalization: Some(AudioNormalization::EbuR128),
            eq_preset: Some(AudioEqPreset::Vocal),
            speed: Some(1.25),
            chapter_skip_mode: Some(SkipChapterMode::AutoSkip),
            subtitle_scale: Some(1.2),
            preferred_audio_langs: Some("ja,zh".into()),
            preferred_subtitle_langs: Some("zh,chs".into()),
        };
        let profile = PlaybackProfile::new("Full", ProfileConditions::default(), original.clone());
        let mut profiles = vec![profile.clone()];
        let draft = ProfileDraft::from_profile(Some(&profile));
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &draft),
            Ok("Full".to_string())
        );
        assert_eq!(profiles[0].overrides, original);

        let explicit_empty = ProfileOverrides {
            shaders: Some(Vec::new()),
            preferred_audio_langs: Some(String::new()),
            preferred_subtitle_langs: Some(String::new()),
            ..ProfileOverrides::default()
        };
        let profile = PlaybackProfile::new(
            "Empty",
            ProfileConditions::default(),
            explicit_empty.clone(),
        );
        let mut profiles = vec![profile.clone()];
        let draft = ProfileDraft::from_profile(Some(&profile));
        assert!(draft.overrides.shaders_override);
        assert!(draft.overrides.preferred_audio_langs_override);
        assert!(draft.overrides.preferred_subtitle_langs_override);
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &draft),
            Ok("Empty".to_string())
        );
        assert_eq!(profiles[0].overrides, explicit_empty);

        let mut create = ProfileDraft {
            name: "New".into(),
            ..ProfileDraft::default()
        };
        create.overrides.speed = " 1.5 ".into();
        create.overrides.eq_preset = Some(AudioEqPreset::Cinema);
        create.overrides.shaders_override = true;
        create.overrides.shaders = " /tmp/a.glsl \n/tmp/a.glsl\n/tmp/bad.txt\n/tmp/b.hook ".into();
        create.overrides.preferred_audio_langs_override = true;
        create.overrides.preferred_audio_langs = " JA, zh,ja ".into();
        let mut new_profiles = Vec::new();
        assert_eq!(
            apply_profile_draft(&mut new_profiles, None, &create),
            Ok("New".to_string())
        );
        assert_eq!(new_profiles[0].overrides.speed, Some(1.5));
        assert_eq!(
            new_profiles[0].overrides.eq_preset,
            Some(AudioEqPreset::Cinema)
        );
        assert_eq!(
            new_profiles[0].overrides.shaders,
            Some(vec!["/tmp/a.glsl".to_string(), "/tmp/b.hook".to_string()])
        );
        assert_eq!(
            new_profiles[0].overrides.preferred_audio_langs.as_deref(),
            Some("ja,zh")
        );
        assert_eq!(new_profiles[0].overrides.preferred_subtitle_langs, None);
    }

    #[test]
    fn profile_overrides_draft_validates_numbers_and_clamps_like_config() {
        let mut profiles = vec![PlaybackProfile::new(
            "Clamp",
            ProfileConditions::default(),
            ProfileOverrides::default(),
        )];
        let mut draft = ProfileDraft::from_profile(Some(&profiles[0]));
        draft.overrides.speed = "99".into();
        draft.overrides.subtitle_scale = "9".into();
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &draft),
            Ok("Clamp".to_string())
        );
        assert_eq!(profiles[0].overrides.speed, Some(4.0));
        assert_eq!(profiles[0].overrides.subtitle_scale, Some(2.5));

        let mut cleared = draft.clone();
        cleared.overrides.speed = "  ".into();
        cleared.overrides.subtitle_scale = "".into();
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &cleared),
            Ok("Clamp".to_string())
        );
        assert_eq!(profiles[0].overrides.speed, None);
        assert_eq!(profiles[0].overrides.subtitle_scale, None);

        for (raw, error) in [
            ("abc", ProfileDraftError::InvalidSpeed),
            ("NaN", ProfileDraftError::InvalidSpeed),
            ("inf", ProfileDraftError::InvalidSpeed),
        ] {
            let mut invalid = draft.clone();
            invalid.overrides.speed = raw.into();
            assert_eq!(
                apply_profile_draft(&mut profiles, Some(0), &invalid),
                Err(error)
            );
        }
        for raw in ["abc", "NaN", "inf"] {
            let mut invalid = draft.clone();
            invalid.overrides.subtitle_scale = raw.into();
            assert_eq!(
                apply_profile_draft(&mut profiles, Some(0), &invalid),
                Err(ProfileDraftError::InvalidSubtitleScale)
            );
        }
    }

    #[test]
    fn profile_draft_validation_rejects_invalid_names_duplicates_and_heights() {
        let mut profiles = vec![
            PlaybackProfile::new(
                "Änime",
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

        // Duplicate detection is Unicode-aware, matching Config::validate.
        let duplicate = ProfileDraft {
            name: " änime ".into(),
            ..ProfileDraft::default()
        };
        assert_eq!(
            apply_profile_draft(&mut profiles, None, &duplicate),
            Err(ProfileDraftError::DuplicateName("änime".into()))
        );
        // Editing a profile may keep its own name (case-insensitively).
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &duplicate),
            Ok("änime".to_string())
        );
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(1), &duplicate),
            Err(ProfileDraftError::DuplicateName("änime".into()))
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

    #[test]
    fn profile_shaders_editor_field_is_multiline_textarea_and_round_trips_entries() {
        let _shaders: fn(&ProfileEditorDraft) -> &Entity<TextareaState> =
            |editor| &editor.shaders_input;

        let original = ProfileOverrides {
            shaders: Some(vec!["/tmp/a.glsl".into(), "/tmp/b.hook".into()]),
            ..ProfileOverrides::default()
        };
        let profile = PlaybackProfile::new("Shaders", ProfileConditions::default(), original);
        let mut profiles = vec![profile.clone()];
        let draft = ProfileDraft::from_profile(Some(&profile));
        assert!(draft.overrides.shaders_override);
        assert_eq!(draft.overrides.shaders, "/tmp/a.glsl\n/tmp/b.hook");

        // Opening and saving unchanged preserves every newline-separated path.
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &draft),
            Ok("Shaders".to_string())
        );
        assert_eq!(
            profiles[0].overrides.shaders,
            Some(vec!["/tmp/a.glsl".to_string(), "/tmp/b.hook".to_string()])
        );

        // Entering newline-separated paths in the textarea updates the override.
        let mut edited = draft.clone();
        edited.overrides.shaders = " /tmp/c.glsl \n\n /tmp/d.hook\n".into();
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &edited),
            Ok("Shaders".to_string())
        );
        assert_eq!(
            profiles[0].overrides.shaders,
            Some(vec!["/tmp/c.glsl".to_string(), "/tmp/d.hook".to_string()])
        );

        // Single-path behavior is unchanged.
        let mut single = draft.clone();
        single.overrides.shaders = "/tmp/only.glsl".into();
        assert_eq!(
            apply_profile_draft(&mut profiles, Some(0), &single),
            Ok("Shaders".to_string())
        );
        assert_eq!(
            profiles[0].overrides.shaders,
            Some(vec!["/tmp/only.glsl".to_string()])
        );
    }

    #[test]
    fn profile_reorder_and_duplicate_preserve_order_overrides_and_unique_names() {
        let conditions = ProfileConditions {
            media_kind: Some(MediaKind::Video),
            min_height: Some(1080),
            ..ProfileConditions::default()
        };
        let first = PlaybackProfile::new(
            "First",
            conditions.clone(),
            ProfileOverrides {
                speed: Some(1.25),
                ..ProfileOverrides::default()
            },
        );
        let second = PlaybackProfile::new("Second", conditions, ProfileOverrides::default());
        let mut profiles = vec![first.clone(), second.clone()];

        // Config order breaks specificity ties.
        let context = ProfileMatchContext {
            media_kind: Some(MediaKind::Video),
            path: "/media/show.mkv".into(),
            height: Some(2160),
            hdr: false,
            network: false,
        };
        assert_eq!(best_matching_profile_index(&profiles, &context), Some(0));
        assert_eq!(move_profile_in_place(&mut profiles, 0, 1), Some(1));
        assert_eq!(profiles[0].name, "Second");
        assert_eq!(profiles[1].name, "First");
        assert_eq!(best_matching_profile_index(&profiles, &context), Some(0));
        assert_eq!(move_profile_in_place(&mut profiles, 0, -1), None);
        assert_eq!(move_profile_in_place(&mut profiles, 1, 1), None);
        assert_eq!(move_profile_in_place(&mut profiles, 9, 1), None);
        assert_eq!(move_profile_in_place(&mut profiles, 1, -1), Some(0));
        assert_eq!(profiles[0], first);
        assert_eq!(profiles[1], second);

        // Duplicate copies conditions/overrides and picks a Unicode-unique name.
        let mut duplicates = vec![
            PlaybackProfile::new(
                "Änime",
                ProfileConditions::default(),
                ProfileOverrides {
                    speed: Some(1.5),
                    shaders: Some(vec!["/tmp/a.glsl".into()]),
                    ..ProfileOverrides::default()
                },
            ),
            PlaybackProfile::new(
                "änime copy",
                ProfileConditions::default(),
                ProfileOverrides::default(),
            ),
        ];
        let (index, name) = duplicate_profile_at(&mut duplicates, 0).unwrap();
        assert_eq!(index, 2);
        assert_eq!(name, "Änime Copy 2");
        assert_eq!(duplicates.len(), 3);
        assert_eq!(duplicates[0].name, "Änime");
        assert_eq!(duplicates[2].name, "Änime Copy 2");
        assert_eq!(duplicates[2].overrides, duplicates[0].overrides);
        assert!(duplicates[2].conditions == duplicates[0].conditions);
        let (index, name) = duplicate_profile_at(&mut duplicates, 2).unwrap();
        assert_eq!(index, 3);
        assert_eq!(name, "Änime Copy 2 Copy");
        assert_eq!(duplicate_profile_at(&mut duplicates, 99), None);

        // Editor index remaps follow the profile that was moved.
        assert_eq!(remap_profile_index_after_move(Some(0), 0, 1), Some(1));
        assert_eq!(remap_profile_index_after_move(Some(1), 0, 1), Some(0));
        assert_eq!(remap_profile_index_after_move(Some(2), 0, 1), Some(2));
        assert_eq!(remap_profile_index_after_move(Some(1), 2, 1), Some(2));
        assert_eq!(remap_profile_index_after_move(None, 0, 1), None);
    }
}
