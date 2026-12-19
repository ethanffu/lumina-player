# PlaybackCapabilities 能力协商合同规格（T2）

- 状态：Keel 提出的共享核心合同规格（Item 100 / T2），待 Helm 转交 Compass 实现。
- 适用范围：`crates/lumina-core/src/{backend.rs,lib.rs,state/controller.rs,state/snapshot.rs,state/player_state.rs,state/tests.rs}`，可选 `config.rs`；后续 `crates/lumina-ui/**` 能力禁用/隐藏；OHOS `lumina-backend-ohos`/`lumina-ohos-bridge` 由 Lantern 对齐；文档由 Beacon 更新。
- 依据：Item 94 Phase 0 调研报告第 2 节、当前 `main`（`287dd03`）的 `PlaybackBackend` 合同与已落地的 `HwDecCapabilities` 模式（默认 trait 方法保持旧后端兼容）。
- 约束：所有新增 DTO 必须保持纯 Rust、可序列化、无桌面依赖；不得改变桌面 libmpv 现有行为（`0.25..=4.0` 倍速、`0..=150%` 音量、现有 46 条命令继续可用）。

---

## 1. 现状与问题摘要

- `crates/lumina-core/src/backend.rs`：
  - `PlaybackCommand` 共 46 个变体（`Load` … `SetVideoCrop`），`PlaybackEvent` 共 20 个变体（`StateChanged` … `ActiveSubtitleCueChanged`）。
  - `PlaybackBackend` trait 现有 `send_command`、`subscribe_events`、`shutdown`、默认 `sequences_events() -> false`、默认 `hwdec_capabilities() -> HwDecCapabilities { modes: vec![AutoSafe, Off] }`。
  - `HwDecCapabilities` 目前只派生 `Debug, Clone, PartialEq, Eq, Default`，**没有** `Serialize/Deserialize`；空 `modes` 表示“未报告/支持全部模式”。
  - `PlaybackController::send_command` 对 backend 返回的 `Err` 只 `tracing::warn!` 并写入 `snapshot.last_error`，不向调用方传播；大量 public controller 方法内部调用点是 `let _ = self.send_command(...)`。因此“不支持”目前只能表现为运行期静默失败/错误字符串，UI 无法预知能力。
  - 已有先例：`HwDecCapabilities` → `PlayerSnapshot.hwdec_capabilities` → 控制器初始化/配置归一化（`normalize_hwdec_for_capabilities`）、`set_hwdec` 解析、`update_config` 归一化、菜单过滤。
- `crates/lumina-backend-ohos` 另有一套 `AvPlayerCapabilities`（`avplayer.rs:43-93`：`supported_commands: Vec<CommandKind>` + 多个 bool + `hwdec_modes` + 本地 `SpeedRange` + `volume_max_percent`），并把不支持命令映射为 `degraded()` no-op + 一次性 warning 或 `Err(CoreError::Backend)`（`backend.rs:176-203, 315-446`）。移动端系统播放器需要统一的、可序列化的共享能力声明。
- `PlayerSnapshot` 目前没有通用能力字段；OHOS `bridge.rs` 的 `BridgeSnapshot` 只投影已有字段，新增快照字段需同步评估。

---

## 2. 共享核心数据模型（`crates/lumina-core/src/backend.rs`）

设计原则：沿用 `HwDecCapabilities` 的“默认方法保持旧后端兼容 + 纯数据可序列化”模式；能力位描述功能族，命令到能力位的映射集中在 `PlaybackCommand::required_feature()` / `PlaybackCapabilities::supports_command()`；移动端只声明真实支持的能力，不把 mpv 滤镜细节强加给系统播放器。

### 2.1 `BackendFeature`（39 个变体）

```rust
/// Feature/command families a playback backend may or may not support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendFeature {
    // Sources
    FileDescriptorSource,
    NetworkUriSource,
    LocalPathSource,
    // Volume
    VolumeBoost,
    // Tracks & subtitles
    AudioTrackSelection,
    SubtitleTrackSelection,
    SecondarySubtitle,
    ExternalSubtitles,
    SubtitleDelay,
    SubtitleStyle,
    SubtitleVisibility,
    SubtitleCodepage,
    SubtitleCueSeek,
    PreferredLanguages,
    // Video
    Chapters,
    AbLoop,
    Screenshot,
    FrameStep,
    VideoTransform,
    VideoCrop,
    VideoAdjustments,
    Deinterlace,
    ToneMapping,
    Deband,
    Interpolation,
    GlslShaders,
    // Audio
    AudioDelay,
    AudioEqualizer,
    AudioDevices,
    AudioNormalization,
    ReplayGain,
    GaplessAudio,
    AudioChannelMix,
    CrossfadeGain,
    Visualizer,
    // Network, metadata & events
    NetworkConfig,
    LiveMetadata,
    Stats,
    ActiveSubtitleCue,
}

/// Canonical menu/serialization order for `PlaybackCapabilities::desktop_full`.
pub const ALL_BACKEND_FEATURES: [BackendFeature; 39] = [
    BackendFeature::FileDescriptorSource,
    BackendFeature::NetworkUriSource,
    BackendFeature::LocalPathSource,
    BackendFeature::VolumeBoost,
    BackendFeature::AudioTrackSelection,
    BackendFeature::SubtitleTrackSelection,
    BackendFeature::SecondarySubtitle,
    BackendFeature::ExternalSubtitles,
    BackendFeature::SubtitleDelay,
    BackendFeature::SubtitleStyle,
    BackendFeature::SubtitleVisibility,
    BackendFeature::SubtitleCodepage,
    BackendFeature::SubtitleCueSeek,
    BackendFeature::PreferredLanguages,
    BackendFeature::Chapters,
    BackendFeature::AbLoop,
    BackendFeature::Screenshot,
    BackendFeature::FrameStep,
    BackendFeature::VideoTransform,
    BackendFeature::VideoCrop,
    BackendFeature::VideoAdjustments,
    BackendFeature::Deinterlace,
    BackendFeature::ToneMapping,
    BackendFeature::Deband,
    BackendFeature::Interpolation,
    BackendFeature::GlslShaders,
    BackendFeature::AudioDelay,
    BackendFeature::AudioEqualizer,
    BackendFeature::AudioDevices,
    BackendFeature::AudioNormalization,
    BackendFeature::ReplayGain,
    BackendFeature::GaplessAudio,
    BackendFeature::AudioChannelMix,
    BackendFeature::CrossfadeGain,
    BackendFeature::Visualizer,
    BackendFeature::NetworkConfig,
    BackendFeature::LiveMetadata,
    BackendFeature::Stats,
    BackendFeature::ActiveSubtitleCue,
];

impl BackendFeature {
    /// Stable snake_case identifier used in JSON/logs/errors.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FileDescriptorSource => "file_descriptor_source",
            Self::NetworkUriSource => "network_uri_source",
            Self::LocalPathSource => "local_path_source",
            Self::VolumeBoost => "volume_boost",
            Self::AudioTrackSelection => "audio_track_selection",
            Self::SubtitleTrackSelection => "subtitle_track_selection",
            Self::SecondarySubtitle => "secondary_subtitle",
            Self::ExternalSubtitles => "external_subtitles",
            Self::SubtitleDelay => "subtitle_delay",
            Self::SubtitleStyle => "subtitle_style",
            Self::SubtitleVisibility => "subtitle_visibility",
            Self::SubtitleCodepage => "subtitle_codepage",
            Self::SubtitleCueSeek => "subtitle_cue_seek",
            Self::PreferredLanguages => "preferred_languages",
            Self::Chapters => "chapters",
            Self::AbLoop => "ab_loop",
            Self::Screenshot => "screenshot",
            Self::FrameStep => "frame_step",
            Self::VideoTransform => "video_transform",
            Self::VideoCrop => "video_crop",
            Self::VideoAdjustments => "video_adjustments",
            Self::Deinterlace => "deinterlace",
            Self::ToneMapping => "tone_mapping",
            Self::Deband => "deband",
            Self::Interpolation => "interpolation",
            Self::GlslShaders => "glsl_shaders",
            Self::AudioDelay => "audio_delay",
            Self::AudioEqualizer => "audio_equalizer",
            Self::AudioDevices => "audio_devices",
            Self::AudioNormalization => "audio_normalization",
            Self::ReplayGain => "replay_gain",
            Self::GaplessAudio => "gapless_audio",
            Self::AudioChannelMix => "audio_channel_mix",
            Self::CrossfadeGain => "crossfade_gain",
            Self::Visualizer => "visualizer",
            Self::NetworkConfig => "network_config",
            Self::LiveMetadata => "live_metadata",
            Self::Stats => "stats",
            Self::ActiveSubtitleCue => "active_subtitle_cue",
        }
    }
}

impl fmt::Display for BackendFeature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
```

