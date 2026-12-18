# W3 P2 核心体验跨平台合同说明（Android / iOS / HarmonyOS）

- 状态：Keel 提出的 W3 P2（Item 122）共享合同说明，基于当前 `main`（`61864be`）与已合并的 T2 能力合同、`docs/PARITY.md` v1。
- 范围：说明 `docs/PARITY.md` 中 P2「Core experience」七组能力在共享合同（`crates/lumina-mobile-core/src/ui_capabilities.rs`）与三平台实现之间的映射、平台等效行为、降级门控和验证边界。本说明不修改任何平台 crate、桥接、共享核心或 CI。
- 所有权：Keel 负责共享合同与纯数据辅助，并只读评审 Skiff/Sextant/Lantern 的 W3 PR；Skiff（Android）、Sextant（iOS/iPadOS）、Lantern（HarmonyOS 手机/平板/PC）在各自路径实现平台能力与桥接投影；`lumina-core`、`lumina-ui` 等共享层由 Compass 经 Helm 修改；共享文档/CI 由 Beacon 经 Helm 修改。

## 1. 共享合同映射总览

共享层不新增或复制任何 `BackendFeature` 标识或 `PlaybackCommand` 映射。`UiFeature`（39 项）、`UiCommand`（46 项）和 `UiCapabilitySnapshot` 的既有语义保持不变；P2 只做 additive 辅助类型：

- `UiCapabilitySnapshot` 新增 P2 谓词/分组：`supports_audio_track_selection`、`supports_subtitle_track_selection`、`supports_audio_subtitle_track_switching`、`supports_external_subtitles`、`supports_subtitle_style`、`supports_subtitle_visibility`、`supports_subtitle_delay`、`supports_subtitle_codepage`、`supports_secondary_subtitle`、`supports_subtitle_cue_seek`、`supports_preferred_languages`、`p2_subtitle_capabilities()` 与 `p2_view(platform)`。
- `UiP2SubtitleCapabilities`：仅从 T2 特性位派生字幕发现/基础样式/可见性/延迟/代码页/双语/按字幕定位/首选语言/音轨与字幕轨切换，`supports_discovery_and_styling()` 表示 P2 字幕基线（外部字幕发现 + 基础样式），`supports_track_switching()` 表示音轨与字幕轨切换均可用。
- `UiP2PlatformCapabilities`：六个无 T2 特性标识的平台级布尔标志，默认全部 `false`（未知/旧载荷即未声明支持，UI 隐藏或禁用，不得假设支持）。
- `UiP2Group` / `UiP2CapabilityView`：按 `docs/PARITY.md` 七个 P2 组汇总报告，`supports_group`、`supported_groups`、`unsupported_groups`；`ui_capabilities` 中未知/未来 feature 字符串继续原样保留，不因构造组合视图丢失。
- `lumina-core` 仍是能力合同与命令映射的唯一规范来源；共享层变化由 Helm -> Compass 处理并同步更新本 crate 的镜像表与测试。

