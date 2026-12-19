// Generated from crates/lumina-ui/assets/i18n_catalog.tsv
// Schema: lumina-ui.i18n-catalog.v1 (stable Prism Key ids; en + zh_cn).
// The iOS-only entries are additive fallback labels for controls that have no
// Prism catalog key (Settings/Library/bridge chrome and ±10s seek labels); Prism
// entries keep their exact key ids and copy. Do not add a build-time dependency
// on lumina-ui.

import Foundation

/// In-app display language, independent of the system language.
public enum AppLocale: String, CaseIterable, Codable, Hashable, Sendable {
    case en
    case zhCn = "zh_cn"

    /// BCP-47 identifier used for SwiftUI environment localization.
    public var localeIdentifier: String {
        switch self {
        case .en: return "en"
        case .zhCn: return "zh-Hans"
        }
    }
}

/// One catalog entry with English and Simplified Chinese copy.
public struct LocalizedEntry: Codable, Equatable, Sendable {
    public let en: String
    public let zhCn: String

    public init(en: String, zhCn: String) {
        self.en = en
        self.zhCn = zhCn
    }

    /// Copy for `locale`; missing Chinese copy degrades to English.
    public func localized(for locale: AppLocale) -> String {
        switch locale {
        case .zhCn:
            return zhCn.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? en : zhCn
        case .en:
            return en
        }
    }
}

/// Stable localization lookups for the iOS shell.
///
/// Unknown/missing keys degrade to their English key id (never crash), and an
/// empty/whitespace translation degrades to English copy.
public enum L10n {
    public static let schemaId = "lumina-ui.i18n-catalog.v1"