### 2.2 `HwDecCapabilities` 补 serde（保持既有语义不变）

只加派生和缺字段默认，不改 `is_empty()`、`supports()`、`effective_modes()`、`resolve()`：

```rust
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HwDecCapabilities {
    /// Supported modes in menu order. Empty means "unspecified" (all modes).
    #[serde(default)]
    pub modes: Vec<HwDecMode>,
}
```

`HwDecMode` 已有自定义字符串 serde（`"auto-safe"`、`"vaapi"`、`"nvdec"`、`"vulkan"`、`"videotoolbox"`、`"d3d11va"`、`"off"`），因此 `HwDecCapabilities` 序列化形如 `{ "modes": ["auto-safe", "off"] }`，与 OHOS 现有 `hwdec_modes: Vec<String>` 字段值兼容。

### 2.3 `SpeedRange` 与 `PlaybackCapabilities`

```rust
/// Inclusive playback speed interval advertised by a backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeedRange {
    pub min: f64,
    pub max: f64,
}

impl SpeedRange {
    /// Desktop/default range matching `MIN_SPEED..=MAX_SPEED`.
    pub const DESKTOP: Self = Self {
        min: MIN_SPEED,
        max: MAX_SPEED,
    };

    /// True when both bounds are finite, positive and ordered.
    pub fn is_valid(&self) -> bool {
        self.min.is_finite()
            && self.max.is_finite()
            && self.min > 0.0
            && self.min <= self.max
    }
}

impl Default for SpeedRange {
    fn default() -> Self {
        Self::DESKTOP
    }
}

/// Serializable playback capabilities shared by controller, UI and mobile FFI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackCapabilities {
    /// Advertised feature bits in canonical order, deduplicated. Use `Vec` for
    /// straightforward JSON/UniFFI projection. Empty means baseline commands only.
    #[serde(default)]
    pub features: Vec<BackendFeature>,
    /// Supported hardware decode modes; empty keeps legacy "all modes" semantics.
    #[serde(default)]
    pub hwdec: HwDecCapabilities,
    /// Minimum volume percentage (`0.0`).
    #[serde(default = "default_capability_volume_min")]
    pub volume_min: f64,
    /// Maximum volume percentage (`150.0` desktop, `100.0` AVPlayer/Media3).
    #[serde(default = "default_capability_volume_max")]
    pub volume_max: f64,
    /// Supported playback speed interval (`0.25..=4.0` desktop).
    #[serde(default)]
    pub speed_range: SpeedRange,
    /// Optional monotonic runtime capability revision (`0` for static backends).
    #[serde(default)]
    pub revision: u32,
}

fn default_capability_volume_min() -> f64 {
    MIN_VOLUME
}

fn default_capability_volume_max() -> f64 {
    MAX_VOLUME
}

impl PlaybackCapabilities {
    /// Full desktop surface with the provided hwdec modes.
    pub fn desktop_full(hwdec: HwDecCapabilities) -> Self {
        Self {
            features: ALL_BACKEND_FEATURES.to_vec(),
            hwdec,
            volume_min: MIN_VOLUME,
            volume_max: MAX_VOLUME,
            speed_range: SpeedRange::DESKTOP,
            revision: 0,
        }
    }

    fn normalized_volume_bounds(&self) -> (f64, f64) {
        let min = if self.volume_min.is_finite() {
            self.volume_min.clamp(MIN_VOLUME, MAX_VOLUME)
        } else {
            MIN_VOLUME
        };
        let max = if self.volume_max.is_finite() {
            self.volume_max.clamp(min, MAX_VOLUME)
        } else {
            MAX_VOLUME
        };
        (min, max)
    }

    fn normalized_speed_range(&self) -> SpeedRange {
        if !self.speed_range.is_valid() {
            return SpeedRange::DESKTOP;
        }
        let min = self.speed_range.min.clamp(MIN_SPEED, MAX_SPEED);
        SpeedRange {
            min,
            max: self.speed_range.max.clamp(min, MAX_SPEED),
        }
    }

    /// Normalize external/FFI-provided capabilities: dedupe `features`
    /// preserving order, clamp volume to `0..=150` and speed to `0.25..=4.0`,
    /// falling back to desktop defaults on non-finite/invalid bounds.
    pub fn sanitized(mut self) -> Self {
        let mut features = Vec::with_capacity(self.features.len());
        for feature in self.features.drain(..) {
            if !features.contains(&feature) {
                features.push(feature);
            }
        }
        self.features = features;
        let (min, max) = self.normalized_volume_bounds();
        self.volume_min = min;
        self.volume_max = max;
        self.speed_range = self.normalized_speed_range();
        self
    }

    /// True when `feature` was advertised. Empty `features` means only
    /// baseline commands are supported.
    pub fn supports(&self, feature: BackendFeature) -> bool {
        self.features.contains(&feature)
    }

    /// True when `mode` is allowed by the advertised hwdec capabilities.
    pub fn supports_hwdec_mode(&self, mode: HwDecMode) -> bool {
        self.hwdec.supports(mode)
    }

    /// Clamp a volume percentage into the advertised bounds; non-finite input
    /// falls back to 100 clamped to the supported interval.
    pub fn clamp_volume(&self, volume: f64) -> f64 {
        let (min, max) = self.normalized_volume_bounds();
        if volume.is_finite() {
            volume.clamp(min, max)
        } else {
            100.0_f64.clamp(min, max)
        }
    }

    /// Clamp a playback speed into the advertised interval and round to two
    /// decimals like `lumina_core::clamp_speed`.
    pub fn clamp_speed(&self, speed: f64) -> f64 {
        let range = self.normalized_speed_range();
        let value = if speed.is_finite() { speed } else { 1.0 };
        let clamped = value.clamp(range.min, range.max);
        (clamped * 100.0).round() / 100.0
    }

    /// Capability required by a media source.
    ///
    /// `file:` URIs are treated as local file sources; all other URI schemes
    /// (`http`/`https`/`rtsp`/platform content URIs) require
    /// `NetworkUriSource`.
    pub fn source_feature(source: &MediaSource) -> BackendFeature {
        match source {
            MediaSource::LocalPath(_) => BackendFeature::LocalPathSource,
            MediaSource::FileDescriptor { .. } => BackendFeature::FileDescriptorSource,
            MediaSource::Uri(uri) => {
                if uri.trim_start().to_ascii_lowercase().starts_with("file:") {
                    BackendFeature::LocalPathSource
                } else {
                    BackendFeature::NetworkUriSource
                }
            }
        }
    }

    /// True when the backend advertises support for `source`.
    pub fn supports_source(&self, source: &MediaSource) -> bool {
        self.supports(Self::source_feature(source))
    }

    /// True when the command is supported by the advertised capabilities.
    ///
    /// Baseline transport/seek/mute/viewport commands are always supported.
    /// `Load` checks the source feature; `SetVolume` checks volume bounds and
    /// `VolumeBoost` for values above 100%; `SetSpeed` checks `speed_range`;
    /// `SetHwDecMode` checks `hwdec`. All other commands map through
    /// `PlaybackCommand::required_feature()`.
    pub fn supports_command(&self, command: &PlaybackCommand) -> bool {
        if let Some(feature) = command.required_feature() {
            return self.supports(feature);
        }
        match command {
            PlaybackCommand::Load { source, .. } => self.supports_source(source),
            PlaybackCommand::Play
            | PlaybackCommand::Pause
            | PlaybackCommand::TogglePause
            | PlaybackCommand::Stop
            | PlaybackCommand::SeekAbsolute(_)
            | PlaybackCommand::SeekRelative(_)
            | PlaybackCommand::SetMute(_)
            | PlaybackCommand::ResizeViewport { .. } => true,
            PlaybackCommand::SetVolume(volume) => {
                let (min, max) = self.normalized_volume_bounds();
                volume.is_finite()
                    && *volume >= min
                    && *volume <= max
                    && (*volume <= 100.0 || self.supports(BackendFeature::VolumeBoost))
            }
            PlaybackCommand::SetSpeed(speed) => {
                let range = self.normalized_speed_range();
                speed.is_finite() && *speed >= range.min && *speed <= range.max
            }
            PlaybackCommand::SetHwDecMode(mode) => self.hwdec.supports(*mode),
            // Every remaining variant is feature-gated and handled above.
            _ => false,
        }
    }
}
```