| P2 组（`docs/PARITY.md`） | 共享合同来源 | Android（Skiff）等效行为 | iOS/iPadOS（Sextant）等效行为 | HarmonyOS 手机/平板/PC（Lantern）等效行为 |
| :--- | :--- | :--- | :--- | :--- |
| Subtitle discovery + basic styling | T2 `UiFeature` + `UiP2SubtitleCapabilities`（`external_subtitles`、`subtitle_style`、`subtitle_visibility`、`subtitle_delay`、`subtitle_codepage`、`secondary_subtitle`、`subtitle_cue_seek`、`preferred_languages`、`subtitle_track_selection`） | SAF/MediaStore 选择外挂字幕并加载（Media3/ExoPlayer `SubtitleConfiguration`），基础样式与可见性/延迟开关按真实支持位声明 | document picker/`UIDocumentPicker` 选择外挂字幕并交给 AVFoundation，样式与可见性/延迟开关按真实支持位声明 | 文件选择器/沙箱拷贝外挂字幕并交给 AVPlayer/ArkUI 字幕渲染，基础样式与开关按真实支持位声明 |
| Media library (scan/grid/resume) | 平台标志 `UiP2PlatformCapabilities::media_library`（无 T2 位，不做假映射） | MediaStore/SAF 扫描、Compose 网格、缩略图与断点续播持久化 | 文档选择器/安全作用域书签扫描、SwiftUI 网格、缩略图与断点续播持久化 | 文件选择器/媒体库扫描、ArkUI 网格、缩略图与断点续播持久化（三形态共用） |
| History / playlists / favorites / search | 平台标志 `history_playlists_favorites_search` | 共享持久化 schema/目录内保存历史、播放列表、收藏与搜索索引，Compose 页面展示 | 共享持久化 schema/目录内保存并 SwiftUI 展示，遵守沙箱与备份策略 | 共享持久化 schema/目录内保存并 ArkUI 展示，手机/平板/PC 共用数据层 |
| Themes / locale | 平台标志 `themes_locale` | Compose 主题/深色模式与本地化资源（含 zh-CN），不硬编码用户可见文案 | SwiftUI 主题/深色模式与本地化资源（含 zh-CN） | ArkUI 主题/深浅色与资源本地化；当前英文资源为缺口，不得声称已完成 |
| Background audio / mini player | 平台标志 `background_audio_mini_player` | 前台服务 + Media3 后台播放 + 通知/迷你播放条与音频焦点 | `AVAudioSession` 音频类别/后台模式 + 迷你播放器/画中画式控制 | 后台任务/长时任务配置 + AVPlayer 后台播放 + 迷你播放条/卡片（三形态适配） |
| System media session / integration | 平台标志 `media_session` | Media3 `MediaSession` + MediaSessionService/通知控制，与系统媒体控件同步 | `MPNowPlayingInfoCenter` + `MPRemoteCommandCenter` + `AVAudioSession` 中断处理 | `AVSession` + 系统播控中心/通知（手机/平板/PC 按可用能力降级） |
| Keyboard / pointer shortcuts | 平台标志 `keyboard_pointer_shortcuts` | 外接键盘/鼠标/触控快捷键与 Compose 焦点处理，平板/桌面形态可发现 | 外接键盘/指针/触控快捷键（含 iPadOS 键盘快捷键） | PC 键盘/鼠标与平板外接键盘/触控快捷键，ArkUI 事件与焦点处理 |

## 2. 桥接投影建议（additive）

- 桥接能力响应继续兼容旧字段；additive 输出共享 `UiCapabilitySnapshot` 可解析字段（features/hwdec/volume/speed/revision）并保留未知 feature。
- 平台级 P2 标志由各桥/壳 additive 暴露，建议字段形状与 `UiP2PlatformCapabilities` 一一对应：

```json
{
  "p2Capabilities": {
    "mediaLibrary": false,
    "historyPlaylistsFavoritesSearch": false,
    "themesLocale": false,
    "backgroundAudioMiniPlayer": false,
    "mediaSession": false,
    "keyboardPointerShortcuts": false
  }
}
```

- 上述示例键名可按各桥现有 wire 风格使用 camelCase 或 snake_case，但每个字段必须与本 crate `UiP2PlatformCapabilities` 的字段一一对应并在桥接测试中锁定；Rust 侧字段名保持 snake_case。
- 旧宿主缺少 `p2Capabilities` 时按 `UiP2PlatformCapabilities::default()`（全 `false`）处理；新增字段不得改变既有 `capabilities`/`init`/`health` 旧字段的值或类型。
- 各平台桥接测试至少覆盖：旧字段不变；新字段可解析；未知 feature 字符串保留；缺省平台标志全 `false`；声明为 `true` 的标志与已实现 UI 行为一致。

### 2.1 平台级标志语义

- `media_library`：扫描导入媒体、网格/列表展示、缩略图与断点续播入口可用；仅打开单个文件不得置 `true`。
- `history_playlists_favorites_search`：历史、播放列表、收藏及搜索均有持久化与 UI 入口，且复用共享数据库/目录约定。
- `themes_locale`：至少主题切换（含深色）与多语言资源接入完成；仍为英文硬编码时可保持 `false`。
- `background_audio_mini_player`：应用退后台或切走时可继续音频播放，并提供迷你/紧凑播放控制入口；仅普通暂停态 UI 不计入。
- `media_session`：系统媒体会话、外部媒体键/控制中心或通知播控与播放状态同步可用。
- `keyboard_pointer_shortcuts`：当前形态的键盘/指针/触控快捷键处理已接入并可在界面中发现，不以“有按钮点击”代替快捷键。

## 3. 平台实现与验收要点（Skiff / Sextant / Lantern）