    public static let catalog: [String: LocalizedEntry] = [
        "AppName": LocalizedEntry(en: "Lumina Player", zhCn: "Lumina Player"),
        "Cancel": LocalizedEntry(en: "Cancel", zhCn: "取消"),
        "Save": LocalizedEntry(en: "Save", zhCn: "保存"),
        "Reset": LocalizedEntry(en: "Reset", zhCn: "重置"),
        "Clear": LocalizedEntry(en: "Clear", zhCn: "清除"),
        "Play": LocalizedEntry(en: "Play", zhCn: "播放"),
        "Pause": LocalizedEntry(en: "Pause", zhCn: "暂停"),
        "Previous": LocalizedEntry(en: "Previous", zhCn: "上一首"),
        "Next": LocalizedEntry(en: "Next", zhCn: "下一首"),
        "Prev": LocalizedEntry(en: "Prev", zhCn: "上一项"),
        "Off": LocalizedEntry(en: "Off", zhCn: "关闭"),
        "On": LocalizedEntry(en: "On", zhCn: "开启"),
        "Close": LocalizedEntry(en: "Close", zhCn: "关闭"),
        "Refresh": LocalizedEntry(en: "Refresh", zhCn: "刷新"),
        "Library": LocalizedEntry(en: "Library", zhCn: "媒体库"),
        "NowPlaying": LocalizedEntry(en: "Now Playing", zhCn: "正在播放"),
        "SettingsTitle": LocalizedEntry(en: "Settings", zhCn: "设置"),
        "Volume": LocalizedEntry(en: "Volume", zhCn: "音量"),
        "Audio": LocalizedEntry(en: "Audio", zhCn: "音频"),
        "Video": LocalizedEntry(en: "Video", zhCn: "视频"),
        "TabSubtitles": LocalizedEntry(en: "Subtitles", zhCn: "字幕"),
        "TabAppearance": LocalizedEntry(en: "Appearance", zhCn: "外观"),
        "TabPlayback": LocalizedEntry(en: "Playback", zhCn: "播放"),
        "TabShortcuts": LocalizedEntry(en: "Shortcuts", zhCn: "快捷键"),
        "TabAudio": LocalizedEntry(en: "Audio", zhCn: "音频"),
        "TabVideo": LocalizedEntry(en: "Video", zhCn: "视频"),
        "SettingsVolume": LocalizedEntry(en: "Default volume", zhCn: "默认音量"),
        "SettingsSpeed": LocalizedEntry(en: "Default playback speed", zhCn: "默认播放速度"),
        "SettingsRepeat": LocalizedEntry(en: "Default repeat / shuffle mode", zhCn: "默认循环 / 随机模式"),
        "SettingsAutoLoadSubs": LocalizedEntry(en: "Auto-load sibling subtitles", zhCn: "自动加载同目录字幕"),
        "SettingsSubtitleFont": LocalizedEntry(en: "Subtitle font", zhCn: "字幕字体"),
        "SettingsFontSizes": LocalizedEntry(en: "Font sizes", zhCn: "字号"),
        "SettingsSubtitleScale": LocalizedEntry(en: "Subtitle scale", zhCn: "字幕缩放"),
        "SettingsSubtitlePosition": LocalizedEntry(en: "Vertical position", zhCn: "垂直位置"),
        "SettingsSubtitleBold": LocalizedEntry(en: "Bold text", zhCn: "粗体字幕"),
        "SettingsSubtitleColor": LocalizedEntry(en: "Text color", zhCn: "文字颜色"),
        "SettingsSubtitleBorderSize": LocalizedEntry(en: "Outline size", zhCn: "描边粗细"),
        "SettingsSubtitleBorderColor": LocalizedEntry(en: "Outline color", zhCn: "描边颜色"),
        "SettingsSubtitleBgOpacity": LocalizedEntry(en: "Background box opacity", zhCn: "背景框不透明度"),
        "SettingsLanguage": LocalizedEntry(en: "Language", zhCn: "语言"),
        "SettingsLanguageEn": LocalizedEntry(en: "English", zhCn: "English"),
        "SettingsLanguageZhCn": LocalizedEntry(en: "简体中文", zhCn: "简体中文"),
        "SettingsThemeMode": LocalizedEntry(en: "Theme Mode", zhCn: "主题模式"),
        "SettingsThemeSystem": LocalizedEntry(en: "Follow System", zhCn: "跟随系统"),
        "SettingsThemeDark": LocalizedEntry(en: "Dark", zhCn: "深色"),
        "SettingsThemeLight": LocalizedEntry(en: "Light", zhCn: "浅色"),
        "SettingsAccent": LocalizedEntry(en: "Accent Color", zhCn: "强调色"),
        "AccentSky": LocalizedEntry(en: "Sky", zhCn: "天蓝"),
        "AccentViolet": LocalizedEntry(en: "Violet", zhCn: "紫罗兰"),
        "AccentEmerald": LocalizedEntry(en: "Emerald", zhCn: "翡翠绿"),
        "AccentAmber": LocalizedEntry(en: "Amber", zhCn: "琥珀"),
        "AccentRose": LocalizedEntry(en: "Rose", zhCn: "玫瑰"),
        "AccentCoral": LocalizedEntry(en: "Coral", zhCn: "珊瑚"),
        "SettingsShortcutsHint": LocalizedEntry(en: "Use chords like space, f, shift-v or ctrl-u. Invalid or empty chords block saving.", zhCn: "使用类似 space、f、shift-v 或 ctrl-u 的按键组合。无效或空的组合会阻止保存。"),
        "LoadExternalSubtitle": LocalizedEntry(en: "Load External Subtitle…", zhCn: "加载外部字幕…"),
        "TranscriptLoadSubtitle": LocalizedEntry(en: "Load Subtitle…", zhCn: "加载字幕…"),
        "TranscriptEmpty": LocalizedEntry(en: "No external subtitle loaded", zhCn: "尚未加载外部字幕"),
        "TranscriptEmptyHint": LocalizedEntry(en: "Load an .srt, .vtt or .ass file from the Subtitles menu or drop it onto the player.", zhCn: "从字幕菜单加载 .srt、.vtt 或 .ass 文件，或将文件拖入播放器。"),
        "PlaylistEmpty": LocalizedEntry(en: "Playlist is empty", zhCn: "播放列表为空"),
        "PlaylistEmptyHint": LocalizedEntry(en: "Open a file or folder, or drop media anywhere in the window.", zhCn: "打开文件或文件夹，或将媒体拖入窗口。"),
        "WelcomeOpenFile": LocalizedEntry(en: "Open File", zhCn: "打开文件"),
        "WelcomeOpenUrl": LocalizedEntry(en: "Open URL", zhCn: "打开链接"),
        "InfoTracks": LocalizedEntry(en: "Tracks & Structure", zhCn: "轨道与结构"),
        "InfoAudioTracks": LocalizedEntry(en: "Audio tracks", zhCn: "音轨"),
        "InfoSubtitleTracks": LocalizedEntry(en: "Subtitle tracks", zhCn: "字幕轨"),
        "Chapters": LocalizedEntry(en: "Chapters", zhCn: "章节"),
        "CtxSubtitles": LocalizedEntry(en: "Subtitles…", zhCn: "字幕…"),
        "CtxFullscreen": LocalizedEntry(en: "Fullscreen", zhCn: "全屏"),
        "CtxSettings": LocalizedEntry(en: "Settings…", zhCn: "设置…"),
        "CtxOpen": LocalizedEntry(en: "Open", zhCn: "打开"),
        "CtxOpenFile": LocalizedEntry(en: "Open File…", zhCn: "打开文件…"),
        "CtxOpenUrl": LocalizedEntry(en: "Open URL…", zhCn: "打开链接…"),
        "ActionPlayPause": LocalizedEntry(en: "Play / Pause", zhCn: "播放 / 暂停"),
        "ActionSeekBackward": LocalizedEntry(en: "Seek Backward 5s", zhCn: "后退 5 秒"),
        "ActionSeekForward": LocalizedEntry(en: "Seek Forward 5s", zhCn: "前进 5 秒"),
        "ActionSeekBackwardLarge": LocalizedEntry(en: "Seek Backward 30s", zhCn: "后退 30 秒"),
        "ActionSeekForwardLarge": LocalizedEntry(en: "Seek Forward 30s", zhCn: "前进 30 秒"),
        "ActionVolumeUp": LocalizedEntry(en: "Volume Up", zhCn: "音量加"),
        "ActionVolumeDown": LocalizedEntry(en: "Volume Down", zhCn: "音量减"),
        "ActionMute": LocalizedEntry(en: "Mute / Unmute", zhCn: "静音 / 取消静音"),
        "ActionFullscreen": LocalizedEntry(en: "Toggle Fullscreen", zhCn: "切换全屏"),
        "ActionExitFullscreen": LocalizedEntry(en: "Exit Fullscreen / Close", zhCn: "退出全屏 / 关闭"),
        "ActionSpeedDown": LocalizedEntry(en: "Speed Down", zhCn: "减速"),
        "ActionSpeedUp": LocalizedEntry(en: "Speed Up", zhCn: "加速"),
        "ActionSpeedReset": LocalizedEntry(en: "Reset Speed", zhCn: "重置速度"),
        "ActionCycleSubtitle": LocalizedEntry(en: "Cycle Subtitle", zhCn: "切换字幕"),
        "ActionCycleAudio": LocalizedEntry(en: "Cycle Audio Track", zhCn: "切换音轨"),
        "ActionNext": LocalizedEntry(en: "Next Item", zhCn: "下一项"),
        "ActionPrevious": LocalizedEntry(en: "Previous Item", zhCn: "上一项"),
        "ActionToggleSubVisibility": LocalizedEntry(en: "Toggle Subtitle Visibility", zhCn: "切换字幕可见性"),
        "ActionOpenSettings": LocalizedEntry(en: "Open Settings", zhCn: "打开设置"),
        "ResetDefaults": LocalizedEntry(en: "Reset Defaults", zhCn: "恢复默认"),
        "StatsStatus": LocalizedEntry(en: "Status", zhCn: "状态"),
        "InfoYes": LocalizedEntry(en: "Yes", zhCn: "是"),
        "InfoNo": LocalizedEntry(en: "No", zhCn: "否"),
        "RepeatOff": LocalizedEntry(en: "Repeat Off", zhCn: "不循环"),
        "RepeatAll": LocalizedEntry(en: "Repeat All", zhCn: "列表循环"),
        "RepeatOne": LocalizedEntry(en: "Repeat One", zhCn: "单曲循环"),
        "Shuffle": LocalizedEntry(en: "Shuffle", zhCn: "随机播放"),
        "StatusIdle": LocalizedEntry(en: "Idle", zhCn: "空闲"),
        "StatusLoading": LocalizedEntry(en: "Loading", zhCn: "加载中"),
        "StatusPlaying": LocalizedEntry(en: "Playing", zhCn: "播放中"),
        "StatusPaused": LocalizedEntry(en: "Paused", zhCn: "已暂停"),
        "StatusStopped": LocalizedEntry(en: "Stopped", zhCn: "已停止"),
        "LoadingEllipsis": LocalizedEntry(en: "Loading…", zhCn: "加载中…"),
        "PlaybackSpeed": LocalizedEntry(en: "Playback Speed", zhCn: "播放速度"),
        "SubtitleScale": LocalizedEntry(en: "Subtitle Scale", zhCn: "字幕缩放"),
        "SubtitlePosition": LocalizedEntry(en: "Subtitle Position", zhCn: "字幕位置"),
        "SubtitleDelay": LocalizedEntry(en: "Subtitle Delay", zhCn: "字幕延迟"),
        "P2SubtitleDiscovery": LocalizedEntry(en: "Subtitle discovery", zhCn: "字幕发现"),
        "P2SubtitleDiscoveryHint": LocalizedEntry(en: "Find sidecar and online subtitles for the current media", zhCn: "为当前媒体查找同目录及在线字幕"),
        "P2SubtitlesNotFound": LocalizedEntry(en: "No subtitles found for this media", zhCn: "未找到此媒体的字幕"),
        "P2SubtitleStyling": LocalizedEntry(en: "Subtitle appearance", zhCn: "字幕外观"),
        "P2SubtitleStylingHint": LocalizedEntry(en: "Adjust font, size, outline and background", zhCn: "调整字体、字号、描边和背景"),
        "P2ThemeLocale": LocalizedEntry(en: "Theme & Locale", zhCn: "主题与语言"),
        "P2ThemeLocaleHint": LocalizedEntry(en: "Choose light, dark or system appearance and the display language", zhCn: "选择浅色、深色或跟随系统外观以及显示语言"),
        "P2LanguageHint": LocalizedEntry(en: "Choose the app display language", zhCn: "选择应用显示语言"),
        "P2ThemeHint": LocalizedEntry(en: "Choose light, dark or follow the system theme", zhCn: "选择浅色、深色或跟随系统主题"),
        "P2KeyboardShortcuts": LocalizedEntry(en: "Keyboard Shortcuts", zhCn: "键盘快捷键"),
        "P2RemoteShortcuts": LocalizedEntry(en: "Remote Control Shortcuts", zhCn: "遥控器快捷键"),
        "P2MediaKeyShortcuts": LocalizedEntry(en: "Media Key Shortcuts", zhCn: "媒体键快捷键"),
        "P2ShortcutsHint": LocalizedEntry(en: "Configure shortcuts available on this device", zhCn: "配置此设备上可用的快捷键"),
        "ExemptActionUnavailable": LocalizedEntry(en: "Unavailable on this platform", zhCn: "此平台不可用"),
        "ExemptExplanation": LocalizedEntry(en: "{0} is not available on this platform.", zhCn: "{0} 在此平台上不可用。"),
        "ExemptExplanationHint": LocalizedEntry(en: "This feature requires desktop-only tooling and is disabled on this platform; other playback features still work.", zhCn: "此功能需要桌面专用工具，在此平台上已禁用；其他播放功能仍可正常使用。"),
        "ExemptDisabledNote": LocalizedEntry(en: "Disabled on this platform to avoid unsupported behavior.", zhCn: "此功能在此平台上已禁用，以避免出现不受支持的行为。"),
        "ExemptShadersTitle": LocalizedEntry(en: "GLSL Shaders & mpv Filters", zhCn: "GLSL 着色器与 mpv 滤镜"),
        "ExemptShadersUnavailable": LocalizedEntry(en: "GLSL shaders and mpv-only filters are not available on this platform", zhCn: "此平台不提供 GLSL 着色器和 mpv 专用滤镜"),
        "ExemptShadersHint": LocalizedEntry(en: "Debanding, motion interpolation and custom mpv filter graphs require the desktop mpv renderer and are unavailable on mobile platforms.", zhCn: "去色带、运动插值和自定义 mpv 滤镜图需要桌面 mpv 渲染器，在移动平台上不可用。"),
        "ExemptYtdlpTitle": LocalizedEntry(en: "yt-dlp Stream Resolution", zhCn: "yt-dlp 流解析"),
        "ExemptYtdlpUnavailable": LocalizedEntry(en: "yt-dlp stream resolution is unavailable on this platform", zhCn: "此平台无法使用 yt-dlp 解析流"),
        "ExemptYtdlpHint": LocalizedEntry(en: "Direct HTTP, HTTPS and HLS links still play; open the media URL directly.", zhCn: "直接 HTTP、HTTPS 和 HLS 链接仍可播放；请直接打开媒体链接。"),
        "ExemptOpenDirectUrl": LocalizedEntry(en: "Open Direct URL", zhCn: "打开直接链接"),
        "ExemptFfmpegTitle": LocalizedEntry(en: "ffmpeg Export & Extraction", zhCn: "ffmpeg 导出与提取"),
        "ExemptFfmpegUnavailable": LocalizedEntry(en: "Clip export, contact sheets, subtitle burn-in and embedded transcript extraction are unavailable on this platform", zhCn: "此平台无法使用片段导出、缩略图拼板、字幕烧录和内嵌字幕文本提取"),
        "ExemptFfmpegHint": LocalizedEntry(en: "These tools rely on the external ffmpeg CLI, which is unavailable in the mobile sandbox.", zhCn: "这些工具依赖外部 ffmpeg 命令行工具，在移动沙箱中不可用。"),
        "ExemptTranscriptExtractionUnavailable": LocalizedEntry(en: "Embedded transcript extraction is unavailable on this platform", zhCn: "此平台无法提取内嵌字幕文本"),
        "OsdNoMediaLoaded": LocalizedEntry(en: "No media loaded", zhCn: "尚未加载媒体"),
        "AutoLabel": LocalizedEntry(en: "Auto", zhCn: "自动"),
        "AudioEqualizer": LocalizedEntry(en: "Audio Equalizer", zhCn: "音频均衡器"),
        "OpenUrlTitle": LocalizedEntry(en: "Open URL", zhCn: "打开链接"),
        "OpenUrlSubtitle": LocalizedEntry(en: "Play a network stream or URL", zhCn: "播放网络流或链接"),
        "OpenUrlHint": LocalizedEntry(en: "Enter a network stream URL (http, https, rtsp, rtmp, mms…).", zhCn: "输入网络流地址（http、https、rtsp、rtmp、mms…）。"),
        "OpenUrlPlaceholder": LocalizedEntry(en: "https://example.com/stream.m3u8", zhCn: "https://example.com/stream.m3u8"),
        "TrackFallback": LocalizedEntry(en: "Track {0}", zhCn: "曲目 {0}"),
        "Add": LocalizedEntry(en: "Add", zhCn: "添加"),
        "SettingsBridge": LocalizedEntry(en: "Bridge", zhCn: "桥接"),
        "SettingsDetail": LocalizedEntry(en: "Detail", zhCn: "详情"),
        "SettingsCapabilities": LocalizedEntry(en: "Capabilities", zhCn: "能力"),
        "SettingsGenericFeatures": LocalizedEntry(en: "Generic Features", zhCn: "通用特性"),
        "SettingsVolumeRange": LocalizedEntry(en: "Volume Range", zhCn: "音量范围"),
        "SettingsSpeedRange": LocalizedEntry(en: "Speed Range", zhCn: "速度范围"),
        "SettingsHwDecode": LocalizedEntry(en: "HW Decode", zhCn: "硬件解码"),
        "SettingsPlaybackDefaults": LocalizedEntry(en: "Playback Defaults", zhCn: "播放默认值"),
        "SettingsQueueMode": LocalizedEntry(en: "Queue Mode", zhCn: "队列模式"),
        "SettingsAutoplay": LocalizedEntry(en: "Autoplay on Open", zhCn: "打开时自动播放"),
        "SettingsPlatformFeatures": LocalizedEntry(en: "Platform Features", zhCn: "平台特性"),
        "SettingsApp": LocalizedEntry(en: "App", zhCn: "应用"),
        "SettingsVersion": LocalizedEntry(en: "Version", zhCn: "版本"),
        "SettingsBundleId": LocalizedEntry(en: "Bundle ID", zhCn: "包标识符"),
        "SettingsPlatform": LocalizedEntry(en: "Platform", zhCn: "平台"),
        "SettingsNotLoaded": LocalizedEntry(en: "Not loaded", zhCn: "未加载"),
        "SettingsSupported": LocalizedEntry(en: "Supported", zhCn: "支持"),
        "SettingsUnavailable": LocalizedEntry(en: "Unavailable", zhCn: "不可用"),
        "SettingsLocalPlayback": LocalizedEntry(en: "Local playback", zhCn: "本地播放"),
        "SettingsDirectUrls": LocalizedEntry(en: "Direct URLs / HLS", zhCn: "直链 / HLS"),
        "SettingsEmbeddedTrackSelection": LocalizedEntry(en: "Embedded track selection", zhCn: "内嵌轨道选择"),
        "SettingsExternalSubtitles": LocalizedEntry(en: "External subtitles", zhCn: "外挂字幕"),
        "SettingsAssStyling": LocalizedEntry(en: "ASS styling", zhCn: "ASS 样式"),
        "SettingsAbLoop": LocalizedEntry(en: "A-B loop", zhCn: "A-B 循环"),
        "SettingsScreenshots": LocalizedEntry(en: "Screenshots", zhCn: "截图"),
        "SettingsAudioEqualizer": LocalizedEntry(en: "Audio equalizer", zhCn: "音频均衡器"),
        "SettingsYtdlFfmpeg": LocalizedEntry(en: "yt-dlp / ffmpeg", zhCn: "yt-dlp / ffmpeg"),
        "SettingsAbout": LocalizedEntry(en: "About", zhCn: "关于"),
        "SettingsPlatformValue": LocalizedEntry(en: "iOS / iPadOS 18.0+", zhCn: "iOS / iPadOS 18.0+"),
        "SettingsSubtitleOutline": LocalizedEntry(en: "Outline", zhCn: "描边"),
        "SettingsSubtitleOverlayNote": LocalizedEntry(en: "Custom styling applies to external sidecar documents; embedded tracks use AVFoundation rendering.", zhCn: "自定义样式适用于外挂字幕文档；内嵌字幕由 AVFoundation 渲染。"),
        "SettingsSubtitleRangeNote": LocalizedEntry(en: "iOS caps font scale at 250% and background opacity at 85% to match config.toml persistence.", zhCn: "iOS 将字体缩放限制为 250%，背景不透明度限制为 85%，以与 config.toml 持久化保持一致。"),
        "ExemptSectionTitle": LocalizedEntry(en: "Unavailable / Exempt", zhCn: "不可用 / 豁免"),
        "PlayerSubtitleStyleButton": LocalizedEntry(en: "Subtitle appearance", zhCn: "字幕外观"),
        "PlayerTracks": LocalizedEntry(en: "Tracks", zhCn: "轨道"),
        "PlayerNoSelectableTracks": LocalizedEntry(en: "No selectable tracks", zhCn: "没有可选轨道"),
        "PlayerUnavailableOnBuild": LocalizedEntry(en: "Unavailable on this build", zhCn: "此版本不可用"),
        "PlayerSubtitleOverlayUnavailable": LocalizedEntry(en: "External subtitle overlay is unavailable on this build", zhCn: "此版本不提供外挂字幕叠加"),
        "ShortcutUnavailable": LocalizedEntry(en: "Hardware keyboard shortcuts are unavailable on this build", zhCn: "此版本不支持硬件键盘快捷键"),
        "ShortcutActionSeekBackward10": LocalizedEntry(en: "Seek Backward 10s", zhCn: "后退 10 秒"),
        "ShortcutActionSeekForward10": LocalizedEntry(en: "Seek Forward 10s", zhCn: "前进 10 秒"),
        "SettingsNoSelectableTracks": LocalizedEntry(en: "No selectable tracks", zhCn: "没有可选轨道"),
        "SettingsLanguageLabel": LocalizedEntry(en: "Language", zhCn: "语言"),
        "SubtitlesTitle": LocalizedEntry(en: "Subtitles", zhCn: "字幕"),
        "CancelLabel": LocalizedEntry(en: "Cancel", zhCn: "取消"),
        "IOSBridgeNotInitialized": LocalizedEntry(en: "Bridge not initialized", zhCn: "桥接尚未初始化"),
        "IOSBridgeInitFailed": LocalizedEntry(en: "Bridge init failed", zhCn: "桥接初始化失败"),
        "IOSBridgeLinked": LocalizedEntry(en: "Bridge {0} linked", zhCn: "已连接桥接 {0}"),
        "IOSBridgeLinkedDetail": LocalizedEntry(en: "Rust static library linked via C ABI", zhCn: "已通过 C ABI 链接 Rust 静态库"),
        "IOSBridgeUnavailableVersion": LocalizedEntry(en: "Bridge {0} unavailable", zhCn: "桥接 {0} 不可用"),
        "IOSBridgeCapabilitiesFailed": LocalizedEntry(en: "Capabilities could not be loaded", zhCn: "无法加载能力信息"),
        "IOSBridgeUnavailable": LocalizedEntry(en: "Bridge unavailable", zhCn: "桥接不可用"),
        "IOSBridgeVersionError": LocalizedEntry(en: "{0}: {1}", zhCn: "{0}：{1}"),
        "IOSOpenFiles": LocalizedEntry(en: "Open Files", zhCn: "打开文件"),
        "IOSAddFilesToQueue": LocalizedEntry(en: "Add Files to Queue", zhCn: "添加文件到队列"),
        "IOSAddUrlToQueue": LocalizedEntry(en: "Add URL to Queue", zhCn: "添加链接到队列"),
        "IOSClearQueue": LocalizedEntry(en: "Clear Queue", zhCn: "清空队列"),
        "IOSNoMediaInQueue": LocalizedEntry(en: "No Media in Queue", zhCn: "队列中没有媒体"),
        "IOSOpenLocalOrUrlHint": LocalizedEntry(en: "Open local files or add a direct http(s)/HLS URL to start playing.", zhCn: "打开本地文件或添加直链 http(s)/HLS URL 开始播放。"),
        "IOSFileDescriptor": LocalizedEntry(en: "File descriptor {0}", zhCn: "文件描述符 {0}"),
        "IOSDirectUrlSection": LocalizedEntry(en: "Direct URL / HLS", zhCn: "直链 / HLS"),
        "IOSAddToQueue": LocalizedEntry(en: "Add to Queue", zhCn: "添加到队列"),
        "IOSAddUrlTitle": LocalizedEntry(en: "Add URL", zhCn: "添加链接"),
        "IOSUrlRequired": LocalizedEntry(en: "Enter a URL to open.", zhCn: "请输入要打开的链接。"),
        "IOSInvalidHttpUrl": LocalizedEntry(en: "Enter a valid http(s) URL (for example https://example.com/stream.m3u8).", zhCn: "请输入有效的 http(s) 链接（例如 https://example.com/stream.m3u8）。"),
        "IOSNetworkUnsupported": LocalizedEntry(en: "Network playback is not supported on this build.", zhCn: "此版本不支持网络播放。"),
        "IOSNoFilesSelected": LocalizedEntry(en: "No files were selected.", zhCn: "未选择任何文件。"),
        "IOSAddedQueueItems": LocalizedEntry(en: "Added {0} item(s) to the queue", zhCn: "已将 {0} 个项目添加到队列"),
        "IOSAddedUrlToQueue": LocalizedEntry(en: "Added URL to the queue", zhCn: "已将链接添加到队列"),
        "IOSQueueCleared": LocalizedEntry(en: "Queue cleared", zhCn: "队列已清空"),
        "IOSSubtitleFolderAccessDenied": LocalizedEntry(en: "Subtitle folder access was denied. Choose the folder explicitly or load a subtitle file…", zhCn: "无法访问字幕文件夹。请明确选择文件夹或加载字幕文件…"),
        "IOSSubtitleFolderInvalid": LocalizedEntry(en: "The selected subtitle location is not a folder.", zhCn: "所选字幕位置不是文件夹。"),
        "IOSSubtitleNeedsFolderAccess": LocalizedEntry(en: "This sidecar is outside the active security scope. Choose its folder or load the subtitle file…", zhCn: "此外挂字幕不在当前安全作用域内。请选择其文件夹或加载字幕文件…"),
        "IOSChooseSubtitleFolder": LocalizedEntry(en: "Choose Folder for Sidecars…", zhCn: "选择外挂字幕文件夹…"),
        "IOSSubtitleSearchFolders": LocalizedEntry(en: "Scoped subtitle folders", zhCn: "已授权的字幕文件夹"),
        "IOSSubtitleFolderPickHint": LocalizedEntry(en: "For media picked from Files, choose its folder to discover sidecars; explicit file import always works.", zhCn: "对于从“文件”选择的媒体，请选择其所在文件夹以发现同目录字幕；始终可以直接导入字幕文件。"),
    ]

    public static var allKeys: [String] { catalog.keys.sorted() }

    public static func hasKey(_ key: String) -> Bool { catalog[key] != nil }

    /// Look up `key` for `locale`; missing keys degrade to the key id, and
    /// missing/empty Chinese copy degrades to English.
    public static func string(_ key: String, locale: AppLocale) -> String {
        guard let entry = catalog[key] else { return key }
        let value = entry.localized(for: locale)
        return value.isEmpty ? key : value
    }

    /// Look up and substitute `{0}`, `{1}`, ... placeholders.
    public static func format(_ key: String, locale: AppLocale, _ args: [String]) -> String {
        var text = string(key, locale: locale)
        for (index, arg) in args.enumerated() {
            text = text.replacingOccurrences(of: "{\(index)}", with: arg)
        }
        return text
    }
}