### 2.4 `PlaybackCommand::required_feature()` 映射

`Load` 的源能力由 `supports_command` 按 `MediaSource` 单独检查；`SetVolume`/`SetSpeed`/`SetHwDecMode` 按范围/hwdec 检查，返回 `None`。其余 46 个命令映射如下（34 个能力位命令 + 12 个基线命令）：

```rust
impl PlaybackCommand {
    /// Static feature bit needed by this command, or `None` for baseline
    /// commands and commands checked dynamically by `PlaybackCapabilities`.
    pub fn required_feature(&self) -> Option<BackendFeature> {
        match self {
            Self::Load { .. }
            | Self::Play
            | Self::Pause
            | Self::TogglePause
            | Self::Stop
            | Self::SeekAbsolute(_)
            | Self::SeekRelative(_)
            | Self::SetVolume(_)
            | Self::SetMute(_)
            | Self::SetSpeed(_)
            | Self::SetHwDecMode(_)
            | Self::ResizeViewport { .. } => None,
            Self::SetAudioTrack(_) => Some(BackendFeature::AudioTrackSelection),
            Self::SetSubtitleTrack(_) => Some(BackendFeature::SubtitleTrackSelection),
            Self::SetSecondarySubtitleTrack(_) => Some(BackendFeature::SecondarySubtitle),
            Self::AddExternalSubtitle(_) => Some(BackendFeature::ExternalSubtitles),
            Self::SetSubtitleDelay(_) => Some(BackendFeature::SubtitleDelay),
            Self::UpdateSubtitleStyle(_) => Some(BackendFeature::SubtitleStyle),
            Self::SeekChapter(_) => Some(BackendFeature::Chapters),
            Self::SetAbLoop { .. } => Some(BackendFeature::AbLoop),
            Self::TakeScreenshot { .. } => Some(BackendFeature::Screenshot),
            Self::FrameStepForward | Self::FrameStepBackward => Some(BackendFeature::FrameStep),
            Self::SetVideoTransform(_) => Some(BackendFeature::VideoTransform),
            Self::SetVideoAdjustments(_) => Some(BackendFeature::VideoAdjustments),
            Self::SetDeinterlace(_) => Some(BackendFeature::Deinterlace),
            Self::SetToneMapping(_) => Some(BackendFeature::ToneMapping),
            Self::SetAudioDelay(_) => Some(BackendFeature::AudioDelay),
            Self::SetAudioEqualizer(_) => Some(BackendFeature::AudioEqualizer),
            Self::SetAudioDevice(_) | Self::RefreshAudioDevices => {
                Some(BackendFeature::AudioDevices)
            }
            Self::SetAudioNormalization(_) => Some(BackendFeature::AudioNormalization),
            Self::UpdateNetworkConfig(_) => Some(BackendFeature::NetworkConfig),
            Self::SetDeband(_) => Some(BackendFeature::Deband),
            Self::SetInterpolation(_) => Some(BackendFeature::Interpolation),
            Self::SetGlslShaders(_) => Some(BackendFeature::GlslShaders),
            Self::SetSubtitleVisibility(_) => Some(BackendFeature::SubtitleVisibility),
            Self::SeekSubtitle(_) => Some(BackendFeature::SubtitleCueSeek),
            Self::SetPreferredLanguages { .. } => Some(BackendFeature::PreferredLanguages),
            Self::SetReplayGain { .. } => Some(BackendFeature::ReplayGain),
            Self::SetGaplessAudio(_) => Some(BackendFeature::GaplessAudio),
            Self::SetAudioChannelMix(_) => Some(BackendFeature::AudioChannelMix),
            Self::SetCrossfadeGain(_) => Some(BackendFeature::CrossfadeGain),
            Self::SetVisualizerEnabled(_) => Some(BackendFeature::Visualizer),
            Self::SetSubtitleCodepage(_) => Some(BackendFeature::SubtitleCodepage),
            Self::SetVideoCrop(_) => Some(BackendFeature::VideoCrop),
        }
    }
}
```

映射核对表（46 个 `PlaybackCommand`）：

| 命令 | `required_feature()` / `supports_command` 检查 |
| --- | --- |
| `Load` | `None`；`supports_command` 按 `MediaSource` 检查 `LocalPathSource` / `FileDescriptorSource` / `NetworkUriSource` |
| `Play`、`Pause`、`TogglePause`、`Stop`、`SeekAbsolute`、`SeekRelative`、`SetMute`、`ResizeViewport` | `None`；基线始终支持 |
| `SetVolume` | `None`；`volume_min..=volume_max`，且 `> 100%` 需要 `VolumeBoost` |
| `SetSpeed` | `None`；检查 `speed_range` |
| `SetHwDecMode` | `None`；检查 `hwdec.supports(mode)` |
| `SetAudioTrack` | `AudioTrackSelection` |
| `SetSubtitleTrack` | `SubtitleTrackSelection` |
| `SetSecondarySubtitleTrack` | `SecondarySubtitle` |
| `AddExternalSubtitle` | `ExternalSubtitles` |
| `SetSubtitleDelay` | `SubtitleDelay` |
| `UpdateSubtitleStyle` | `SubtitleStyle` |
| `SetSubtitleVisibility` | `SubtitleVisibility` |
| `SetSubtitleCodepage` | `SubtitleCodepage` |
| `SeekSubtitle` | `SubtitleCueSeek` |
| `SetPreferredLanguages` | `PreferredLanguages` |
| `SeekChapter` | `Chapters` |
| `SetAbLoop` | `AbLoop` |
| `TakeScreenshot` | `Screenshot` |
| `FrameStepForward` / `FrameStepBackward` | `FrameStep` |
| `SetVideoTransform` | `VideoTransform` |
| `SetVideoCrop` | `VideoCrop` |
| `SetVideoAdjustments` | `VideoAdjustments` |
| `SetDeinterlace` | `Deinterlace` |
| `SetToneMapping` | `ToneMapping` |
| `SetDeband` | `Deband` |
| `SetInterpolation` | `Interpolation` |
| `SetGlslShaders` | `GlslShaders` |
| `SetAudioDelay` | `AudioDelay` |
| `SetAudioEqualizer` | `AudioEqualizer` |
| `SetAudioDevice` / `RefreshAudioDevices` | `AudioDevices` |
| `SetAudioNormalization` | `AudioNormalization` |
| `SetReplayGain` | `ReplayGain` |
| `SetGaplessAudio` | `GaplessAudio` |
| `SetAudioChannelMix` | `AudioChannelMix` |
| `SetCrossfadeGain` | `CrossfadeGain` |
| `SetVisualizerEnabled` | `Visualizer` |
| `UpdateNetworkConfig` | `NetworkConfig` |

事件/非命令能力位：`LiveMetadata`（允许发 `MetadataUpdated`）、`Stats`（允许发 `StatsUpdated`）、`ActiveSubtitleCue`（允许发 `ActiveSubtitleCueChanged`）；`VolumeBoost` 也可用于 UI 音量滑杆上限（同时 `volume_max > 100`）。`FileDescriptorSource`/`NetworkUriSource`/`LocalPathSource` 由 `Load` 源检查使用。