- 每平台只声明已实现且经过测试的能力：不得把未实现的库、后台播放、AVSession/MediaSession/Now Playing、主题/本地化或快捷键标为 `true`；P1/P3 特性位同样只按真实支持声明。
- 平台实现必须复用共享 `lumina-core` 配置/数据库 schema 与沙箱目录注入（T3 `AppPaths` 路线），不在桥接中绕过持久化兼容约定；移动端所有者批准的豁免清单保持原样。
- Android（Skiff）：W3 PR 说明 MediaStore/SAF 权限与目录策略、Media3 字幕/后台/MediaSession 接法、Compose 主题与本地化资源、外接输入处理及对应宿主测试结果。
- iOS/iPadOS（Sextant）：W3 PR 说明 document picker/书签持久化、AVFoundation 字幕承载、`AVAudioSession`/Now Playing/远程控制配置、SwiftUI 本地化与模拟器构建结果（真机仍标记 UNVERIFIED）。
- HarmonyOS（Lantern）：W3 PR 说明沙箱文件与媒体扫描、AVPlayer 字幕渲染/样式限制、`AVSession`/后台长时任务、ArkUI 主题与中英文资源补齐、手机/平板/PC 三形态适配与构建结果。
- 三平台实现范围限于各自所有权路径（`android/**`、`crates/lumina-backend-android/**`、`crates/lumina-android-bridge/**`；`ios/**`、`crates/lumina-backend-ios/**`、`crates/lumina-ios-bridge/**`；`ohos/**`、`crates/lumina-backend-ohos/**`、`crates/lumina-ohos-bridge/**`），不要编辑 `crates/lumina-mobile-core/**` 或共享路径；发现共享合同缺口先回报 Helm/Keel。
- W3 PR 描述需列明：已落地 P2 组、仍为 `false`/UNVERIFIED 的项、执行过的本地/CI 命令与结果、共享合同版本引用（本 crate 的 P2 helper 与 `docs/t4-ffi-bridge-alignment.md` 对齐关系）。
- Keel 只读评审三平台 W3 PR：核对能力声明与真实实现一致、降级路径存在、旧 wire 兼容、测试覆盖与未验证项披露；不直接修改或代提交平台代码。

## 4. 降级与门控约定

- 未知/缺省能力一律按不支持处理：`UiP2PlatformCapabilities::default()` 全 `false`；`UiCapabilitySnapshot::default()` 无特性位。壳层对不支持项禁用/隐藏并给出可理解说明，绝不崩溃或静默失败。
- 字幕与音轨按细粒度位降级：外部字幕发现与基础样式分别检查；任一缺失时 P2 字幕组整体 `supports_group` 为 `false`，但其余布尔字段仍可独立控制对应控件。音轨/字幕轨切换仅在两者都支持时报告完整切换。
- 平台级 P2 标志只控制平台壳能力，不影响 `UiCapabilitySnapshot` 的核心播放/命令门控；核心命令仍通过既有 `supports_command`/`normalize_command` 路径。
- 旧宿主省略新增字段、未知未来 feature 字符串、无效数值边界都应继续安全解析；三平台为桥接/壳层补合同测试覆盖旧字段兼容、未知 feature 保留与降级行为。
- 主题/本地化、媒体会话、后台音频等平台组不得因核心特性位存在而自动宣称支持；反之核心字幕位也不得被平台标志覆盖或改写。

## 5. 未验证项（Linux 主机）

当前仅在 Linux 主机执行 `cargo fmt --all -- --check`、`cargo clippy -p lumina-mobile-core --all-targets -- -D warnings`、`cargo test -p lumina-mobile-core --locked` 与本 crate 静态检查。以下均为 **UNVERIFIED**，需各平台在具备工具链/设备的环境验证：

- Android：MediaStore/SAF 实际权限与扫描、Media3 字幕/MediaSession/前台服务、Compose 主题与本地化、外接键盘/指针事件、JNI 桥接真实调用、Gradle/真机运行。
- iOS/iPadOS：document picker/安全作用域书签、AVFoundation 字幕样式与延迟、`AVAudioSession` 后台音频、Now Playing/远程控制、SwiftUI 本地化、Xcode/模拟器/真机运行。
- HarmonyOS（手机/平板/PC）：文件选择器/沙箱拷贝、AVPlayer 字幕渲染与样式、`AVSession`/后台长时任务、ArkUI 主题/本地化资源、NAPI 桥接真实导出、DevEco/Hvigor 构建与三形态真机运行；现有 OHOS 壳英文资源与无共享主题/本地化层仍是已知缺口。
- 三平台真实持久化目录/SQLite 兼容、能力矩阵与设备行为一致性、后台/锁屏/媒体键生命周期、性能与耗电。