### 2.5 `PlaybackBackend` trait 默认实现（向后兼容）

```rust
pub trait PlaybackBackend: Send + 'static {
    // 现有 send_command / subscribe_events / shutdown 不变……

    /// Playback capabilities advertised by this backend.
    ///
    /// Default keeps old backends working: it wraps the existing
    /// `hwdec_capabilities()` into the full desktop surface. Backends with
    /// narrower features/speed/volume override this method.
    fn capabilities(&self) -> PlaybackCapabilities {
        PlaybackCapabilities::desktop_full(self.hwdec_capabilities())
    }

    /// 现有默认实现保持不变（保守 AutoSafe + Off）：
    fn hwdec_capabilities(&self) -> HwDecCapabilities {
        HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::Off],
        }
    }

    // 现有默认 sequences_events() -> false 不变……
}
```

**重要**：不要把 `hwdec_capabilities()` 的默认实现改为 `self.capabilities().hwdec`（会与默认 `capabilities()` 相互递归）。已有实现只覆写 `hwdec_capabilities()` 时，默认 `capabilities()` 会自动带上该 hwdec 列表；新平台实现只覆写 `capabilities()` 时，控制器必须从 `capabilities().hwdec` 读取 hwdec 能力（见 3.1），不要另行调用 `hwdec_capabilities()`。

### 2.6 `PlaybackEvent::CapabilitiesChanged` 与 `CoreError::UnsupportedFeature`

在 `PlaybackEvent` 追加（additive，外部 enum 表示形式不变）：

```rust
pub enum PlaybackEvent {
    // 现有 20 个变体不变……
    /// Runtime capability update from the backend. Backends with dynamic
    /// capabilities must increment `PlaybackCapabilities::revision`; static
    /// backends never emit this event.
    CapabilitiesChanged(PlaybackCapabilities),
}
```

在 `CoreError` 追加（可选但推荐，供 FFI/UI 显式错误映射；需要 `BackendFeature: Display`）：

```rust
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    // 现有变体不变……
    #[error("unsupported playback feature: {0}")]
    UnsupportedFeature(BackendFeature),
}
```

注意：增加 `PlaybackEvent` 变体会让所有对外部 `PlaybackEvent` 的穷尽 `match` 需要新分支。核心内必须同步更新 `crates/lumina-core/src/state/player_state.rs` 的穷尽 match（见 3.4）；其他 crate/外部实现若穷尽匹配需要补 `_` 分支或 `CapabilitiesChanged` 分支。`CoreError` 同理。

### 2.7 `lib.rs` 重导出

`crates/lumina-core/src/lib.rs` 在 `pub use backend::{...}` 列表中加入：

```rust
ALL_BACKEND_FEATURES, BackendFeature, PlaybackCapabilities, SpeedRange,
```

保留已有全部导出。`CoreError`/`PlaybackCommand`/`PlaybackEvent` 已导出。

---

## 3. 控制器、快照与配置行为

### 3.1 `PlaybackController::new` 初始化与归一化

`crates/lumina-core/src/state/controller.rs`：

- `PlaybackController` 新增字段：
  - `capabilities: PlaybackCapabilities`
  - `warned_unsupported_features: HashSet<BackendFeature>`（已有 `HashSet` 导入）
  - 保留 `hwdec_capabilities: HwDecCapabilities` 字段/访问器作为兼容镜像，值与 `capabilities.hwdec` 保持同步。
- 新增只读访问器：

```rust
pub fn capabilities(&self) -> &PlaybackCapabilities {
    &self.capabilities
}
```

- `PlaybackController::new(backend, db, mut config)` 改为：

```rust
let capabilities = backend.capabilities().sanitized();
let hwdec_capabilities = capabilities.hwdec.clone();
// 既有 hwdec 归一化保持（基础配置 + 所有 profile hwdec override）。
config.normalize_hwdec_for_capabilities(&hwdec_capabilities);
// 音量和倍速按后端能力归一化（桌面 desktop_full 不改变现有值）。
config.volume = capabilities.clamp_volume(config.volume);
config.speed = capabilities.clamp_speed(config.speed);
for profile in &mut config.profiles {
    if let Some(speed) = profile.overrides.speed {
        profile.overrides.speed = Some(capabilities.clamp_speed(speed));
    }
}
let mut state = PlayerState::new(&config);
state.snapshot.capabilities = capabilities.clone();
state.snapshot.hwdec_capabilities = hwdec_capabilities.clone();
state.snapshot.hwdec_requested = hwdec_capabilities.resolve(state.snapshot.hwdec_requested);
state.snapshot.volume = capabilities.clamp_volume(state.snapshot.volume);
state.snapshot.speed = capabilities.clamp_speed(state.snapshot.speed);
let backend_sequences_events = backend.sequences_events();
Self {
    backend,
    db,
    config,
    config_path: None,
    capabilities,
    hwdec_capabilities,
    warned_unsupported_features: HashSet::new(),
    state,
    // 其余现有字段保持原样……
    pending_track_restore: None,
    pending_audio_languages: None,
    pending_subtitle_languages: None,
    pending_external_subtitles: Vec::new(),
    is_shutdown: false,
    last_crossfade_gain: 1.0,
    loaded_subtitle: None,
    subtitle_document_revision: 0,
    embedded_subtitle: None,
    embedded_subtitle_media_generation: 0,
    profile_overrides: None,
    profile_manual_pin_uri: None,
    profile_stats_evaluated: None,
    pre_profile_audio_eq: None,
    pending_backend_markers: 0,
    backend_sequences_events,
    pending_load_pause: false,
}
```

初始化/配置归一化规则：

1. `capabilities.sanitized()`：去重 `features` 保序；volume clamp 到 `0..=150` 且 `min <= max`；speed clamp 到 `0.25..=4.0` 且 `min <= max`，非法/非有限回落桌面默认。
2. `config.hwdec` 和所有 profile `overrides.hwdec` 走 `capabilities.hwdec.resolve()`（若 `hwdec.modes` 为空保持既有“未报告即全部允许”行为，不改变旧配置）。
3. `config.volume`、`config.speed` 和 profile `overrides.speed` 按能力区间 clamp。
4. `snapshot.capabilities` 与 `snapshot.hwdec_capabilities` 同时写入；`snapshot.hwdec_requested` 解析为支持模式；`snapshot.volume`/`speed` 按能力 clamp。
5. 桌面 `MpvBackend` 不覆写 `capabilities()`：默认 `desktop_full(hwdec_capabilities())` 为 `0..=150`、`0.25..=4.0`、全部 39 个能力位、`revision = 0`，现有桌面行为/测试不回归。

### 3.2 音量/倍速/硬件解码 setter 与配置更新

`controller.rs` 中所有产生后端命令/当前状态的入口改为使用 `self.capabilities` 归一化（保留既有 OSD/`ControllerEvent` 形状）：

```rust
pub fn set_volume(&mut self, volume: f64) -> Vec<ControllerEvent> {
    let volume = self.capabilities.clamp_volume(volume);
    let _ = self.send_command(PlaybackCommand::SetVolume(volume));
    self.state.snapshot.volume = volume;
    self.config.volume = volume;
    vec![
        ControllerEvent::StateChanged,
        ControllerEvent::Osd(OsdMessage::Volume(volume)),
    ]
}

pub fn set_speed(&mut self, speed: f64) -> Vec<ControllerEvent> {
    let speed = self.capabilities.clamp_speed(speed);
    let _ = self.send_command(PlaybackCommand::SetSpeed(speed));
    self.state.snapshot.speed = speed;
    vec![
        ControllerEvent::StateChanged,
        ControllerEvent::Osd(OsdMessage::Speed(speed)),
    ]
}

pub fn set_hwdec(&mut self, mode: HwDecMode) -> Vec<ControllerEvent> {
    let mode = self.capabilities.hwdec.resolve(mode);
    // 其余现有逻辑不变……
    let _ = self.send_command(PlaybackCommand::SetHwDecMode(mode));
    self.state.snapshot.hwdec_requested = mode;
    if self.profile_is_active() {
        if let Some(overrides) = self.profile_overrides.as_mut() {
            overrides.hwdec = Some(mode);
        } else {
            self.profile_overrides = Some(ProfileOverrides {
                hwdec: Some(mode),
                ..ProfileOverrides::default()
            });
        }
    } else {
        self.config.hwdec = mode;
    }
    vec![
        ControllerEvent::StateChanged,
        ControllerEvent::Osd(OsdMessage::HardwareDecoding(mode)),
    ]
}
```

`update_config` 在 `next.validate()` 后增加与 3.1 相同的归一化：

```rust
next.validate();
next.normalize_hwdec_for_capabilities(&self.hwdec_capabilities);
next.volume = self.capabilities.clamp_volume(next.volume);
next.speed = self.capabilities.clamp_speed(next.speed);
for profile in &mut next.profiles {
    if let Some(speed) = profile.overrides.speed {
        profile.overrides.speed = Some(self.capabilities.clamp_speed(speed));
    }
}
```

`build_profile_effective_config` 在已有 `effective.hwdec = self.hwdec_capabilities.resolve(effective.hwdec);` 后补充：

```rust
effective.volume = self.capabilities.clamp_volume(effective.volume);
effective.speed = self.capabilities.clamp_speed(effective.speed);
```

（若 Compass 选择可选 `config.rs` 改动，可抽出 `Config::normalize_for_capabilities(&PlaybackCapabilities)` 复用以上四步；已有 `normalize_hwdec_for_capabilities` 保留不变。）

### 3.3 不支持命令行为与一次性 warning

`PlaybackController::send_command(&mut self, command)` 在调用 `self.backend.send_command` 前预检查 `self.capabilities.supports_command(&command)`：

```rust
fn send_command(&mut self, command: PlaybackCommand) -> Result<(), CoreError> {
    if !self.capabilities.supports_command(&command) {
        let feature = command.required_feature().or_else(|| match &command {
            PlaybackCommand::Load { source, .. } => {
                Some(PlaybackCapabilities::source_feature(source))
            }
            _ => None,
        });
        if let Some(feature) = feature
            && self.warned_unsupported_features.insert(feature)
        {
            tracing::warn!(
                feature = feature.as_str(),
                "backend does not support playback feature; skipping command"
            );
        }
        let err = match feature {
            Some(feature) => CoreError::UnsupportedFeature(feature),
            None => CoreError::InvalidInput(
                "playback command is outside the backend's supported range".to_string(),
            ),
        };
        self.state.snapshot.last_error = Some(err.to_string());
        return Err(err);
    }
    let expects_marker = self.backend_sequences_events
        && matches!(
            &command,
            PlaybackCommand::Load { .. } | PlaybackCommand::Stop
        );
    let result = self.backend.send_command(command);
    match &result {
        Ok(()) if expects_marker => self.pending_backend_markers += 1,
        Ok(()) => {}
        Err(err) => {
            tracing::warn!(%err, "failed to send playback command");
            self.state.snapshot.last_error = Some(err.to_string());
        }
    }
    result
}
```

行为约定：

1. **不调用 backend**：能力不支持的命令直接拦截，不产生 backend 的 no-op/一次性 warning 或 `Err(CoreError::Backend)` 噪声。
2. **一次性 warning**：每个 `BackendFeature` 仅 `tracing::warn!` 一次（`warned_unsupported_features` 记录；能力变更时清空，见 3.4）。`last_error` 记录本次 `CoreError::UnsupportedFeature`/`InvalidInput` 字符串；不 panic。
3. **保留期望状态**：现有 public 方法里的 `let _ = self.send_command(cmd)` 在失败时仍更新 `snapshot`/`config` 的期望值（字幕样式、EQ、音频延迟等装饰/配置项），因此用户设置不会丢失，Backend 不执行；下次能力变为支持（`CapabilitiesChanged`）后不会自动重放，Compass 可在后续按需实现重放，但 T2 不引入。
4. **源加载**：`Load` 的源能力不支持时返回 `CoreError::UnsupportedFeature(source_feature)` 并写 `last_error`；`open_source` 仍保持既有返回事件形状，UI/FFI 应在调用前用 `snapshot.capabilities.supports_source(&source)` / `supports_command(...)` 禁用或提示，不静默宣称正在播放。
5. **范围/hwdec 越界**：`SetVolume`/`SetSpeed`/`SetHwDecMode` 正常通过 controller setter 已 clamp/resolve，不会触发该错误；若直接构造越界命令则返回 `CoreError::InvalidInput`（无对应能力位），仍不会调用 backend。
6. **显式 backend 调用**：直接调用 `PlaybackBackend::send_command` 不经过 controller 预检查；新平台 backend 可在需要时返回 `CoreError::UnsupportedFeature(feature)`（可选，旧 backend 继续返回 `Backend(String)` 不强制改）。

### 3.4 动态能力事件 `CapabilitiesChanged`

`controller.rs::handle_backend_event` 最顶部（在 `pending_backend_markers` 丢弃逻辑之前）拦截该事件，作为全局事件立即应用：

```rust
if let PlaybackEvent::CapabilitiesChanged(capabilities) = &event {
    let capabilities = capabilities.clone();
    return self.apply_capabilities(capabilities);
}
```

新增方法：

```rust
fn apply_capabilities(&mut self, capabilities: PlaybackCapabilities) -> Vec<ControllerEvent> {
    let capabilities = capabilities.sanitized();
    // 可选 revision：只忽略比当前更旧的版本；静态 backend 双方均为 0。
    if capabilities.revision < self.capabilities.revision {
        return Vec::new();
    }
    let previous_hwdec = self.state.snapshot.hwdec_requested;
    self.capabilities = capabilities.clone();
    self.hwdec_capabilities = capabilities.hwdec.clone();
    self.warned_unsupported_features.clear();
    self.config.normalize_hwdec_for_capabilities(&capabilities.hwdec);
    self.config.volume = capabilities.clamp_volume(self.config.volume);
    self.config.speed = capabilities.clamp_speed(self.config.speed);
    for profile in &mut self.config.profiles {
        if let Some(speed) = profile.overrides.speed {
            profile.overrides.speed = Some(capabilities.clamp_speed(speed));
        }
    }
    let resolved_hwdec = capabilities
        .hwdec
        .resolve(self.state.snapshot.hwdec_requested);
    {
        let snapshot = &mut self.state.snapshot;
        snapshot.capabilities = capabilities.clone();
        snapshot.hwdec_capabilities = capabilities.hwdec.clone();
        snapshot.hwdec_requested = resolved_hwdec;
        snapshot.volume = capabilities.clamp_volume(snapshot.volume);
        snapshot.speed = capabilities.clamp_speed(snapshot.speed);
    }
    if resolved_hwdec != previous_hwdec
        && self
            .capabilities
            .supports_command(&PlaybackCommand::SetHwDecMode(resolved_hwdec))
    {
        let _ = self.send_command(PlaybackCommand::SetHwDecMode(resolved_hwdec));
    }
    vec![ControllerEvent::StateChanged]
}
```

同时必须在 `crates/lumina-core/src/state/player_state.rs` 的 `PlayerState::on_event` 穷尽 match 中追加空分支（控制器已在进入 `state.on_event` 前拦截，正常路径不会到达）：

```rust
PlaybackEvent::CapabilitiesChanged(_) => {}
```

约定：

- `CapabilitiesChanged` 是全局事件，不等待 `pending_backend_markers`（否则加载/停止切换期间会丢失）。
- 收到后更新 `controller.capabilities`、`snapshot.capabilities`、`snapshot.hwdec_capabilities`、配置与快照音量/倍速、`hwdec_requested` 解析结果，返回 `ControllerEvent::StateChanged`；不新增 `ControllerEvent` 变体（降低 UI 改动面）。
- `revision` 单调：忽略 `incoming.revision < current.revision`；`>=` 应用（重复同 revision 幂等）。动态 backend 首次返回当前版本（例如 `1`），之后每次变化递增；静态 backend `revision = 0` 且不发事件。
- 若 hwdec 解析结果变化且新能力允许，则向 backend 发送一次 `SetHwDecMode(resolved_hwdec)`；其余命令等待用户/UI 后续操作。

### 3.5 `PlayerSnapshot` 与配置

`crates/lumina-core/src/state/snapshot.rs`：

```rust
pub struct PlayerSnapshot {
    // 现有字段全部保留……
    /// Runtime playback capabilities advertised by the active backend.
    /// Default is the full desktop surface with unspecified hwdec modes.
    pub capabilities: PlaybackCapabilities,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            // 现有默认值不变……
            capabilities: PlaybackCapabilities::desktop_full(HwDecCapabilities::default()),
        }
    }
}
```

- 保留 `hwdec_capabilities: HwDecCapabilities` 字段、`available_hwdec_modes()`、`effective_hwdec_mode()`、`hwdec_badge()` 行为不变，避免 UI 现有代码/测试大改；控制器与 `PlayerSnapshot::default()` 维持 `capabilities.hwdec == hwdec_capabilities` 的同步不变量。
- 不在 `PlayerSnapshot` 上派生 serde（现状就没有），因此不产生 JSON 兼容问题；后续 FFI 在 bridge 投影里暴露 `PlaybackCapabilities`。
- 可选 `config.rs`：保留 `normalize_hwdec_for_capabilities` 不变，可新增：

```rust
/// Normalize persisted hardware decoding, volume and speed choices for the
/// active backend capabilities. Empty hwdec modes keep unspecified behavior.
pub fn normalize_for_capabilities(&mut self, capabilities: &PlaybackCapabilities) {
    self.normalize_hwdec_for_capabilities(&capabilities.hwdec);
    self.volume = capabilities.clamp_volume(self.volume);
    self.speed = capabilities.clamp_speed(self.speed);
    for profile in &mut self.profiles {
        if let Some(speed) = profile.overrides.speed {
            profile.overrides.speed = Some(capabilities.clamp_speed(speed));
        }
    }
}
```

配置兼容：桌面 `desktop_full` 下 `Config::validate()` 的 `0..=150` 音量、`0.25..=4.0` 倍速、`hwdec` 解析与既有行为完全一致；移动端在内存中按能力区间归一化，保存时遵循既有 `save_to` 行为。不新增/修改 `config.toml` 字段，旧配置文件可直接加载。

---

## 4. OHOS `AvPlayerCapabilities` 对齐说明（Lantern 所有权，Keel 仅建议）

现有 `crates/lumina-backend-ohos/src/avplayer.rs:43-93`：

```
AvPlayerCapabilities {
  api_version, supported_commands: Vec<CommandKind>, hwdec_modes: Vec<String>,
  speed_range: local SpeedRange, volume_max_percent: u32,
  supports_network, supports_fd, supports_surface, supports_track_select,
  supports_external_subtitle, supports_screenshot, supports_ab_loop
}
```

对齐建议：

1. **保留 ArkTS wire 兼容**：`AvPlayerCapabilities` 现有字段、`CommandKind` 和 `AvPlayerCapabilities::ohos_v1()` 的 JSON 形状不要删除；新增共享能力投影方法即可：

```rust
// lumina-backend-ohos/src/avplayer.rs（Lantern 实现）
impl AvPlayerCapabilities {
    /// Project the platform contract onto the shared core capability DTO.
    pub fn shared_playback_capabilities(&self) -> lumina_core::PlaybackCapabilities {
        use lumina_core::{BackendFeature, HwDecCapabilities, PlaybackCapabilities, SpeedRange};
        let mut features = Vec::new();
        features.push(BackendFeature::LocalPathSource);
        if self.supports_fd {
            features.push(BackendFeature::FileDescriptorSource);
        }
        if self.supports_network {
            features.push(BackendFeature::NetworkUriSource);
        }
        if self.supports_track_select {
            features.push(BackendFeature::AudioTrackSelection);
            features.push(BackendFeature::SubtitleTrackSelection);
        }
        if self.supports_external_subtitle {
            features.push(BackendFeature::ExternalSubtitles);
        }
        if self.supports_screenshot {
            features.push(BackendFeature::Screenshot);
        }
        if self.supports_ab_loop {
            features.push(BackendFeature::AbLoop);
        }
        let hwdec = HwDecCapabilities {
            modes: self
                .hwdec_modes
                .iter()
                .filter_map(|mode| mode.parse().ok())
                .collect(),
        };
        PlaybackCapabilities {
            features,
            hwdec,
            volume_min: 0.0,
            volume_max: f64::from(self.volume_max_percent),
            speed_range: SpeedRange {
                min: self.speed_range.min,
                max: self.speed_range.max,
            },
            revision: 0,
        }
        .sanitized()
    }
}
```

   - 映射关系：`supports_network` → `NetworkUriSource`（OHOS v1 为 `false`，因此不声明）；`supports_fd` → `FileDescriptorSource`；`supports_track_select` → `AudioTrackSelection`/`SubtitleTrackSelection`；`supports_external_subtitle` → `ExternalSubtitles`；`supports_screenshot` → `Screenshot`；`supports_ab_loop` → `AbLoop`；`volume_max_percent = 100` → `volume_max = 100.0` 且**不**声明 `VolumeBoost`；`hwdec_modes = ["auto-safe", "off"]` → `HwDecCapabilities { modes: [AutoSafe, Off] }`（`HwDecMode: FromStr` 已有）；`supports_surface` 是 OHOS 平台扩展，继续留在 `AvPlayerCapabilities`，不塞进共享枚举。
   - `speed_range`：现有 `AvPlayerCapabilities::ohos_v1()` 使用全局 `MIN_SPEED..MAX_SPEED`，但 `ohos/README.md` 写明 AVPlayer 仅支持离散 `PlaybackSpeed`（0.125–3.0）且未设备验证。对齐时至少与现有 `speed_range` 一致；Lantern 设备验证后应收窄到实际支持区间（并同步 `desktop_full` 之外的 UI 控件范围），不得虚假声明超出设备能力的范围。
   - `revision` 静态为 `0`；若后续运行期能力变化，按 3.4 递增并发送 `PlaybackEvent::CapabilitiesChanged`。

2. **trait 方法名冲突**：`AvPlayerBackend` 现有 inherent `pub fn capabilities() -> AvPlayerCapabilities`。`PlaybackBackend` 新增默认 `fn capabilities(&self) -> PlaybackCapabilities` 后，具体类型上的 `backend.capabilities()` 会优先解析 inherent 方法。建议 Lantern 把 inherent 方法改名为 `avplayer_capabilities()`（或 `platform_capabilities()`），更新 `lumina-ohos-bridge/src/lib.rs`（`AvPlayerBackend::capabilities()` 调用点）和 `crates/lumina-backend-ohos/tests/**`；`impl PlaybackBackend for AvPlayerBackend` 中实现：

```rust
fn capabilities(&self) -> lumina_core::PlaybackCapabilities {
    AvPlayerBackend::avplayer_capabilities().shared_playback_capabilities()
}

fn hwdec_capabilities(&self) -> lumina_core::HwDecCapabilities {
    PlaybackBackend::capabilities(self).hwdec
}
```

   （若暂不改名，调用处需用 `PlaybackBackend::capabilities(&backend)` / `AvPlayerBackend::capabilities()` 显式区分，避免误用。）

3. **OHOS 本地 `SpeedRange`**：可与共享 `lumina_core::SpeedRange` 统一（`pub use lumina_core::SpeedRange;`）保持 `{min, max}` JSON 不变，或保留本地类型后在投影处转换；去掉重复定义时同步更新 bridge/wire tests。

4. **不支持命令行为**：控制器预检查（3.3）会跳过不支持的 feature 命令，因此 OHOS backend 现有 `degraded()` no-op 与 `Err(CoreError::Backend)` 测试在经 controller 路径时不再被触发；直接调用 `AvPlayerBackend::send_command` 的测试仍保持现状即可（Lantern 可选择改为返回 `CoreError::UnsupportedFeature`，但需同步更新 `backend_contract.rs`）。`AvPlayerCapabilities::ohos_v1()` 的 bool 必须与共享 `features` 一致，禁止出现 `supports_fd = true` 但共享能力缺少 `FileDescriptorSource` 的分叉。

5. **`lumina-ohos-bridge`**：`init`/`health` 响应如需暴露共享能力，可新增 `sharedCapabilities` JSON 字段（additive；ArkTS `.d.ts` 与 `bridgeVersion`/`apiVersion` 由 Lantern 决定是否递增），不要删除旧字段；`BridgeSnapshot` 暂不必新增能力字段（其 `capabilities` 可由专用端点查询），若新增也保持 `#[serde(default)]` additive。

---

## 5. Compass 精确修改文件清单

| 文件 | 必需改动 |
| --- | --- |
| `crates/lumina-core/src/backend.rs` | 新增 `ALL_BACKEND_FEATURES`、`BackendFeature`（含 `as_str`/`Display`）、`SpeedRange`、`PlaybackCapabilities` 及 `desktop_full/sanitized/supports/supports_hwdec_mode/supports_source/source_feature/supports_command/clamp_volume/clamp_speed`；`HwDecCapabilities` 增加 `Serialize, Deserialize` 与 `#[serde(default)] modes`；新增 `PlaybackCommand::required_feature()`；`PlaybackBackend` 增加默认 `capabilities()`（不改 `hwdec_capabilities()` 默认实现）；`PlaybackEvent` 增加 `CapabilitiesChanged(PlaybackCapabilities)`；`CoreError` 增加 `UnsupportedFeature(BackendFeature)`。 |
| `crates/lumina-core/src/lib.rs` | 在 `pub use backend::{...}` 中加入 `ALL_BACKEND_FEATURES, BackendFeature, PlaybackCapabilities, SpeedRange`。 |
| `crates/lumina-core/src/state/controller.rs` | 引入 `BackendFeature`/`PlaybackCapabilities`；增加 `capabilities`、`warned_unsupported_features` 字段与 `capabilities()` 访问器；`new` 归一化配置/快照；`set_volume`/`set_speed`/`set_hwdec` 使用能力区间；`update_config` 与 `build_profile_effective_config` 归一化；`send_command` 预检查与一次性 warning；`handle_backend_event` 拦截 `CapabilitiesChanged` 并实现 `apply_capabilities`；保留 `hwdec_capabilities` 同步镜像。 |
| `crates/lumina-core/src/state/snapshot.rs` | `PlayerSnapshot` 增加 `pub capabilities: PlaybackCapabilities`；`Default` 设为 `PlaybackCapabilities::desktop_full(HwDecCapabilities::default())`；保留现有 hwdec 字段和方法。 |
| `crates/lumina-core/src/state/player_state.rs` | **必须**在 `PlayerState::on_event` 的穷尽 `PlaybackEvent` match 中加 `PlaybackEvent::CapabilitiesChanged(_) => {}`（控制器已提前拦截）。 |
| `crates/lumina-core/src/state/tests.rs` | 新增能力合同/归一化/不支持命令/`CapabilitiesChanged`/serde 回归测试（见第 6 节）；检查现有 `MockBackend`/`MacBackend` 只覆写 `hwdec_capabilities` 的测试仍通过；更新任何受 `PlayerSnapshot` 新字段影响的字面量。 |
| `crates/lumina-core/src/config.rs`（可选） | 新增 `Config::normalize_for_capabilities(&PlaybackCapabilities)` 复用 hwdec + volume/speed + profile speed 归一化；保留 `normalize_hwdec_for_capabilities` 不变。 |
| `crates/lumina-ui/**`（后续 Compass） | 按 `snapshot.capabilities.supports_command(...)` / `supports(...)` 禁用或隐藏不支持控件（快捷键、设置项、字幕/滤镜/音频面板、截图、章节等）；若 `PlayerSnapshot` 新字段导致测试字面量编译错误，补 `..PlayerSnapshot::default()`。本期不要求 UI 重写。 |

非 Compass 文件（仅对齐/文档）：

- Lantern：`crates/lumina-backend-ohos/src/{avplayer.rs,backend.rs,bridge.rs}`、`crates/lumina-ohos-bridge/src/lib.rs` 及测试按第 4 节对齐。
- Beacon：`docs/OWNERSHIP.md`（Playback protocol 合同段补充 `BackendFeature`/`PlaybackCapabilities`/`SpeedRange`/`capabilities()`/`CapabilitiesChanged`/`CoreError::UnsupportedFeature`/OHOS `AvPlayerCapabilities` 投影说明；若 T1 已合并，更新 Frame/thumbnail/probe 合同位置为 `crates/lumina-mobile-core`）、`docs/ARCHITECTURE.md`（新增“Playback capability negotiation”小节与移动端能力归一化流程）、`docs/TESTING.md`（能力矩阵/命令）、`docs/CONFIGURATION.md`（移动端音量 0–100、倍速区间与配置归一化说明；桌面范围不变）、可选 `docs/FEATURES.md`（UI 能力禁用/隐藏说明）。

---

## 6. 测试与验收矩阵

所有新测试放在 `crates/lumina-core/src/backend.rs` 的单元测试与 `crates/lumina-core/src/state/tests.rs`（必要时 `controller.rs` 的 `#[cfg(test)]`）。

| # | 场景 | 断言/验收点 |
| --- | --- | --- |
| 1 | 旧后端默认兼容 | `MinimalBackend`（仅实现必需方法）`capabilities()` 等于 `desktop_full(HwDecCapabilities { modes: [AutoSafe, Off] })`：`features.len() == 39`、`volume_min == 0.0`、`volume_max == 150.0`、`speed_range == 0.25..=4.0`、`revision == 0`；`hwdec_capabilities()` 仍返回 `[AutoSafe, Off]`；未覆写 `capabilities()` 的 `MpvBackend`/`MockBackend`/`MacBackend` 行为不变。 |
| 2 | 能力 serde | `PlaybackCapabilities` JSON roundtrip 精确包含 snake_case 能力位与 `hwdec: {"modes":["auto-safe","off"]}`；`{}` 反序列化得到 `features=[]`、`hwdec.modes=[]`、`volume_min=0.0`、`volume_max=150.0`、`speed_range=0.25..=4.0`、`revision=0`；`HwDecCapabilities` 单独 roundtrip；`BackendFeature` 每个变体序列化字符串与 `as_str()` 一致；`PlaybackEvent::CapabilitiesChanged` 可 serde roundtrip。 |
| 3 | 命令映射完整性 | 对 46 个 `PlaybackCommand` 变体逐一断言 `required_feature()` 预期（12 个基线/动态返回 `None`，34 个映射到对应 `BackendFeature`）；`supports_command` 对桌面 full 全部为 `true`（含三种源、音量 150、倍速 4.0、全部 hwdec）；移动子集对无能力位命令为 `false`。 |
| 4 | 源/音量/倍速/hwdec 检查 | 能力仅含 `LocalPathSource` 时 `Load(LocalPath)` true、`Load(Uri("file:///a"))` true、`Load(Uri("https://x"))` false、`Load(FileDescriptor)` false；`volume_max=100` 且无 `VolumeBoost` 时 `SetVolume(120)` false、`SetVolume(80)` true；带 `VolumeBoost` 且 `volume_max=150` 时 `SetVolume(120)` true；`speed_range=0.5..=2.0` 时 `SetSpeed(3.0)` false、`SetSpeed(1.5)` true；`hwdec=[AutoSafe, Off]` 时 `SetHwDecMode(NvDec)` false、`SetHwDecMode(AutoSafe)` true。 |
| 5 | `sanitized`/clamp 边界 | 重复 feature 去重保序；`volume_min > volume_max`、NaN/Infinity、`speed_range` 反向/非正/超界均安全归一化到桌面默认且不 panic；`clamp_volume`/`clamp_speed` 非有限值回落 100/1.0 并落在合法区间；与现有 `clamp_volume`/`clamp_speed` 在桌面区间结果一致。 |
| 6 | 初始化归一化（AVPlayer 风格能力） | 以 `volume_max=100`、`speed_range=0.5..=2.0`、`hwdec=[AutoSafe, Off]`、有限 `features` 构造 fake backend：`PlaybackController::new` 后 `config.volume=150→100`、`config.speed=3.0→2.0`、profile `overrides.speed→2.0`、`config.hwdec`/profile hwdec `NvDec→AutoSafe`；`snapshot.capabilities == caps`、`snapshot.hwdec_capabilities == [AutoSafe, Off]`、`snapshot.volume==100.0`、`snapshot.speed==2.0`、`snapshot.hwdec_requested==AutoSafe`；`controller.capabilities()` 与 `controller.hwdec_capabilities()` 一致。 |
| 7 | setter 归一化 | `set_volume(120)` 向 backend 发送 `SetVolume(100.0)`，snapshot/config 为 100；`set_speed(3.0)` 发送 `SetSpeed(2.0)`；`set_hwdec(NvDec)` 发送 `SetHwDecMode(AutoSafe)` 且 OSD/状态一致；`update_config` 对 unsupported hwdec/越界 volume/speed 归一化并持久化归一化值。 |
| 8 | 不支持命令预检查 | 能力不含 `GlslShaders`/`AudioTrackSelection`：调用 public 命令（如 `update_config` 触发 `SetGlslShaders` 或 `set_audio_track`）后 backend 命令通道**无**对应命令；不 panic；snapshot/config 保留期望值；仅第一次产生一次 warning（可用 `tracing` 订阅或 `last_error`/内部 `warned_unsupported_features` 断言）；直接构造越界 `SetVolume` 返回 `CoreError::InvalidInput`；`CoreError::UnsupportedFeature(feature).to_string()` 匹配 `unsupported playback feature: glsl_shaders`。 |
| 9 | `Load` 源不支持 | 能力无 `NetworkUriSource` 时 controller 经 `load...` / `send_command(Load Uri https://...)` 不向 backend 发送 `Load`，`snapshot.last_error` 含 `UnsupportedFeature(NetworkUriSource)`；`open_source` 不 panic。 |
| 10 | `CapabilitiesChanged` 动态更新 | 初始 desktop full，喂入 `PlaybackEvent::CapabilitiesChanged(limited_caps)`（revision=1）：controller 返回含 `ControllerEvent::StateChanged`，`snapshot.capabilities`/`hwdec_capabilities` 更新，`config` 与 `snapshot.volume`/`speed`/`hwdec_requested` 归一化；若 hwdec 解析变化则向 backend 发出对应 `SetHwDecMode`；若 `pending_backend_markers > 0`（加载中）该事件仍立即应用不被丢弃；随后 revision=0 的旧事件被忽略，revision=2 的新事件应用；能力变更后 `warned_unsupported_features` 重置。 |
| 11 | 事件兼容 | 现有 20 个 `PlaybackEvent` 变体的 serde 序列化形状不变；新增 `CapabilitiesChanged` 为 additive；`PlayerState::on_event(PlaybackEvent::CapabilitiesChanged(_))` 返回空 effects 不 panic。 |
| 12 | 现有回归 | 现有 `backend_hwdec_capabilities_filter_menu_and_normalize_unsupported_config`、`default_hwdec_capabilities_are_auto_safe_and_off`、OHOS `backend_contract.rs`/`bridge_contract.rs`/`wire_contract.rs` 全部通过；`lumina-ui` 测试/编译通过（新增 `PlayerSnapshot` 字段后所有字面量补齐）；`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` 通过。 |
| 13 | 平台验证范围 | Linux 主机运行上述全部；macOS/Windows/Android/iOS/OHOS 仅静态/CI 编译（本机无设备/交叉工具链时标为未验证）；OHOS workflow 保持 `cargo check --locked --target aarch64-unknown-linux-ohos -p lumina-core -p lumina-backend-ohos -p lumina-ohos-bridge` 通过（若 Beacon 把 `lumina-mobile-core` 加入 CRATES 也需通过）。 |

建议验收命令：

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p lumina-core --locked
cargo test -p lumina-backend-ohos --locked
cargo test --workspace --locked
# 有 OHOS CLT 工具链时：
cargo check --locked --target aarch64-unknown-linux-ohos \
  -p lumina-core -p lumina-backend-ohos -p lumina-ohos-bridge
```

---

## 7. 兼容性与风险

1. **枚举加法破坏穷尽匹配**：新增 `PlaybackEvent::CapabilitiesChanged` 和 `CoreError::UnsupportedFeature` 后，外部穷尽 match 会编译失败。核心内 `player_state.rs` 必须补空分支；其他 crate 若有穷尽匹配需同步补分支（本仓库 OHOS wire/contract 测试主要构造/比较事件，不预期破坏，但需全 workspace clippy/check 验证）。
2. **`PlayerSnapshot` 新字段**：公开结构体字面量（尤其 `lumina-ui`、`lumina-platform` 测试）若未写 `..PlayerSnapshot::default()` 会编译失败；Compass 需全量 `cargo check --workspace --all-targets` 并补齐。保留所有旧字段避免更多破坏。
3. **`AvPlayerBackend::capabilities()` 命名冲突**：trait 新增同名默认方法后，inherent 方法会遮蔽 trait 方法；必须按第 4 节与 Lantern 协调改名或限定调用，否则 bridge 可能误把 `PlaybackCapabilities` 当 `AvPlayerCapabilities` 或反之导致编译错误/序列化形状变化。
4. **默认方法递归陷阱**：`capabilities()` 默认调用 `hwdec_capabilities()`，因此后者默认实现必须保持具体值，不能反向调用 `capabilities().hwdec`。只覆写 `hwdec_capabilities()` 的旧后端（含测试 fake）由默认 `capabilities()` 自动包装；只覆写 `capabilities()` 的新后端由控制器读取 `capabilities().hwdec`，不要再混用 `hwdec_capabilities()`。
5. **空能力语义差异**：`HwDecCapabilities::modes` 为空仍表示“未报告/全部模式”（旧行为）；`PlaybackCapabilities::features` 为空表示“仅基线命令”，比桌面默认更保守，FFI/外部构造者不要混淆。`PlaybackCapabilities` 缺字段 serde 默认值给 `volume_max=150`、桌面 speed 范围，恶意/错误输入经 `sanitized()` 和 `clamp_*` 防 panic。
6. **配置归一化与共享 config**：移动端把 150% 音量/超范围倍速归一化为 100%/实际区间并可能随 `Config::save_to` 写回配置文件；跨平台共享 config 时移动端保存会收窄持久化值。桌面 `desktop_full` 保持 0–150 / 0.25–4.0，不受影响；需在 `docs/CONFIGURATION.md` 说明。
7. **范围/能力位重复语义**：`SetVolume` 同时受 `volume_max` 与 `VolumeBoost` 约束；backend 必须保证 `volume_max > 100` 时同时声明 `VolumeBoost`，`supports_command` 对 `>100` 两者都检查；`SpeedRange` 在 `sanitized()` 中被限制在桌面 `0.25..=4.0` 内（移动端可更窄），若未来需超出桌面范围要另行审议全局 `clamp_speed`/配置兼容。
8. **动态能力 revision**：`CapabilitiesChanged` 若 revision 低于已缓存值会被忽略；动态 backend 初始化返回值必须是最新 revision，之后每次变化递增且不得回退。静态 backend 保持 `revision=0` 且不发事件；发同 revision 幂等应用。
9. **控制器输出形状**：`CapabilitiesChanged` 复用 `ControllerEvent::StateChanged`，不新增事件变体；OHOS NAPI bridge 现有 `BridgeSnapshot` 投影不含新能力字段，不会因 `PlayerSnapshot` 新字段自动暴露，后续桥接需显式投影（additive）。
10. **未验证平台行为**：AVPlayer/Media3/OHOS 实际 speed 范围、字幕/轨道/截图/音频路由等能力均源自 Phase 0 源码/文档推断，需 Lantern/Skiff/Sextant 平台调研与真机验证后调整 `features`/`SpeedRange`/`volume_max`；不要提前在共享默认或 OHOS v1 中声明未验证能力。
