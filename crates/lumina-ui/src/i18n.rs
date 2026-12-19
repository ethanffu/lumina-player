//! Compile-time-checked, zero-dependency internationalization (English /
//! 简体中文).

use lumina_core::backend::TrackLabel;
use lumina_core::{
    AspectRatio, AudioNormalization, BookmarkExportFormat, ChapterInfo, ChapterSkipKind,
    DanmakuRegion, DeinterlaceMode, ExportFormat, HwDecMode, Language, OsdMessage, QueueSortBy,
    RepeatMode, SkipChapterMode, SmartPlaylistFolderScope, SmartPlaylistMediaKind,
    SmartPlaylistResume, SmartPlaylistSort, SmartPlaylistWatched, StreamQuality, ToneMappingMode,
    TrackInfo, VideoCropMode, format_speed,
};

/// Resolved display locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Locale {
    En,
    ZhCn,
}

impl Locale {
    pub const ALL: [Locale; 2] = [Locale::En, Locale::ZhCn];

    pub fn from_language(language: Language) -> Self {
        match language.resolve_locale() {
            Language::ZhCn => Locale::ZhCn,
            _ => Locale::En,
        }
    }

    /// Translate a key for this locale.
    pub fn text(self, key: Key) -> &'static str {
        translate(self, key)
    }

    /// Translate a key, replacing `{0}`, `{1}`, ... placeholders.
    pub fn fmt(self, key: Key, args: &[&str]) -> String {
        let mut text = translate(self, key).to_string();
        for (index, value) in args.iter().enumerate() {
            text = text.replace(&format!("{{{index}}}"), value);
        }
        text
    }
}

impl From<Language> for Locale {
    fn from(value: Language) -> Self {
        Self::from_language(value)
    }
}

/// Stable category metadata for machine-readable i18n catalog exports.
///
/// Existing desktop keys are [`Common`](KeyCategory::Common); additive
/// mobile-parity keys are grouped into [`P2`](KeyCategory::P2),
/// [`P3`](KeyCategory::P3) and owner-approved mobile
/// [`Exemption`](KeyCategory::Exemption) explanations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCategory {
    Common,
    P2,
    P3,
    Exemption,
}

impl KeyCategory {
    pub const ALL: [KeyCategory; 4] = [
        KeyCategory::Common,
        KeyCategory::P2,
        KeyCategory::P3,
        KeyCategory::Exemption,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::P2 => "p2",
            Self::P3 => "p3",
            Self::Exemption => "exemption",
        }
    }
}

/// Machine-readable i18n catalog schema identifier and location.
///
/// The checked-in export lives at `crates/lumina-ui/assets/i18n_catalog.tsv`
/// and is included as [`I18N_CATALOG_ASSET`]. It is tab-separated with
/// columns `id`, `category`, `en`, `zh_cn`; comment lines start with `#`.
/// `id` is the stable [`Key::stable_id`] (the Rust variant name), and
/// `category` is [`KeyCategory::as_str`]. Existing desktop keys use category
/// `common`; additive mobile-parity keys use `p2`, `p3` or `exemption`.
/// Tabs, newlines and backslashes in copy are escaped as `\t`, `\n` and `\\`.
/// The catalog is kept in sync with [`Key::ALL`] and [`translate`] by tests in
/// this module.
pub const I18N_CATALOG_SCHEMA: &str = "lumina-ui.i18n-catalog.v1";
pub const I18N_CATALOG_ASSET: &str = include_str!("../assets/i18n_catalog.tsv");

/// Machine-readable mapping from shared `lumina_core::ParityFeature`
/// identifiers to stable i18n catalog key ids.
///
/// The checked-in export lives at
/// `crates/lumina-ui/assets/parity_feature_keys.tsv` and is included as
/// [`I18N_PARITY_FEATURE_MAP_ASSET`]. It is tab-separated with columns
/// `feature` and `keys`; comment lines start with `#`. `feature` is the stable
/// [`lumina_core::ParityFeature::as_str`] snake_case identifier, and `keys` is
/// a comma-separated list of [`Key::stable_id`] values. Every
/// [`lumina_core::ParityFeature::ALL`] identifier appears exactly once, every
/// mapped key exists in [`Key::ALL`], and no unknown identifiers are allowed;
/// tests in this module keep the mapping pinned to the shared contract.
pub const I18N_PARITY_FEATURE_MAP_SCHEMA: &str = "lumina-ui.parity-feature-keys.v1";
pub const I18N_PARITY_FEATURE_MAP_ASSET: &str = include_str!("../assets/parity_feature_keys.tsv");

macro_rules! catalog {
    (
        $($variant:ident => $en:expr, $zh:expr;)*
        $(@$category:ident $parity_variant:ident => $parity_en:expr, $parity_zh:expr;)*
    ) => {
        /// Every user-visible UI string key.
        ///
        /// Stable identifiers are the variant names ([`Key::stable_id`]);
        /// parity categories are exposed by [`Key::category`]. The
        /// machine-readable export schema and format are documented on
        /// [`I18N_CATALOG_ASSET`].
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Key {
            $($variant,)+
            $($parity_variant,)+
        }

        impl Key {
            pub const ALL: &'static [Key] = &[$(Key::$variant,)+ $(Key::$parity_variant,)+];

            /// Stable identifier used by the machine-readable catalog export.
            pub const fn stable_id(self) -> &'static str {
                match self {
                    $(Key::$variant => stringify!($variant),)+
                    $(Key::$parity_variant => stringify!($parity_variant),)+
                }
            }

            /// Parity catalog category for this key.
            pub const fn category(self) -> KeyCategory {
                match self {
                    $(Key::$variant => KeyCategory::Common,)+
                    $(Key::$parity_variant => KeyCategory::$category,)+
                }
            }
        }

        /// Translate `key` for `locale`. Exhaustive matching guarantees both
        /// locales define every key at compile time.
        pub fn translate(locale: Locale, key: Key) -> &'static str {
            match (locale, key) {
                $( (Locale::En, Key::$variant) => $en, (Locale::ZhCn, Key::$variant) => $zh, )+
                $( (Locale::En, Key::$parity_variant) => $parity_en, (Locale::ZhCn, Key::$parity_variant) => $parity_zh, )+
            }
        }
    };
}

catalog! {
    // General / common
    AppName => "Lumina Player", "Lumina Player";
    Cancel => "Cancel", "取消";
    Save => "Save", "保存";
    Create => "Create", "创建";
    Rename => "Rename", "重命名";
    Reset => "Reset", "重置";
    Cycle => "Cycle", "循环";
    Clear => "Clear", "清除";
    Play => "Play", "播放";
    Pause => "Pause", "暂停";
    PlayNow => "Play Now", "立即播放";
    Enqueue => "Enqueue", "加入队列";
    PlayAll => "Play All", "全部播放";
    Previous => "Previous", "上一首";
    Next => "Next", "下一首";
    Prev => "Prev", "上一项";
    Off => "Off", "关闭";
    Video => "Video", "视频";
    Audio => "Audio", "音频";
    All => "All", "全部";
    Search => "Search", "搜索";
    Close => "Close", "关闭";
    Favorite => "Favorite", "收藏";
    Unfavorite => "Unfavorite", "取消收藏";
    AddToFavorites => "Add to Favorites", "添加到收藏";
    RemoveFromFavorites => "Remove Favorite", "取消收藏";
    Add => "Add", "添加";
    Refresh => "Refresh", "刷新";
    Center => "Center", "居中";
    Rescan => "Rescan", "重新扫描";
    Scanning => "Scanning…", "正在扫描…";
    ChooseFolder => "Choose Folder…", "选择文件夹…";
    Default => "Default", "默认";
    Format => "Format", "格式";
    Unknown => "Unknown", "未知";
    UnknownArtist => "Unknown Artist", "未知艺术家";
    Empty => "Empty", "空";
    Playlist => "Playlist", "播放列表";
    Library => "Library", "媒体库";
    Favorites => "Favorites", "收藏";
    Saved => "Saved", "已保存";
    History => "History", "历史";
    Queue => "Queue", "队列";

    // Title bar / welcome / loading / buffering
    HwBadgeSoftware => "SW", "软解";
    HwBadge => "HW {0}", "硬解 {0}";
    WelcomeOpenFile => "Open File", "打开文件";
    WelcomeOpenFolder => "Open Folder", "打开文件夹";
    WelcomeOpenUrl => "Open URL", "打开链接";
    WelcomeTagline => "A fast, native media player. Open a file or drop media anywhere in this window.", "快速、原生的媒体播放器。打开文件或将媒体拖入窗口任意位置。";
    WelcomeLastSession => "Last session: {0} — press Space to continue", "上次会话：{0} — 按空格键继续";
    LoadingMedia => "Loading {0}…", "正在加载 {0}…";
    PreparingPlayback => "Preparing playback", "正在准备播放";
    Buffering => "Buffering…", "缓冲中…";
    BufferingPercent => "Buffering… {0}%", "缓冲中… {0}%";

    // UI OSD messages
    LyricsLoaded => "Lyrics loaded: {0}", "歌词已加载：{0}";
    NoLyricsIn => "No lyrics found in {0}", "在 {0} 中未找到歌词";
    NoLyricsAvailable => "No lyrics available", "暂无歌词";
    LyricsShown => "Lyrics shown", "已显示歌词";
    LyricsHidden => "Lyrics hidden", "已隐藏歌词";
    PlaylistExported => "Playlist exported", "播放列表已导出";
    ExportFailed => "Export failed: {0}", "导出失败：{0}";
    OpenMediaBeforeSubtitles => "Open a media file before loading subtitles", "请先打开媒体文件再加载字幕";
    AlwaysOnTopOn => "Always on top: on", "窗口置顶：开";
    AlwaysOnTopOff => "Always on top: off", "窗口置顶：关";
    WaylandPinHint => "Wayland: use window menu or compositor rule to pin", "Wayland：请使用窗口菜单或合成器规则置顶";
    AlwaysOnTopUnavailable => "Always on top unavailable: {0}", "无法置顶：{0}";
    ResolvingPlaylist => "Resolving playlist…", "正在解析播放列表…";
    PlaylistResolved => "Loaded {0} playlist items", "已加载 {0} 个播放列表条目";
    PlaylistResolvedEnqueued => "Enqueued {0} playlist items", "已加入队列 {0} 个播放列表条目";
    PlaylistResolveFailed => "Failed to resolve playlist: {0}", "解析播放列表失败：{0}";
    FolderScanFinished => "Library scan finished: {0} items", "媒体库扫描完成：{0} 个项目";
    FolderScanFailed => "Library scan failed: {0}", "媒体库扫描失败：{0}";
    FolderAddedScanning => "Added folder, scanning…", "已添加文件夹，正在扫描…";
    MiniPlayerEntered => "Mini Player", "迷你播放器";
    MiniPlayerExited => "Exited Mini Player", "已退出迷你播放器";
    NewWindowTitle => "{0} — Lumina Player", "{0} — Lumina Player";

    // HUD / controls
    Seek => "Seek", "跳转";
    Volume => "Volume", "音量";
    PlaybackSpeed => "Playback Speed", "播放速度";
    AudioTrack => "Audio Track", "音轨";
    AudioOutputDevice => "Output Device", "输出设备";
    AudioDeviceAuto => "System Default (Auto)", "系统默认（自动）";
    AudioNormalization => "Loudness Normalization", "响度归一化";
    AudioNormDynamic => "Dynamic", "动态";
    AudioNormEbuR128 => "EBU R128", "EBU R128";
    AudioDelay => "Audio Delay", "音频延迟";
    AudioEqualizer => "Audio Equalizer", "音频均衡器";
    Enable => "Enable", "启用";
    ResetEqualizer => "Reset Equalizer", "重置均衡器";
    PrimarySubtitle => "Primary Subtitle", "主字幕";
    SecondarySubtitle => "Secondary Subtitle (Bilingual)", "次字幕（双语）";
    SubtitleDelay => "Subtitle Delay", "字幕延迟";
    SubtitleScale => "Subtitle Scale", "字幕缩放";
    SubtitlePosition => "Subtitle Position", "字幕位置";
    LoadExternalSubtitle => "Load External Subtitle…", "加载外部字幕…";
    Chapters => "Chapters", "章节";
    NoChapters => "No chapters in this media", "此媒体没有章节";
    Bookmarks => "Bookmarks", "书签";
    AddBookmarkAtCurrent => "+ Add at current time", "+ 在当前位置添加";
    NoBookmarks => "No bookmarks in this media yet", "此媒体还没有书签";
    BookmarkAt => "Bookmark at {0}", "{0} 处的书签";
    ExportBookmarks => "Export Bookmarks", "导出书签";
    ExportBookmarksAnki => "Export Bookmarks as Anki TSV", "导出书签为 Anki TSV";
    ExportBookmarksCsv => "Export Bookmarks as CSV", "导出书签为 CSV";
    ExportBookmarksMarkdown => "Export Bookmarks as Markdown", "导出书签为 Markdown";
    BookmarkExported => "Bookmarks exported: {0}", "书签已导出：{0}";
    NoBookmarksToExport => "No bookmarks to export", "没有可导出的书签";
    Geometry => "Geometry", "几何变换";
    Rotate => "Rotate", "旋转";
    Flip => "Flip", "翻转";
    FlipH => "Flip H", "水平翻转";
    FlipV => "Flip V", "垂直翻转";
    AspectRatio => "Aspect Ratio", "宽高比";
    Zoom => "Zoom", "缩放";
    Pan => "Pan", "平移";
    ResetGeometry => "Reset Geometry", "重置几何";
    Processing => "Processing", "画面处理";
    Deinterlace => "Deinterlace", "反交错";
    DeinterlaceAuto => "Auto", "自动";
    DeinterlaceOn => "On", "开启";
    HdrToneMapping => "HDR Tone Mapping", "HDR 色调映射";
    ToneMappingAuto => "Auto", "自动";
    ToneMappingClip => "Clip", "裁剪";
    ToneMappingHable => "Hable", "Hable";
    ToneMappingReinhard => "Reinhard", "Reinhard";
    ToneMappingBt2390 => "BT.2390", "BT.2390";
    ToneMappingSpline => "Spline", "Spline";
    SleepTimer => "Sleep Timer", "睡眠定时";
    SleepTimerEof => "End of File", "本集结束";
    SleepTimerEofShort => "EOF", "本集";
    SleepTimerAction => "When Timer Ends", "定时结束时";
    SleepTimerPause => "Pause Playback", "暂停播放";
    SleepTimerQuit => "Quit App", "退出应用";
    SleepTimerExtend15 => "+15m", "+15 分钟";
    SleepTimerRemaining => "Remaining: {0}", "剩余：{0}";
    SleepTimerEndOfFileActive => "Stops at end of current file", "当前文件结束时触发";
    SleepTimerPresetMin => "{0}m", "{0} 分钟";
    Color => "Color", "色彩";
    Brightness => "Brightness", "亮度";
    Contrast => "Contrast", "对比度";
    Saturation => "Saturation", "饱和度";
    Gamma => "Gamma", "伽马";
    Hue => "Hue", "色相";
    ResetColor => "Reset Color", "重置色彩";
    PlaybackTools => "Playback Tools", "播放工具";
    ABLoopState => "A-B Loop · {0}", "A-B 循环 · {0}";
    FrameStep => "Frame Step", "逐帧";
    BackOneFrame => "-1 Frame", "-1 帧";
    ForwardOneFrame => "+1 Frame", "+1 帧";
    Screenshot => "Screenshot", "截图";
    WithSubs => "With Subs", "含字幕";
    VideoOnly => "Video Only", "仅视频";
    HardwareDecoding => "Hardware Decoding", "硬件解码";
    AutoSafe => "Auto (safe)", "自动（安全）";
    VaApi => "VA-API", "VA-API";
    NvDec => "NVDEC", "NVDEC";
    VulkanVideo => "Vulkan Video", "Vulkan 视频";
    VideoToolbox => "VideoToolbox", "VideoToolbox";
    D3d11va => "D3D11VA", "D3D11VA";
    Software => "Software", "软件解码";
    RepeatOff => "Repeat Off", "不循环";
    RepeatAll => "Repeat All", "列表循环";
    RepeatOne => "Repeat One", "单曲循环";
    Shuffle => "Shuffle", "随机播放";
    EqFlat => "Flat", "平直";
    EqBassBoost => "Bass Boost", "低音增强";
    EqVocal => "Vocal", "人声";
    EqTreble => "Treble", "高音";
    EqCinema => "Cinema", "影院";
    EqRock => "Rock", "摇滚";
    EqCustom => "Custom", "自定义";
    AudioDelayUnit => "{0} Hz", "{0} Hz";
    AbStateOff => "Off", "关闭";
    TrackNumberPrefix => "#{0} {1}", "#{0} {1}";
    TrackFallback => "Track {0}", "曲目 {0}";
    TrackExternalSuffix => "{0} (external)", "{0}（外部）";
    ChapterPosition => "{0} / {1}", "{0} / {1}";
    ChapterUnknownPosition => "– / {0}", "– / {0}";
    ChapterFallback => "Chapter {0}", "章节 {0}";

    // Context menu
    CtxTransport => "Transport", "播放控制";
    CtxOpen => "Open", "打开";
    CtxMarkersCapture => "Markers & Capture", "标记与捕获";
    CtxMenus => "Menus", "菜单";
    CtxWindowApp => "Window & App", "窗口与应用";
    CtxPreviousItem => "Previous Item", "上一项";
    CtxNextItem => "Next Item", "下一项";
    CtxOpenFile => "Open File…", "打开文件…";
    CtxOpenFolder => "Open Folder…", "打开文件夹…";
    CtxOpenUrl => "Open URL…", "打开链接…";
    CtxLoadLyrics => "Load Lyrics (.lrc)…", "加载歌词（.lrc）…";
    CtxAddBookmark => "Add Bookmark Here", "在此添加书签";
    CtxBookmarks => "Bookmarks…", "书签…";
    CtxScreenshotSubs => "Screenshot (with subtitles)", "截图（含字幕）";
    CtxScreenshotVideo => "Screenshot (video only)", "截图（仅视频）";
    CtxSpeed => "Speed…", "速度…";
    CtxAudio => "Audio Track & EQ…", "音轨与均衡器…";
    CtxVideo => "Video & Color…", "视频与色彩…";
    CtxSubtitles => "Subtitles…", "字幕…";
    CtxChapters => "Chapters…", "章节…";
    CtxSleepTimer => "Sleep Timer…", "睡眠定时…";
    CtxAlwaysOnTop => "Always on Top", "窗口置顶";
    CtxFullscreen => "Fullscreen", "全屏";
    CtxMediaInfo => "Media Info…", "媒体信息…";
    CtxPlaylistSidebar => "Playlist Sidebar", "播放列表侧栏";
    CtxSettings => "Settings…", "设置…";
    CtxGlobalSearch => "Search…", "全局搜索…";
    CtxMiniPlayer => "Mini Player", "迷你播放器";
    CtxExitMiniPlayer => "Exit Mini Player", "退出迷你播放器";

    // Stats overlay
    StatsTitle => "Playback Diagnostics", "播放诊断";
    StatsVideo => "Video", "视频";
    StatsAudio => "Audio", "音频";
    StatsPlayback => "Playback", "播放";
    StatsCodec => "Codec", "编解码器";
    StatsResolution => "Resolution", "分辨率";
    StatsPixelFormat => "Pixel format", "像素格式";
    StatsColorHdr => "Color / HDR", "色彩 / HDR";
    StatsDeinterlace => "Deinterlace", "反交错";
    StatsToneMapping => "Tone mapping", "色调映射";
    StatsHwRequested => "HW decode (requested)", "硬件解码（请求）";
    StatsHwActive => "HW decode (active)", "硬件解码（当前）";
    StatsRenderFps => "Render FPS", "渲染帧率";
    StatsDroppedFrames => "Dropped frames", "丢帧";
    StatsVideoBitrate => "Video bitrate", "视频码率";
    StatsRenderer => "Renderer", "渲染器";
    StatsSampleRateChannels => "Sample rate / channels", "采样率 / 声道";
    StatsBitrate => "Bitrate", "码率";
    StatsAudioDevice => "Output device", "输出设备";
    StatsStatus => "Status", "状态";
    StatsTime => "Time", "时间";
    StatsSpeed => "Speed", "速度";
    StatsSubtitleDelay => "Subtitle delay", "字幕延迟";
    StatsStreamCache => "Stream cache", "流缓存";
    StatsSleepTimer => "Sleep timer", "睡眠定时";
    StatsSource => "Source", "来源";
    StatsFpsValue => "{0} fps", "{0} fps";
    StatusIdle => "Idle", "空闲";
    StatusLoading => "Loading", "加载中";
    StatusPlaying => "Playing", "播放中";
    StatusPaused => "Paused", "已暂停";
    StatusStopped => "Stopped", "已停止";
    LoadingEllipsis => "Loading…", "加载中…";
    StatusMuted => "muted", "静音";
    StatsMono => "mono", "单声道";
    StatsStereo => "stereo", "立体声";
    StatsChannels => "{0} ch", "{0} 声道";

    // Sidebar
    PlaylistOpenFile => "Open File", "打开文件";
    PlaylistOpenFolder => "Open Folder", "打开文件夹";
    PlaylistOpenUrl => "Open URL", "打开链接";
    PlaylistSave => "Save Playlist", "保存播放列表";
    PlaylistImport => "Import M3U", "导入 M3U";
    PlaylistExport => "Export M3U", "导出 M3U";
    PlaylistClear => "Clear", "清空";
    FilterQueuePlaceholder => "Filter queue…", "筛选队列…";
    PlaylistEmpty => "Playlist is empty", "播放列表为空";
    PlaylistEmptyHint => "Open a file or folder, or drop media anywhere in the window.", "打开文件或文件夹，或将媒体拖入窗口。";
    NoMatchingItems => "No matching items", "没有匹配的项目";
    NoMatchingQueueHint => "Clear the filter to see the full queue.", "清除筛选以查看完整队列。";
    AddFolder => "+ Add Folder", "+ 添加文件夹";
    SearchLibraryPlaceholder => "Search library…", "搜索媒体库…";
    LibraryNoFolders => "No library folders yet", "还没有媒体库文件夹";
    LibraryNoFoldersHint => "Add a folder to index your local media.", "添加文件夹以索引本地媒体。";
    LibraryNoItems => "No library items", "没有媒体库项目";
    LibraryNoItemsHint => "Add a folder or adjust your search and filters.", "添加文件夹或调整搜索与筛选。";
    SearchFavoritesPlaceholder => "Search favorites…", "搜索收藏…";
    FavoritesEmpty => "No favorites yet", "还没有收藏";
    FavoritesEmptyHint => "Press H or use the favorite button while listening to star media.", "播放时按 H 或点击收藏按钮来收藏媒体。";
    FavoritesNoMatches => "No matching favorites", "没有匹配的收藏";
    FavoritesNoMatchesHint => "Clear the search to see all favorites.", "清除搜索以查看所有收藏。";
    SavedNewPlaylist => "New Playlist", "新建播放列表";
    SavedSaveQueue => "Save Queue", "保存队列";
    SavedEmpty => "No saved playlists", "没有已保存的播放列表";
    SavedEmptyHint => "Save the current queue as a named playlist or create a new one.", "将当前队列保存为命名播放列表，或新建一个。";
    SmartPlaylists => "Smart Playlists", "智能播放列表";
    SmartPlaylistRecentlyAdded => "Recently Added", "最近添加";
    SmartPlaylistMostPlayed => "Most Played", "播放最多";
    SmartPlaylistUnwatchedVideos => "Unwatched Videos", "未观看视频";
    SmartPlaylistInProgress => "In Progress", "进行中";
    SmartPlaylistEmpty => "No matching items", "没有匹配的项目";
    SmartPlaylistNew => "New Smart Playlist", "新建智能播放列表";
    SmartPlaylistEditTitle => "Edit Smart Playlist", "编辑智能播放列表";
    SmartPlaylistCreateHint => "Filter the library with dynamic rules.", "使用动态规则筛选媒体库。";
    SmartPlaylistEditHint => "Update the rules for this smart playlist.", "更新此智能播放列表的规则。";
    SmartPlaylistNamePlaceholder => "Smart playlist name", "智能播放列表名称";
    SmartPlaylistQueryLabel => "Search query", "搜索关键词";
    SmartPlaylistQueryPlaceholder => "Search title, artist, album or URI", "搜索标题、艺术家、专辑或 URI";
    SmartPlaylistTagLabel => "Tags", "标签";
    SmartPlaylistTagPlaceholder => "Comma-separated tags (optional)", "标签（逗号分隔，可选）";
    SmartPlaylistExcludedTagsLabel => "Exclude tags", "排除标签";
    SmartPlaylistExcludedTagsPlaceholder => "Comma-separated tags to exclude", "要排除的标签（逗号分隔）";
    SmartPlaylistTagMatchLabel => "Tag matching", "标签匹配";
    SmartPlaylistTagMatchAll => "Require all tags", "必须包含所有标签";
    SmartPlaylistTagMatchAny => "Match any tag", "匹配任意标签";
    SmartPlaylistFolderScopeLabel => "Library folders", "媒体库文件夹";
    SmartPlaylistFolderScopeHint => "Select folders to limit matches (none = all).", "选择文件夹以限定匹配范围（不选则不限）。";
    SmartPlaylistFolderAny => "Any selected folder", "任一选中文件夹";
    SmartPlaylistFolderAll => "All selected folders", "所有选中文件夹";
    SmartPlaylistFoldersClear => "Clear folders", "清除文件夹";
    SmartPlaylistFolderMissingHint => "Some selected folders are no longer in the library.", "部分选中的文件夹已不在媒体库中。";
    SmartPlaylistMediaKindLabel => "Media kind", "媒体类型";
    SmartPlaylistMediaAny => "Any", "任意";
    SmartPlaylistMediaVideo => "Video", "视频";
    SmartPlaylistMediaAudio => "Audio", "音频";
    SmartPlaylistWatchedLabel => "Watched state", "观看状态";
    SmartPlaylistWatchedAny => "Any", "任意";
    SmartPlaylistWatchedWatched => "Watched", "已观看";
    SmartPlaylistWatchedUnwatched => "Unwatched", "未观看";
    SmartPlaylistResumeLabel => "Resume state", "续播状态";
    SmartPlaylistResumeAny => "Any", "任意";
    SmartPlaylistResumeInProgress => "In progress", "进行中";
    SmartPlaylistResumeNotInProgress => "Not in progress", "未在进行中";
    SmartPlaylistSortLabel => "Sort", "排序";
    SmartPlaylistSortRecentlyAdded => "Recently Added", "最近添加";
    SmartPlaylistSortMostPlayed => "Most Played", "播放最多";
    SmartPlaylistSortTitle => "Title", "标题";
    SmartPlaylistSortDuration => "Duration", "时长";
    SmartPlaylistLimitLabel => "Item limit (1–500)", "项目上限（1–500）";
    SmartPlaylistMinPlayCountLabel => "Minimum play count (optional)", "最少播放次数（可选）";
    SmartPlaylistMinPlayCountPlaceholder => "Any", "不限";
    SmartPlaylistMinDurationLabel => "Min duration (seconds, optional)", "最短时长（秒，可选）";
    SmartPlaylistMaxDurationLabel => "Max duration (seconds, optional)", "最长时长（秒，可选）";
    SmartPlaylistDurationPlaceholder => "Seconds", "秒";
    SmartPlaylistAddedWithinLabel => "Added within days (optional)", "添加于最近几天内（可选）";
    SmartPlaylistAddedWithinPlaceholder => "Days", "天";
    SmartPlaylistPreview => "Preview matches", "预览匹配";
    SmartPlaylistPreviewCount => "{0} matching items", "{0} 个匹配项目";
    SmartPlaylistPreviewList => "{0}: {1}", "{0}：{1}";
    SmartPlaylistPreviewMore => "+{0} more", "另有 {0} 个";
    SmartPlaylistNameEmpty => "Smart playlist name cannot be empty", "智能播放列表名称不能为空";
    SmartPlaylistInvalidMinPlayCount => "Minimum play count must be a whole number", "最少播放次数必须是整数";
    SmartPlaylistInvalidMinDuration => "Minimum duration must be a whole number of seconds", "最短时长必须是整数秒";
    SmartPlaylistInvalidMaxDuration => "Maximum duration must be a whole number of seconds", "最长时长必须是整数秒";
    SmartPlaylistInvalidDurationRange => "Minimum duration cannot exceed maximum duration", "最短时长不能大于最长时长";
    SmartPlaylistInvalidAddedWithin => "Added-within days must be a positive whole number", "添加天数必须是正整数";
    SmartPlaylistCopyName => "{0} (copy)", "{0}（副本）";
    SmartPlaylistCopyNameNumbered => "{0} (copy {1})", "{0}（副本 {1}）";
    EmptyPlaylist => "Empty playlist", "空播放列表";
    ItemCountOne => "{0} item", "{0} 个项目";
    ItemCountMany => "{0} items", "{0} 个项目";
    RecentItems => "{0} recent items", "{0} 条最近记录";
    RecentItemsFiltered => "{0} of {1} recent items", "{0} / {1} 条最近记录";
    SearchHistoryPlaceholder => "Search history…", "搜索历史…";
    HistoryEmpty => "No playback history yet", "还没有播放历史";
    HistoryEmptyHint => "Media you play shows up here with its resume position.", "播放过的媒体会连同续播位置显示在这里。";
    HistoryNoMatches => "No matching history", "没有匹配的历史记录";
    HistoryNoMatchesHint => "Clear the search to see all recent items.", "清除搜索以查看所有最近记录。";
    PlayCountOne => "{0} play", "播放 {0} 次";
    PlayCountMany => "{0} plays", "播放 {0} 次";
    HistoryDetailWithDuration => "{0}% · {1} / {2} · {3}", "{0}% · {1} / {2} · {3}";
    HistoryDetailNoDuration => "{0} · {1}", "{0} · {1}";

    // Audio view
    NowPlaying => "Now Playing", "正在播放";
    Ready => "Ready", "就绪";
    PausedResumeHint => "· Press Space to resume", "· 按空格键继续";
    ShowLyrics => "Show Lyrics", "显示歌词";
    HideLyrics => "Hide Lyrics", "隐藏歌词";
    LyricsHeading => "LYRICS", "歌词";

    // Open URL modal
    OpenUrlTitle => "Open URL", "打开链接";
    OpenUrlSubtitle => "Play a network stream or URL", "播放网络流或链接";
    OpenUrlHint => "Enter a network stream URL (http, https, rtsp, rtmp, mms…).", "输入网络流地址（http、https、rtsp、rtmp、mms…）。";
    OpenUrlPlaceholder => "https://example.com/stream.m3u8", "https://example.com/stream.m3u8";
    StreamQualityLabel => "Default stream quality", "默认串流画质";
    StreamQuality => "Stream Quality", "串流画质";
    ResolvePlaylistButton => "Resolve Playlist (yt-dlp)", "解析播放列表（yt-dlp）";
    ResolvePlaylistEnqueueButton => "Resolve & Enqueue (yt-dlp)", "解析并加入队列（yt-dlp）";
    QualityBest => "Best", "最佳";
    QualityMax1080p => "Max 1080p", "最高 1080p";
    QualityMax720p => "Max 720p", "最高 720p";
    QualityMax480p => "Max 480p", "最高 480p";
    QualityAudioOnly => "Audio Only", "仅音频";

    // Playlist / bookmark modals
    PlaylistSaveTitle => "Save Queue as Playlist", "将队列保存为播放列表";
    PlaylistSaveHint => "Give the current queue a name so you can load it later.", "为当前队列命名，以便之后加载。";
    PlaylistCreateTitle => "New Playlist", "新建播放列表";
    PlaylistCreateHint => "Create an empty named playlist.", "创建一个空的命名播放列表。";
    PlaylistRenameTitle => "Rename Playlist", "重命名播放列表";
    PlaylistRenameHint => "Enter a new name for this playlist.", "输入此播放列表的新名称。";
    PlaylistNamePlaceholder => "Playlist name", "播放列表名称";
    NewPlaylistNamePlaceholder => "New playlist name", "新播放列表名称";
    PlaylistNameEmpty => "Playlist name cannot be empty", "播放列表名称不能为空";
    PlaylistOverwriteTitle => "Replace Playlist", "替换播放列表";
    PlaylistOverwriteHint => "A playlist with this name already exists. Saving will replace its items.", "已存在同名播放列表。保存将替换其中的项目。";
    Overwrite => "Replace", "替换";
    BookmarkRenameTitle => "Edit Bookmark", "编辑书签";
    BookmarkRenameSubtitle => "Update the bookmark label and note", "更新书签标签和备注";
    BookmarkLabelHint => "Enter a new label for this bookmark.", "输入此书签的新标签。";
    BookmarkLabelPlaceholder => "Bookmark label", "书签标签";
    BookmarkLabelEmpty => "Bookmark label cannot be empty", "书签标签不能为空";
    BookmarkNoteHint => "Optional note; leave empty to clear it.", "可选备注；留空即可清除。";
    BookmarkNotePlaceholder => "Bookmark note", "书签备注";

    // Settings modal
    SettingsTitle => "Settings", "设置";
    SettingsSubtitle => "Preferences are saved to config.toml", "首选项会保存到 config.toml";
    TabPlayback => "Playback", "播放";
    TabVideo => "Video", "视频";
    TabAudio => "Audio", "音频";
    TabSubtitles => "Subtitles", "字幕";
    TabNetwork => "Network", "网络";
    TabAppearance => "Appearance", "外观";
    TabShortcuts => "Shortcuts", "快捷键";
    TabStats => "Stats", "统计";
    ResetDefaults => "Reset Defaults", "恢复默认";
    SaveApply => "Save & Apply", "保存并应用";
    SettingsHardwareDecoding => "Hardware decoding", "硬件解码";
    SettingsResumePlayback => "Resume playback", "续播";
    SettingsSeekThumbnails => "Seek-bar video thumbnails", "进度条视频缩略图";
    SettingsSeekThumbnailsHint => "Decode preview frames when hovering the seek bar (local video)", "悬停进度条时解码预览帧（本地视频）";
    SettingsRepeat => "Default repeat / shuffle mode", "默认循环 / 随机模式";
    SettingsVolume => "Default volume", "默认音量";
    SettingsSpeed => "Default playback speed", "默认播放速度";
    SettingsScreenshots => "Screenshots", "截图";
    SettingsAutoLoadSubs => "Auto-load sibling subtitles", "自动加载同目录字幕";
    SettingsSubtitleFont => "Subtitle font", "字幕字体";
    SettingsSubtitleFontPlaceholder => "Noto Sans CJK SC", "Noto Sans CJK SC";
    SettingsFontSizes => "Font sizes", "字号";
    SettingsPrimary => "Primary", "主字幕";
    SettingsSecondary => "Secondary (bilingual)", "次字幕（双语）";
    SettingsCodepage => "Codepage", "代码页";
    SettingsDelayStep => "Subtitle delay step", "字幕延迟步进";
    SettingsSubtitleColor => "Text color", "文字颜色";
    SubColorWhite => "White", "纯白";
    SubColorWarmYellow => "Warm Yellow", "暖黄";
    SubColorSky => "Sky", "天蓝";
    SubColorMint => "Mint", "薄荷绿";
    SettingsSubtitleBorderSize => "Outline size", "描边粗细";
    SettingsSubtitleBorderColor => "Outline color", "描边颜色";
    SettingsColorHexPlaceholder => "#RRGGBB or #AARRGGBB", "#RRGGBB 或 #AARRGGBB";
    SettingsSubtitleBgOpacity => "Background box opacity", "背景框不透明度";
    SettingsSubtitleScale => "Subtitle scale", "字幕缩放";
    SettingsSubtitlePosition => "Vertical position", "垂直位置";
    SettingsSubtitleBold => "Bold text", "粗体字幕";
    SettingsSubtitleOverrideAss => "Override ASS styles", "覆盖 ASS 样式";
    StatsSummaryWatchTime => "Total Watch Time", "总观看时长";
    StatsSummaryTotalPlays => "Total Plays", "总播放次数";
    StatsSummaryUniqueItems => "Unique Items", "不同媒体数";
    StatsSummaryLibraryVideos => "Library Videos", "媒体库视频";
    StatsSummaryLibraryAudios => "Library Audio", "媒体库音频";
    StatsSummaryFavorites => "Favorites", "收藏数";
    StatsSummaryBookmarks => "Bookmarks", "书签数";
    StatsTopPlayed => "Top 5 Most Played", "最常播放前 5 项";
    StatsTopPlayedEmpty => "No playback statistics recorded yet.", "尚未记录播放统计。";
    StatsResetButton => "Reset Watch Stats", "重置观看统计";
    StatsResetConfirmPrompt => "Clear all watch time and play counts?", "确定清除所有观看时长和播放次数？";
    StatsResetConfirm => "Confirm Reset", "确认重置";
    StatsDurationHoursMins => "{0}h {1}m", "{0} 小时 {1} 分钟";
    StatsDurationMinsSecs => "{0}m {1}s", "{0} 分 {1} 秒";
    StatsDurationSecs => "{0}s", "{0} 秒";
    SettingsYtdl => "yt-dlp", "yt-dlp";
    SettingsYtdlDetected => "Detected: {0}", "已检测：{0}";
    SettingsYtdlNotFound => "Not found", "未找到";
    SettingsYtdlEnable => "Enable yt-dlp", "启用 yt-dlp";
    SettingsYtdlPath => "Custom yt-dlp binary path", "自定义 yt-dlp 可执行文件路径";
    SettingsYtdlPathPlaceholder => "Auto-detect (leave empty)", "自动检测（留空）";
    SettingsQuality => "Default quality", "默认画质";
    SettingsProxy => "Proxy URL", "代理地址";
    SettingsProxyPlaceholder => "http://host:port", "http://host:port";
    SettingsUserAgent => "User-Agent", "User-Agent";
    SettingsUserAgentPlaceholder => "Optional custom User-Agent", "可选的自定义 User-Agent";
    SettingsReferrer => "Referer", "Referer";
    SettingsReferrerPlaceholder => "Optional Referer URL", "可选的 Referer 地址";
    SettingsHeaders => "Custom HTTP headers", "自定义 HTTP 请求头";
    SettingsHeadersPlaceholder => "Key: Value (one per line)", "键: 值（每行一项）";
    SettingsCacheSize => "Cache size", "缓存大小";
    SettingsReadahead => "Readahead", "预读";
    SettingsCachePreset => "{0} MiB", "{0} MiB";
    SettingsReadaheadPreset => "{0}s", "{0}s";
    SettingsLanguage => "Language", "语言";
    SettingsLanguageSystem => "Follow System", "跟随系统";
    SettingsLanguageEn => "English", "English";
    SettingsLanguageZhCn => "简体中文", "简体中文";
    SettingsThemeMode => "Theme Mode", "主题模式";
    SettingsThemeSystem => "Follow System", "跟随系统";
    SettingsThemeDark => "Dark", "深色";
    SettingsThemeLight => "Light", "浅色";
    SettingsAccent => "Accent Color", "强调色";
    AccentSky => "Sky", "天蓝";
    AccentViolet => "Violet", "紫罗兰";
    AccentEmerald => "Emerald", "翡翠绿";
    AccentAmber => "Amber", "琥珀";
    AccentRose => "Rose", "玫瑰";
    AccentCoral => "Coral", "珊瑚";
    SettingsHudOpacity => "HUD Opacity", "HUD 不透明度";
    SettingsHudAutoHide => "HUD Auto-Hide", "HUD 自动隐藏";
    SettingsMiniAlwaysOnTop => "Mini Player Always-on-Top", "迷你播放器始终置顶";
    SettingsShortcutsHint => "Use chords like space, f, shift-v or ctrl-u. Invalid or empty chords block saving.", "使用类似 space、f、shift-v 或 ctrl-u 的按键组合。无效或空的组合会阻止保存。";
    Invalid => "Invalid", "无效";
    InvalidShortcut => "Invalid shortcut for {0}: '{1}'", "{0} 的快捷键无效：'{1}'";
    DuplicateShortcutConflict => "Resolve duplicate shortcut conflicts before saving: {0}", "保存前请解决重复快捷键冲突：{0}";
    FailedSaveSettings => "Failed to save settings: {0}", "保存设置失败：{0}";

    // Shortcut action labels (61)
    ActionPlayPause => "Play / Pause", "播放 / 暂停";
    ActionSeekBackward => "Seek Backward 5s", "后退 5 秒";
    ActionSeekForward => "Seek Forward 5s", "前进 5 秒";
    ActionSeekBackwardLarge => "Seek Backward 30s", "后退 30 秒";
    ActionSeekForwardLarge => "Seek Forward 30s", "前进 30 秒";
    ActionVolumeUp => "Volume Up", "音量加";
    ActionVolumeDown => "Volume Down", "音量减";
    ActionMute => "Mute / Unmute", "静音 / 取消静音";
    ActionFullscreen => "Toggle Fullscreen", "切换全屏";
    ActionExitFullscreen => "Exit Fullscreen / Close", "退出全屏 / 关闭";
    ActionSpeedDown => "Speed Down", "减速";
    ActionSpeedUp => "Speed Up", "加速";
    ActionSpeedReset => "Reset Speed", "重置速度";
    ActionCycleSubtitle => "Cycle Subtitle", "切换字幕";
    ActionCycleSecondarySubtitle => "Cycle Secondary Subtitle", "切换次字幕";
    ActionCycleAudio => "Cycle Audio Track", "切换音轨";
    ActionSubtitleDelayDown => "Subtitle Delay Down", "字幕延迟减";
    ActionSubtitleDelayUp => "Subtitle Delay Up", "字幕延迟加";
    ActionStats => "Toggle Diagnostics", "切换诊断信息";
    ActionToggleSidebar => "Toggle Sidebar", "切换侧栏";
    ActionOpenFile => "Open File", "打开文件";
    ActionOpenUrl => "Open URL", "打开链接";
    ActionOpenSettings => "Open Settings", "打开设置";
    ActionNext => "Next Item", "下一项";
    ActionPrevious => "Previous Item", "上一项";
    ActionQuit => "Quit", "退出";
    ActionChapterPrev => "Previous Chapter", "上一章";
    ActionChapterNext => "Next Chapter", "下一章";
    ActionAbLoop => "Cycle A-B Loop", "循环 A-B 段";
    ActionAbLoopClear => "Clear A-B Loop", "清除 A-B 段";
    ActionScreenshot => "Screenshot (with subtitles)", "截图（含字幕）";
    ActionScreenshotVideo => "Screenshot (video only)", "截图（仅视频）";
    ActionFrameStepForward => "Next Frame", "下一帧";
    ActionFrameStepBackward => "Previous Frame", "上一帧";
    ActionAudioDelayDown => "Audio Delay Down", "音频延迟减";
    ActionAudioDelayUp => "Audio Delay Up", "音频延迟加";
    ActionRotateVideo => "Rotate Video", "旋转视频";
    ActionToggleAlwaysOnTop => "Toggle Always on Top", "切换窗口置顶";
    ActionAddBookmark => "Add Bookmark", "添加书签";
    ActionToggleBookmarks => "Toggle Bookmarks", "切换书签";
    ActionToggleLyrics => "Toggle Lyrics", "切换歌词";
    ActionToggleMiniPlayer => "Toggle Mini Player", "切换迷你播放器";
    ActionGlobalSearch => "Global Search", "全局搜索";
    ActionToggleFavorite => "Toggle Favorite", "切换收藏";
    ActionZoomIn => "Zoom In", "放大画面";
    ActionZoomOut => "Zoom Out", "缩小画面";
    ActionZoomReset => "Reset Zoom", "重置缩放";
    ActionCycleDeinterlace => "Cycle Deinterlace", "切换反交错";
    ActionSubtitleScaleUp => "Subtitle Scale Up", "放大字幕";
    ActionSubtitleScaleDown => "Subtitle Scale Down", "缩小字幕";
    ActionToggleSleepTimer => "Toggle Sleep Timer", "切换睡眠定时";

    // Global search modal
    GlobalSearchTitle => "Global Search", "全局搜索";
    GlobalSearchSubtitle => "Search queue, library, favorites, history and playlists", "搜索队列、媒体库、收藏、历史和播放列表";
    GlobalSearchPlaceholder => "Search queue, library, favorites, history and playlists…", "搜索队列、媒体库、收藏、历史和播放列表…";
    GlobalSearchQueue => "Queue", "队列";
    GlobalSearchLibrary => "Library", "媒体库";
    GlobalSearchFavorites => "Favorites", "收藏";
    GlobalSearchHistory => "History", "历史";
    GlobalSearchSaved => "Saved", "已保存";
    GlobalSearchNoResults => "No matches", "没有匹配结果";
    GlobalSearchNoResultsHint => "Try a different search term or category.", "请尝试其他搜索词或分类。";
    GlobalSearchResults => "{0} results", "{0} 个结果";
    GlobalSearchPlayHint => "Enter to play · Shift+Enter to enqueue · Esc to close", "Enter 播放 · Shift+Enter 加入队列 · Esc 关闭";
    GlobalSearchPlaylistKind => "Playlist", "播放列表";
    GlobalSearchEnqueue => "Enqueue", "加入队列";

    // Phase 6: media info inspector, GLSL shaders, chapter skip, queue/library tools
    MediaInfoTitle => "Media Info", "媒体信息";
    MediaInfoSubtitle => "Details about the currently loaded media", "当前已加载媒体的详细信息";
    MediaInfoCopy => "Copy Info", "复制信息";
    MediaInfoCopied => "Media info copied to clipboard", "媒体信息已复制到剪贴板";
    InfoGeneral => "General", "常规";
    InfoTitle => "Title", "标题";
    InfoLocation => "Path / URI", "路径 / 链接";
    InfoContainerFormat => "Container format", "容器格式";
    InfoFileSize => "File size", "文件大小";
    InfoDuration => "Duration", "时长";
    InfoFavorite => "Favorite", "收藏";
    InfoVideo => "Video", "视频";
    InfoVideoCodec => "Video codec", "视频编解码器";
    InfoResolution => "Resolution", "分辨率";
    InfoPixelFormat => "Pixel format", "像素格式";
    InfoFps => "Frame rate", "帧率";
    InfoVideoBitrate => "Video bitrate", "视频码率";
    InfoColorHdr => "Color / HDR", "色彩 / HDR";
    InfoHwDec => "Hardware decoding", "硬件解码";
    InfoRenderer => "Renderer", "渲染器";
    InfoDeband => "Debanding", "去色带";
    InfoInterpolation => "Motion interpolation", "运动插值";
    InfoShaders => "GLSL shaders", "GLSL 着色器";
    InfoAudio => "Audio", "音频";
    InfoAudioCodec => "Audio codec", "音频编解码器";
    InfoSampleRate => "Sample rate", "采样率";
    InfoChannels => "Channels", "声道";
    InfoAudioBitrate => "Audio bitrate", "音频码率";
    InfoAudioDevice => "Output device", "输出设备";
    InfoNormalization => "Normalization", "响度归一化";
    InfoTags => "Tags", "标签";
    InfoTracks => "Tracks & Structure", "轨道与结构";
    InfoAudioTracks => "Audio tracks", "音轨";
    InfoSubtitleTracks => "Subtitle tracks", "字幕轨";
    InfoChapters => "Chapters", "章节";
    InfoBookmarks => "Bookmarks", "书签";
    InfoNone => "None", "无";
    InfoYes => "Yes", "是";
    InfoNo => "No", "否";
    MediaSelected => "(selected)", "（已选中）";
    SaveShaderPresetTitle => "Save Shader Preset", "保存着色器预设";
    SaveShaderPresetSubtitle => "Save the active GLSL shader stack as a named preset", "将当前 GLSL 着色器栈保存为命名预设";
    SaveShaderPresetNameLabel => "Preset name", "预设名称";
    SaveShaderPresetPlaceholder => "My shader preset", "我的着色器预设";
    SaveShaderPresetNameEmpty => "Preset name cannot be empty", "预设名称不能为空";
    ShaderPresets => "Saved Shader Presets", "已保存的着色器预设";
    ShaderPresetSaveCurrent => "Save Current…", "保存当前…";
    ShaderPresetApply => "Apply", "应用";
    ShaderPresetDelete => "Delete", "删除";
    NoShaderPresets => "No saved shader presets", "还没有着色器预设";
    Shaders => "GLSL Shaders", "GLSL 着色器";
    ShadersDirectory => "Shaders directory", "着色器目录";
    ShadersImport => "Import .glsl…", "导入 .glsl…";
    ShadersRescan => "Rescan", "重新扫描";
    ShadersActiveStack => "Active shader stack", "当前着色器栈";
    ShadersActiveEmpty => "No active shaders", "未启用着色器";
    ShadersMoveUp => "Move Up", "上移";
    ShadersMoveDown => "Move Down", "下移";
    ShadersRemove => "Remove", "移除";
    ShadersClearAll => "Clear All", "全部清除";
    ShadersDiscovered => "Discovered shaders", "已发现的着色器";
    ShadersNoDiscovered => "No .glsl or .hook shaders found in the shaders directory", "着色器目录中没有 .glsl 或 .hook 文件";
    ShadersImported => "Imported {0} shader file(s)", "已导入 {0} 个着色器文件";
    ShadersSoftwareNote => "Software renderer active — GLSL shaders require GPU rendering", "当前使用软件渲染器 — GLSL 着色器需要 GPU 渲染";
    ShadersCountBadge => "{0} shaders", "{0} 个着色器";
    ShadersManage => "Manage Shaders…", "管理着色器…";
    ShadersClear => "Clear Shaders", "清除着色器";
    Debanding => "Debanding", "去色带";
    DebandingHint => "Reduce color banding in gradients", "减少渐变中的色带";
    MotionInterpolation => "Motion Interpolation", "运动插值";
    MotionInterpolationHint => "Smooth motion with display-resample and oversample tscale", "使用 display-resample 与 oversample 实现平滑运动";
    SettingsPreferredAudioLanguage => "Preferred audio language", "首选音频语言";
    SettingsPreferredAudioLanguageHint => "Comma-separated codes passed to libmpv alang (e.g. ja,zh,en)", "传递给 libmpv alang 的逗号分隔语言代码（如 ja,zh,en）";
    SettingsPreferredAudioPlaceholder => "ja,zh,en", "ja,zh,en";
    SettingsPreferredSubtitleLanguage => "Preferred subtitle language", "首选字幕语言";
    SettingsPreferredSubtitleLanguageHint => "Comma-separated codes passed to libmpv slang (e.g. zh,chs,chi,sc,en)", "传递给 libmpv slang 的逗号分隔语言代码（如 zh,chs,chi,sc,en）";
    SettingsPreferredSubtitlePlaceholder => "zh,chs,chi,sc,en", "zh,chs,chi,sc,en";
    SettingsChapterSkip => "Smart Chapter Skip", "智能章节跳过";
    SkipModePrompt => "Prompt", "提示";
    SkipModeAutoSkip => "Auto-Skip", "自动跳过";
    SettingsChapterIntroPatterns => "Intro patterns", "片头匹配模式";
    SettingsChapterIntroPatternsPlaceholder => "op, opening, intro, prologue, 片头, 片头曲, 主题曲", "片头, 片头曲, 主题曲, op, opening, intro, prologue";
    SettingsChapterOutroPatterns => "Outro patterns", "片尾匹配模式";
    SettingsChapterOutroPatternsPlaceholder => "ed, ending, outro, credits, preview, next episode, 片尾, 片尾曲, 下集预告", "片尾, 片尾曲, 下集预告, ed, ending, outro, credits, preview, next episode";
    SettingsChapterPatternsHint => "Comma-separated, case-insensitive chapter title patterns", "逗号分隔的章节标题匹配模式（不区分大小写）";
    SkipIntro => "Skip Intro", "跳过片头";
    SkipOutro => "Skip Outro", "跳过片尾";
    SkipChapterHint => "Press {0}", "按 {0}";
    Dismiss => "Dismiss", "关闭";
    ShowSubtitles => "Show Subtitles", "显示字幕";
    HideSubtitles => "Hide Subtitles", "隐藏字幕";
    PrevSubtitleCue => "Previous Subtitle", "上一条字幕";
    NextSubtitleCue => "Next Subtitle", "下一条字幕";
    CtxToggleSubtitles => "Toggle Subtitles", "切换字幕显示";
    CtxSkipChapter => "Skip Chapter", "跳过章节";
    QueueSortDuration => "Duration", "时长";
    QueueReverse => "Reverse", "反转";
    QueueDeduplicate => "Deduplicate", "去重";
    LibrarySortName => "Name", "名称";
    LibrarySortRecent => "Recent", "最近";
    LibrarySortDuration => "Duration", "时长";
    // W-A2 iOS P2 shared sort/playlists keys (Sextant request)
    LibrarySortAscending => "Ascending", "升序";
    LibrarySortDescending => "Descending", "降序";
    PlaylistsTitle => "Playlists", "播放列表";
    LibraryMatchedCount => "{0} matched", "{0} 项匹配";
    LibraryLoadMore => "Load more", "加载更多";
    StatsDeband => "Debanding", "去色带";
    StatsInterpolation => "Interpolation", "运动插值";
    StatsGlslShaders => "GLSL shaders", "GLSL 着色器";
    On => "On", "开启";
    ShadersActiveCount => "{0} active", "{0} 个已启用";
    DuplicateShortcut => "Duplicate", "重复";
    ActionToggleSubVisibility => "Toggle Subtitle Visibility", "切换字幕可见性";
    ActionSubSeekPrev => "Previous Subtitle Cue", "上一条字幕";
    ActionSubSeekNext => "Next Subtitle Cue", "下一条字幕";
    ActionToggleDeband => "Toggle Debanding", "切换去色带";
    ActionOpenMediaInfo => "Open Media Info", "打开媒体信息";
    ActionSkipChapter => "Skip Intro / Outro Chapter", "跳过片头 / 片尾章节";

    // --- Audio Visuals, Tags & Groups ---
    SettingsVisualizer => "Audio Visualizer", "音频可视化";
    SettingsVisualizerHint => "Real-time spectrum or waveform while playing audio-only media", "播放纯音频时显示实时频谱或波形";
    VisualizerSpectrumBars => "Spectrum Bars", "频谱柱";
    VisualizerWaveform => "Waveform", "波形";
    SettingsDynamicBackdrop => "Dynamic cover-art backdrop", "封面动态背景";
    SettingsDynamicBackdropHint => "Derive the audio-view gradient from cover artwork colors", "根据封面配色生成音频视图渐变背景";
    LibraryGroupItems => "Items", "项目";
    LibraryGroupArtists => "Artists", "艺术家";
    LibraryGroupAlbums => "Albums", "专辑";
    UnknownAlbum => "Unknown Album", "未知专辑";
    EnqueueAll => "Enqueue All", "全部加入队列";
    LibraryGroupTracksOne => "{0} track · {1}", "{0} 首 · {1}";
    LibraryGroupTracksMany => "{0} tracks · {1}", "{0} 首 · {1}";
    EditTagsLoadingMetadata => "Loading audio tags…", "正在加载音频标签…";
    EditTagsLoadFailed => "Failed to load audio tags: {0}", "加载音频标签失败：{0}";
    EditTags => "Edit Tags", "编辑标签";
    EditTagsTitle => "Edit Audio Tags", "编辑音频标签";
    EditTagsSubtitle => "Update title, artist, album, year, track number and cover art", "修改标题、艺术家、专辑、年份、音轨号和封面";
    TagTitle => "Title", "标题";
    TagArtist => "Artist", "艺术家";
    TagAlbum => "Album", "专辑";
    TagYear => "Year", "年份";
    TagTrackNumber => "Track number", "音轨号";
    TagCover => "Cover art", "封面";
    ChooseCover => "Choose Cover…", "选择封面…";
    CoverEmbedded => "Embedded cover art (kept unless replaced)", "已有内嵌封面（未替换时保留）";
    CoverNone => "No cover art", "无封面";
    CoverSelected => "New cover selected: {0}", "已选择新封面：{0}";
    CoverLoadFailed => "Failed to load cover image", "加载封面图片失败";
    TagInvalidNumber => "Year and track number must be numbers", "年份和音轨号必须是数字";
    TagsSaved => "Audio tags saved", "音频标签已保存";
    TagsSaveFailed => "Failed to save tags: {0}", "保存标签失败：{0}";
    CtxEditTags => "Edit Tags…", "编辑标签…";
    // --- Audiophile Engine ---
    EqClassical => "Classical", "古典";
    EqElectronic => "Electronic", "电子";
    ReplayGain => "ReplayGain", "ReplayGain 响度";
    ReplayGainTrack => "Track", "单曲";
    ReplayGainAlbum => "Album", "专辑";
    ReplayGainPreamp => "ReplayGain preamp", "ReplayGain 前级增益";
    GaplessAudio => "Gapless Audio", "无缝音频";
    GaplessWeak => "Weak", "弱";
    AudioChannelMix => "Channel Mix", "声道混合";
    ChannelMixAuto => "Auto", "自动";
    ChannelMixStereoDownmix => "Stereo Downmix", "立体声下混";
    ChannelMixMono => "Mono", "单声道";
    ChannelMixNightMode => "Night Mode", "夜间模式";
    AudioCrossfade => "Audio Crossfade", "音频淡入淡出";
    AudioCrossfadeHint => "Fade out near track end and fade in on the next track (audio-only)", "曲末淡出并在下一曲淡入（仅音频）";
    CustomEqPresets => "Custom EQ Presets", "自定义均衡器预设";
    SaveEqPreset => "Save Preset", "保存预设";
    NoCustomEqPresets => "No saved EQ presets", "还没有保存的均衡器预设";
    EqPresetSaved => "Saved EQ preset: {0}", "已保存均衡器预设：{0}";
    EqPresetDeleted => "Deleted EQ preset: {0}", "已删除均衡器预设：{0}";
    LyricsOffset => "Lyrics offset", "歌词偏移";
    LyricsOffsetDownLabel => "-0.5s", "-0.5s";
    LyricsOffsetUpLabel => "+0.5s", "+0.5s";
    LyricsOffsetResetHint => "Click to reset offset", "点击重置偏移";
    LyricsOffsetChanged => "Lyrics offset {0}", "歌词偏移 {0}";
    LyricsSaved => "Lyrics offset saved", "歌词偏移已保存";
    LyricsSaveFailed => "Failed to save lyrics: {0}", "保存歌词失败：{0}";
    LyricsNoFile => "No LRC file to save", "没有可保存的 LRC 文件";
    FetchOnlineLyrics => "Fetch Online Lyrics", "在线获取歌词";
    FetchingLyrics => "Fetching…", "正在获取…";
    LyricsFetchingStarted => "Searching LRCLIB…", "正在搜索 LRCLIB…";
    LyricsFetchedSaved => "Lyrics saved: {0}", "歌词已保存：{0}";
    LyricsFetchFailed => "Online lyrics failed: {0}", "在线获取歌词失败：{0}";
    LyricsPlainLoaded => "Plain lyrics loaded (unsynced)", "已加载纯文本歌词（未同步）";
    LyricsPlainKeptSynced => "Online lyrics are unsynced; keeping existing synced lyrics", "在线歌词未同步，已保留现有同步歌词";
    LyricsUnsynced => "Unsynced", "未同步";
    SavePlainLyrics => "Save Plain Lyrics", "保存纯文本歌词";
    ClearPlainLyrics => "Clear Cached Plain Lyrics", "清除缓存的纯文本歌词";
    LyricsPlainSaved => "Plain lyrics saved: {0}", "纯文本歌词已保存：{0}";
    LyricsPlainSaveFailed => "Failed to save plain lyrics: {0}", "保存纯文本歌词失败：{0}";
    LyricsPlainSaveSynced => "Synced lyrics are saved as LRC instead", "同步歌词请保存为 LRC";
    LyricsPlainCleared => "Cached plain lyrics cleared", "已清除缓存的纯文本歌词";
    LyricsPlainClearFailed => "Failed to clear cached plain lyrics: {0}", "清除缓存纯文本歌词失败：{0}";
    LyricsPlainNotCached => "No cached plain lyrics to clear", "没有可清除的缓存纯文本歌词";
    ActionLyricsOffsetDown => "Lyrics Offset Down", "歌词偏移减";
    ActionLyricsOffsetUp => "Lyrics Offset Up", "歌词偏移加";
    InfoReplayGain => "ReplayGain", "ReplayGain";
    InfoGapless => "Gapless audio", "无缝音频";
    InfoChannelMix => "Channel mix", "声道混合";
    InfoEqualizer => "Equalizer", "均衡器";
    InfoCrossfade => "Crossfade", "淡入淡出";
    // --- Subtitle Study Tools ---
    ActionToggleSentenceRepeat => "Toggle Sentence Repeat", "切换单句循环";
    Transcript => "Transcript", "字幕文本";
    TranscriptSearchPlaceholder => "Search subtitles…", "搜索字幕…";
    TranscriptEmpty => "No external subtitle loaded", "尚未加载外部字幕";
    TranscriptEmptyHint => "Load an .srt, .vtt or .ass file from the Subtitles menu or drop it onto the player.", "从字幕菜单加载 .srt、.vtt 或 .ass 文件，或将文件拖入播放器。";
    TranscriptNoMatches => "No matching subtitle lines", "没有匹配的字幕";
    TranscriptNoMatchesHint => "Try a different search term.", "请尝试其他搜索词。";
    TranscriptLoadSubtitle => "Load Subtitle…", "加载字幕…";
    TranscriptCopyLine => "Copy line", "复制此行";
    TranscriptCopied => "Subtitle line copied", "已复制字幕行";
    TranscriptCopyAll => "Copy all", "复制全部";
    TranscriptCopiedOne => "Copied 1 subtitle line", "已复制 1 条字幕";
    TranscriptCopiedCount => "Copied {0} subtitle lines", "已复制 {0} 条字幕";
    TranscriptExtracting => "Extracting embedded subtitle…", "正在提取内嵌字幕…";
    TranscriptExtractEmbedded => "Extract embedded transcript", "提取内嵌字幕文本";
    TranscriptEmbeddedTrack => "Embedded subtitle selected", "已选择内嵌字幕";
    TranscriptEmbeddedTrackHint => "Extract it to search lines, click to seek and use sentence repeat.", "提取后可搜索字幕行、点击跳转并使用单句循环。";
    TranscriptRetryExtract => "Retry extraction", "重试提取";
    TranscriptEmbeddedUnsupported => "Bitmap or unsupported subtitle formats cannot be extracted to text", "位图或不支持的字幕格式无法提取为文本";
    TranscriptFfmpegMissing => "ffmpeg is required to extract embedded subtitles", "提取内嵌字幕需要 ffmpeg";
    TranscriptFfmpegMissingHint => "Install ffmpeg or configure its path in Settings.", "请安装 ffmpeg 或在设置中配置其路径。";
    TranscriptExtractFailed => "Embedded subtitle extraction failed: {0}", "内嵌字幕提取失败：{0}";
    TranscriptExtractFailedHint => "Check that the media file is still readable, then retry.", "请确认媒体文件仍可读取，然后重试。";
    SubtitleEncoding => "Subtitle Encoding", "字幕编码";
    SaveDelayToSrt => "Write Delay to Subtitle File ({0})", "将延迟写入字幕文件（{0}）";
    OnlineSubtitleSearch => "Online Subtitle Search…", "在线搜索字幕…";
    OpenTranscriptSidebar => "Subtitle Transcript", "字幕文本";
    AddSegmentBookmark => "+ Save Segment (A-B / cue)", "+ 保存片段（A-B / 当前字幕）";
    LoadAsAbLoop => "Load as A-B Loop", "载入为 A-B 循环";
    SettingsSecondaryColor => "Secondary color", "次字幕颜色";
    SettingsSecondaryPosition => "Secondary vertical position", "次字幕垂直位置";
    SettingsSecondaryScale => "Secondary scale", "次字幕缩放";
    SettingsSecondaryBold => "Secondary bold", "次字幕粗体";
    SettingsOpenSubtitles => "OpenSubtitles API key", "OpenSubtitles API 密钥";
    SettingsOpenSubtitlesHint => "Stored in plain text in config.toml under [subtitles]; never logged.", "以明文保存在 config.toml 的 [subtitles] 下；不会记录日志。";
    SettingsOpenSubtitlesPlaceholder => "Paste your OpenSubtitles API key", "粘贴 OpenSubtitles API 密钥";
    SettingsSecretStorageNote => "API keys, proxy URLs/credentials, custom HTTP headers, and extra libmpv options are stored locally in plain text in config.toml and are never logged. On Unix, config.toml is saved owner-only (0600). Credentials are passed to yt-dlp through a private temporary config file instead of command-line arguments.", "API 密钥、代理地址/凭据、自定义 HTTP 请求头和额外 libmpv 选项会以明文保存在本机的 config.toml 中，且不会记录到日志。在 Unix 上，config.toml 以仅当前用户可读写的 0600 权限保存。传递给 yt-dlp 的凭据通过私有临时配置文件提供，而不是命令行参数。";
    SubtitleSearchTitle => "Online Subtitle Search", "在线字幕搜索";
    SubtitleSearchSubtitle => "Search OpenSubtitles by movie hash or filename", "通过影片哈希或文件名搜索 OpenSubtitles";
    SubtitleSearchQueryPlaceholder => "Movie name or filename…", "影片名称或文件名…";
    SubtitleSearchLanguagePlaceholder => "Languages (e.g. en,zh)", "语言（如 en,zh）";
    SubtitleSearchDownload => "Download", "下载";
    SubtitleSearchDownloading => "Downloading…", "正在下载…";
    SubtitleSearchSearching => "Searching…", "正在搜索…";
    SubtitleSearchNoApiKey => "Set an OpenSubtitles API key in Settings → Subtitles", "请在 设置 → 字幕 中填写 OpenSubtitles API 密钥";
    SubtitleSearchNoResults => "No subtitles found", "未找到字幕";
    SubtitleSearchNoResultsHint => "Try another query, language or filename.", "请尝试其他关键词、语言或文件名。";
    SubtitleSearchFailed => "Subtitle search failed: {0}", "字幕搜索失败：{0}";
    SubtitleSearchDownloadFailed => "Subtitle download failed: {0}", "字幕下载失败：{0}";
    SubtitleSearchResultsCount => "{0} subtitles", "{0} 条字幕";
    SubtitleSearchDownloads => "{0} downloads", "{0} 次下载";
    SubtitleSearchSelectHint => "Enter to download · Up/Down to select · Esc to close", "Enter 下载 · 上下键选择 · Esc 关闭";
    SubtitleSearchReady => "Enter a movie name and press Search", "输入影片名称后点击搜索";
    SubtitleSearchDownloaded => "Subtitle saved: {0}", "字幕已保存：{0}";


    // --- Video Crop, Export & Danmaku ---
    ActionCycleVideoCrop => "Cycle Video Crop", "切换视频裁切";
    ActionToggleDanmaku => "Toggle Danmaku", "切换弹幕";
    VideoCrop => "Video Crop", "视频裁切";
    CropAuto => "Auto Detect", "自动检测";
    CropCustom => "Custom", "自定义";
    ExportTools => "Export & Contact Sheet", "导出与缩略图拼板";
    ExportClipTitle => "Export Clip", "导出片段";
    ExportClipSubtitle => "Cut the current A-B range or a custom time span with ffmpeg", "使用 ffmpeg 导出 A-B 区间或自定义时间段";
    ExportStartLabel => "Start (seconds or M:SS)", "开始（秒或 M:SS）";
    ExportEndLabel => "End (seconds or M:SS)", "结束（秒或 M:SS）";
    ExportTimeHint => "Supports seconds (12.5), M:SS or H:MM:SS", "支持秒数（12.5）、M:SS 或 H:MM:SS";
    ExportFormatLabel => "Format", "格式";
    ExportFormatCopyVideo => "Video Clip (MKV)", "视频片段（MKV）";
    ExportFormatEncodeMp4 => "Video Clip (H.264 MP4)", "视频片段（H.264 MP4）";
    ExportFormatAudioOnly => "Audio Only (MKA)", "仅音频（MKA）";
    ExportFormatGif => "Animated GIF", "动态 GIF";
    ExportFormatWebP => "Animated WebP", "动态 WebP";
    ExportBurnSubtitleToggle => "Burn active subtitle (external or embedded)", "烧录当前字幕（外挂或内嵌）";
    ExportBurnSecondarySubtitleToggle => "Also burn secondary subtitle (bilingual)", "同时烧录次字幕（双语）";
    ExportApplyCropRotationToggle => "Apply active crop & rotation", "应用当前裁切与旋转";
    ExportCropUnresolvedNoRotation => "Active crop can't be carried into this export (auto-detect or unknown video dimensions); set a rotation or use a numeric crop", "当前裁切无法带入导出（自动检测或未知视频尺寸）；请设置旋转或改用数值裁切";
    ExportCropUnresolvedRotationOnly => "Active crop can't be carried into this export (auto-detect or unknown video dimensions); only rotation will be applied", "当前裁切无法带入导出（自动检测或未知视频尺寸）；将仅应用旋转";
    ExportButton => "Export", "导出";
    Exporting => "Exporting…", "正在导出…";
    ExportCancelButton => "Cancel Export", "取消导出";
    ExportClipMenu => "Export A-B Clip…", "导出 A-B 片段…";
    CtxExportClip => "Export Clip…", "导出片段…";
    GenerateContactSheet => "Generate Contact Sheet", "生成缩略图拼板";
    CtxGenerateContactSheet => "Generate Contact Sheet", "生成缩略图拼板";
    ContactSheetGridLabel => "Contact sheet grid", "缩略图拼板网格";
    ContactSheetGenerating => "Generating contact sheet…", "正在生成缩略图拼板…";
    ContactSheetSaved => "Contact sheet saved: {0}", "缩略图拼板已保存：{0}";
    ContactSheetFailed => "Contact sheet failed: {0}", "生成缩略图拼板失败：{0}";
    ContactSheetNeedsVideo => "Contact sheet requires a local video with a known duration", "生成缩略图拼板需要本地视频且时长已知";
    ExportFfmpegDetected => "ffmpeg: {0}", "ffmpeg：{0}";
    ExportFfmpegNotFound => "ffmpeg not found; install ffmpeg to use export and contact sheets", "未找到 ffmpeg；请安装 ffmpeg 以使用导出和缩略图拼板";
    ExportComplete => "Clip exported: {0}", "片段已导出：{0}";
    ExportCancelled => "Export cancelled", "已取消导出";
    ExportInvalidRange => "End time must be after start time", "结束时间必须晚于开始时间";
    ExportNeedsLocalMedia => "Export requires a local media file", "导出需要本地媒体文件";
    Danmaku => "Danmaku", "弹幕";
    DanmakuOverlay => "Danmaku Overlay", "弹幕叠加";
    DanmakuEnable => "Enable danmaku overlay", "启用弹幕叠加";
    DanmakuAutoDiscover => "Auto-load sidecar XML", "自动加载同目录同名 XML";
    DanmakuOpacity => "Opacity", "不透明度";
    DanmakuFontScale => "Font scale", "字体缩放";
    DanmakuRegion => "Screen region", "显示区域";
    DanmakuRegionTopThird => "Top third", "上三分之一";
    DanmakuRegionHalf => "Top half", "上半屏";
    DanmakuRegionFull => "Full screen", "全屏";
    DanmakuScrollDuration => "Scroll duration", "滚动时长";
    DanmakuBlocklist => "Keyword blocklist", "关键词屏蔽";
    DanmakuBlocklistHint => "Comma-separated keywords to hide", "以逗号分隔要屏蔽的关键词";
    DanmakuBlocklistPlaceholder => "spoiler, 剧透", "spoiler, 剧透";
    LoadDanmaku => "Load Danmaku…", "加载弹幕…";
    DanmakuLoaded => "Danmaku loaded: {0}", "弹幕已加载：{0}";
    DanmakuLoadFailed => "Failed to load danmaku: {0}", "加载弹幕失败：{0}";
    OpenMediaBeforeDanmaku => "Open a media file before loading danmaku", "请先打开媒体文件再加载弹幕";
    CtxToggleDanmaku => "Toggle Danmaku", "切换弹幕";
    // --- Profiles & Workflow ---
    Profiles => "Playback Profiles", "播放配置";
    ProfilesAuto => "Auto-match profiles", "自动匹配播放配置";
    ProfilesAutoHint => "Apply the most specific matching profile when media loads or HDR/resolution arrives", "加载媒体或检测到 HDR/分辨率时应用最具体的匹配配置";
    ProfilesNone => "No playback profiles configured", "尚未配置播放配置";
    ProfilesStarters => "Starter templates", "起始模板";
    ProfileAnime => "Anime", "动漫";
    ProfileHdrCinema => "HDR Cinema", "HDR 影院";
    ProfileMusic => "Music", "音乐";
    ProfileBadge => "Profile: {0}", "配置：{0}";
    ProfileApplied => "Profile applied: {0}", "已应用配置：{0}";
    ProfileNotFound => "Profile not found: {0}", "未找到配置：{0}";
    ProfileCleared => "Profile cleared", "已清除配置";
    ProfileSaved => "Profile saved: {0}", "已保存配置：{0}";
    ProfileSaveFailed => "Failed to save profile: {0}", "保存配置失败：{0}";
    ProfileNameEmpty => "Profile name cannot be empty", "配置名称不能为空";
    ProfileNoProfiles => "No playback profiles configured", "尚未配置播放配置";
    ProfileConditionsCount => "{0} conditions", "{0} 个条件";
    ProfileManualOnly => "Manual only", "仅手动";
    ProfileAddStarter => "Add {0}", "添加 {0}";
    ProfileRemove => "Remove", "移除";
    ProfileOff => "Off", "关闭";
    ProfileSaveCurrent => "Save Current…", "保存当前…";
    ProfileNew => "New Profile", "新建配置";
    ProfileEdit => "Edit", "编辑";
    ProfileDeleted => "Profile deleted: {0}", "已删除配置：{0}";
    ProfileEditorNew => "New Playback Profile", "新建播放配置";
    ProfileEditorEdit => "Edit Playback Profile", "编辑播放配置";
    ProfileNameLabel => "Name", "名称";
    ProfileConditions => "Match conditions", "匹配条件";
    ProfileMediaKind => "Media type", "媒体类型";
    ProfileMediaAny => "Any", "任意";
    ProfilePathPatterns => "Path patterns", "路径模式";
    ProfilePathPatternsPlaceholder => "anime, */Movies/*", "anime, */Movies/*";
    ProfilePathPatternsHint => "Case-insensitive substrings or * / ? wildcards, separated by commas or newlines", "不区分大小写的子串或 * / ? 通配符，使用逗号或换行分隔";
    ProfileMinHeight => "Minimum height (px)", "最小高度（像素）";
    ProfileMinHeightPlaceholder => "e.g. 1080", "例如 1080";
    ProfileHdrOnly => "HDR only", "仅 HDR";
    ProfileNetworkOnly => "Network streams only", "仅网络流";
    ProfileConditionsHint => "Leave every condition empty to create a manual-only profile", "留空所有条件将创建仅手动应用的配置";
    ProfileOverridesKept => "Changing conditions keeps the existing overrides unchanged", "修改条件会保留已有覆盖项不变";
    ProfileOverrides => "Overrides", "覆盖项";
    ProfileOverridesHint => "Fields left on Inherit use the base configuration. Empty speed and subtitle scale fields also inherit.", "保持“继承”的字段使用基础配置。速度和字幕缩放留空也会继承。";
    ProfileInherit => "Inherit", "继承";
    ProfileOverride => "Override", "覆盖";
    ProfileSpeed => "Speed", "速度";
    ProfileSpeedPlaceholder => "Inherit (e.g. 1.25)", "继承（例如 1.25）";
    ProfileSpeedInvalid => "Speed must be a finite number", "速度必须为有限数字";
    ProfileSubtitleScale => "Subtitle scale", "字幕缩放";
    ProfileSubtitleScalePlaceholder => "Inherit (e.g. 1.0)", "继承（例如 1.0）";
    ProfileSubtitleScaleInvalid => "Subtitle scale must be a finite number", "字幕缩放必须为有限数字";
    ProfileShaders => "Shaders", "着色器";
    ProfileShadersPlaceholder => "One .glsl or .hook path per line", "每行一个 .glsl 或 .hook 路径";
    ProfilePreferredAudioLangs => "Preferred audio languages", "首选音频语言";
    ProfilePreferredSubtitleLangs => "Preferred subtitle languages", "首选字幕语言";
    ProfilePreferredLangsPlaceholder => "Inherit (e.g. ja,zh)", "继承（例如 ja,zh）";
    ProfileMoveUp => "Move Up", "上移";
    ProfileMoveDown => "Move Down", "下移";
    ProfileDuplicate => "Duplicate", "复制";
    ProfileDuplicated => "Profile duplicated: {0}", "已复制配置：{0}";
    ProfileOrderUpdated => "Profile order updated", "已更新配置顺序";
    ProfileNameDuplicate => "A profile named \"{0}\" already exists", "已存在名为“{0}”的配置";
    ProfileMinHeightInvalid => "Minimum height must be a positive whole number", "最小高度必须为正整数";
    ProfileCycleHint => "Cycle profiles: {0}", "切换配置：{0}";
    SaveProfileTitle => "Save Playback Profile", "保存播放配置";
    SaveProfileSubtitle => "Capture the current playback settings as a manual-only profile", "将当前播放设置保存为仅手动应用的配置";
    SaveProfileNameLabel => "Profile name", "配置名称";
    SaveProfilePlaceholder => "My profile", "我的配置";
    SaveProfileNameEmpty => "Profile name cannot be empty", "配置名称不能为空";
    SettingsHoldSpace2x => "Hold Space for temporary speed", "长按空格临时加速";
    SettingsHoldSpace2xHint => "Hold Space during playback to boost speed, release to restore", "播放时长按空格加速，松开恢复";
    SettingsHoldSpeed => "Hold speed", "长按速度";
    HoldSpeedPreset => "{0}x", "{0}x";
    CtxCommandPalette => "Command Palette…", "命令面板…";
    CommandPaletteTitle => "Command Palette", "命令面板";
    CommandPaletteSubtitle => "Search actions, profiles, presets, tracks and settings", "搜索操作、播放配置、预设、轨道和设置";
    CommandPalettePlaceholder => "Type a command or search…", "输入命令或搜索…";
    CommandPaletteNoResults => "No matching commands", "没有匹配的命令";
    CommandPaletteNoResultsHint => "Try a different action, profile or track name.", "请尝试其他操作、配置或轨道名称。";
    CommandPaletteHint => "Up/Down to navigate · Enter to run · Esc to close", "上下键选择 · Enter 执行 · Esc 关闭";
    CommandPaletteResults => "{0} commands", "{0} 条命令";
    CommandPaletteCategoryAction => "Action", "操作";
    CommandPaletteCategoryProfile => "Profile", "配置";
    CommandPaletteCategoryShader => "Shader Preset", "着色器预设";
    CommandPaletteCategoryAudio => "Audio Track", "音轨";
    CommandPaletteCategorySubtitle => "Subtitle Track", "字幕轨";
    CommandPaletteCategorySettings => "Settings", "设置";
    CommandPaletteSaveProfile => "Save Current Playback Profile…", "保存当前播放配置…";
    CommandPaletteProfilesMenu => "Playback Profiles…", "播放配置…";
    WelcomeContinueWatching => "Continue Watching", "继续观看";
    WelcomeRemaining => "{0} left", "剩余 {0}";
    SleepTimerSuspend => "Suspend System", "挂起系统";
    SleepTimerLockScreen => "Lock Screen", "锁定屏幕";
    PowerSuspendFailed => "Suspend unavailable: {0}", "无法挂起系统：{0}";
    PowerLockFailed => "Lock screen unavailable: {0}", "无法锁定屏幕：{0}";
    ActionCycleProfile => "Cycle Playback Profile", "切换播放配置";
    ActionOpenCommandPalette => "Command Palette", "命令面板";
    // --- Library Watch, Grid, Gestures & Tray ---
    LibraryViewList => "List", "列表";
    LibraryViewGrid => "Grid", "网格";
    LibraryWatchedAll => "All", "全部";
    LibraryUnwatched => "Unwatched", "未看";
    LibraryWatched => "Watched", "已看";
    AllTags => "All Tags", "全部标签";
    LibraryTagPlaceholder => "Add tag…", "添加标签…";
    SettingsLibraryAutoWatch => "Auto-watch library folders", "自动监视媒体库文件夹";
    SettingsLibraryAutoWatchHint => "Rescan watched folders in the background when media files change", "媒体文件变化时在后台重新扫描已监视的文件夹";
    SettingsDesktopNotifications => "Track desktop notifications", "曲目切换桌面通知";
    SettingsDesktopNotificationsHint => "Send a system notification when the playing track changes", "播放曲目变化时发送系统通知";
    SettingsCloseToTray => "Close to system tray", "关闭时最小化到托盘";
    TrayHideFailed => "Could not hide the player. The window is still open.", "无法隐藏播放器，窗口仍保持打开。";
    TrayRestoreFailed => "Could not restore the player window.", "无法恢复播放器窗口。";
    SettingsCloseToTrayHint => "Hide the window instead of quitting; use the tray menu to show or quit", "关闭窗口时隐藏到托盘，可通过托盘菜单显示或退出";
    SettingsInputGestures => "Input Gestures", "输入手势";
    SettingsSwipeSeek => "Horizontal swipe to seek", "水平滑动跳转";
    SettingsPinchZoom => "Ctrl+scroll / pinch zoom", "Ctrl+滚轮 / 捏合缩放";
    SettingsRightDragGestures => "Right-drag gestures", "右键拖动手势";
    SettingsAdvancedMpv => "Advanced mpv options", "高级 mpv 选项";
    SettingsExtraMpvOptions => "Extra libmpv options (key = value per line)", "额外 libmpv 选项（每行 key = value）";
    SettingsExtraMpvOptionsPlaceholder => "hwdec = auto-safe", "hwdec = auto-safe";
    SettingsExtraMpvOptionsHint => "Managed options vo, vid, idle, keep-open, osc and input-default-bindings are blocked for safety; unknown options are ignored with a warning.", "为防止冲突，vo、vid、idle、keep-open、osc 和 input-default-bindings 受保护；未知选项会被忽略并给出警告。";

    // Structured core OSD messages
    OsdError => "Error: {0}", "错误：{0}";
    OsdResumedAt => "Resumed at {0}", "从 {0} 继续播放";
    OsdSeek => "Seek {0}", "跳转 {0}";
    OsdSeekRelative => "Seek {0}s ({1})", "跳转 {0} 秒（{1}）";
    OsdVolume => "Volume {0}%", "音量 {0}%";
    OsdMuted => "Muted", "已静音";
    OsdUnmuted => "Unmuted", "已取消静音";
    OsdSpeed => "Speed {0}", "速度 {0}";
    OsdPlaybackMode => "Playback mode: {0}", "播放模式：{0}";
    OsdHardwareDecoding => "Hardware decoding: {0}", "硬件解码：{0}";
    OsdVisualizer => "Visualizer: {0}", "音频可视化：{0}";
    OsdAudioTrack => "Audio: {0}", "音轨：{0}";
    OsdSubtitleTrack => "Subtitles: {0}", "字幕：{0}";
    OsdSecondarySubtitleTrack => "Secondary subtitles: {0}", "次字幕：{0}";
    OsdSubtitleLoaded => "Subtitle loaded: {0}", "已加载字幕：{0}";
    OsdSubtitleDelay => "Subtitle delay {0}", "字幕延迟 {0}";
    OsdSubtitleScale => "Subtitle scale {0}%", "字幕缩放 {0}%";
    OsdSubtitlePosition => "Subtitle position {0}%", "字幕位置 {0}%";
    OsdSubtitlesShown => "Subtitles shown", "已显示字幕";
    OsdSubtitlesHidden => "Subtitles hidden", "已隐藏字幕";
    OsdPreviousSubtitle => "Previous subtitle", "上一条字幕";
    OsdNextSubtitle => "Next subtitle", "下一条字幕";
    OsdPreferredLanguagesUpdated => "Preferred languages updated", "首选语言已更新";
    OsdSubtitleEncoding => "Subtitle encoding: {0}", "字幕编码：{0}";
    OsdSentenceRepeatOff => "Sentence repeat off", "单句循环已关闭";
    OsdNoActiveSubtitleCue => "No active subtitle cue", "当前没有可用的字幕台词";
    OsdSentenceRepeatRange => "Sentence repeat: {0} – {1}", "单句循环：{0} – {1}";
    OsdSubtitleDelayZero => "Subtitle delay is zero", "字幕延迟为零";
    OsdNoExternalSrtSelected => "No external .srt subtitle selected", "未选择外部 .srt 字幕";
    OsdSaveDelaySrtOnly => "Save delay is only available for .srt subtitles", "仅 .srt 字幕支持保存延迟";
    OsdSubtitleDelaySavedToSrt => "Subtitle delay {0}s saved to .srt", "字幕延迟 {0}s 已保存到 .srt";
    OsdSubtitleDelaySaveFailed => "Failed to save subtitle delay: {0}", "保存字幕延迟失败：{0}";
    OsdSubtitleDelaySavedToFileOne => "Subtitle delay {0}s saved to .{1} ({2} cue)", "字幕延迟 {0}s 已保存到 .{1}（{2} 条字幕）";
    OsdSubtitleDelaySavedToFileMany => "Subtitle delay {0}s saved to .{1} ({2} cues)", "字幕延迟 {0}s 已保存到 .{1}（{2} 条字幕）";
    OsdNoSubtitleCuesFound => "No subtitle cues found; subtitle delay unchanged", "未找到字幕台词；字幕延迟保持不变";
    OsdUnsupportedSubtitleDelayFormat => "Save delay is only available for .srt, .vtt, .ass, and .ssa subtitles", "仅 .srt、.vtt、.ass 和 .ssa 字幕支持保存延迟";
    OsdNoExternalSubtitleSelected => "No external subtitle selected", "未选择外部字幕";
    OsdSubtitleCacheWriteRefused => "Refusing to write subtitle delay to extracted subtitle cache", "拒绝将字幕延迟写入提取的字幕缓存";
    OsdNoChapters => "No chapters", "没有章节";
    OsdChapterNotFound => "Chapter not found", "未找到章节";
    OsdChapter => "Chapter {0}: {1} ({2})", "章节 {0}：{1}（{2}）";
    OsdChapterUntitled => "Chapter {0} ({1})", "章节 {0}（{1}）";
    OsdFirstChapter => "First chapter", "已是第一章";
    OsdLastChapter => "Last chapter", "已是最后一章";
    OsdNoSkippableChapter => "No skippable chapter", "没有可跳过的章节";
    OsdChapterSkipSettingsUpdated => "Chapter skip settings updated", "章节跳过设置已更新";
    OsdDebanding => "Debanding {0}", "去色带：{0}";
    OsdInterpolation => "Motion interpolation {0}", "运动插值：{0}";
    OsdShadersActive => "Shaders active: {0}", "已启用着色器：{0}";
    OsdUnsupportedShaderFile => "Unsupported shader file (expected .glsl or .hook)", "不支持的着色器文件（应为 .glsl 或 .hook）";
    OsdShaderAlreadyActive => "Shader already active: {0}", "着色器已启用：{0}";
    OsdShaderAdded => "Added shader: {0} ({1} active)", "已添加着色器：{0}（共 {1} 个已启用）";
    OsdShaderNotActive => "Shader not active: {0}", "着色器未启用：{0}";
    OsdShaderRemoved => "Removed shader: {0} ({1} active)", "已移除着色器：{0}（共 {1} 个已启用）";
    OsdShaderMovedUp => "Shader moved up", "着色器已上移";
    OsdShaderMovedDown => "Shader moved down", "着色器已下移";
    OsdShaderOrderUpdated => "Shader order updated", "着色器顺序已更新";
    OsdShadersCleared => "Cleared active shaders", "已清除所有着色器";
    OsdShaderPresetNameEmpty => "Shader preset name cannot be empty", "着色器预设名称不能为空";
    OsdNoActiveShadersToSave => "No active shaders to save as a preset", "没有可保存为预设的已启用着色器";
    OsdShaderPresetSaved => "Shader preset saved: {0}", "着色器预设已保存：{0}";
    OsdShaderPresetNotFound => "Shader preset not found: {0}", "未找到着色器预设：{0}";
    OsdShaderPresetApplied => "Applied shader preset: {0} ({1} shaders)", "已应用着色器预设：{0}（{1} 个着色器）";
    OsdShaderPresetDeleted => "Shader preset deleted: {0}", "着色器预设已删除：{0}";
    OsdVideoTransformUpdated => "Video transform updated", "视频变换已更新";
    OsdVideoRotation => "Rotation {0}°", "旋转 {0}°";
    OsdFlipHorizontal => "Flip horizontal {0}", "水平翻转：{0}";
    OsdFlipVertical => "Flip vertical {0}", "垂直翻转：{0}";
    OsdAspectRatio => "Aspect ratio {0}", "宽高比 {0}";
    OsdVideoTransformReset => "Video transform reset", "视频变换已重置";
    OsdZoom => "Zoom {0}%", "缩放 {0}%";
    OsdPan => "Pan {0}%, {1}%", "平移 {0}%, {1}%";
    OsdPanCentered => "Pan centered", "平移已居中";
    OsdDeinterlace => "Deinterlace: {0}", "反交错：{0}";
    OsdToneMapping => "HDR tone mapping: {0}", "HDR 色调映射：{0}";
    OsdColorAdjustmentsUpdated => "Color adjustments updated", "色彩调整已更新";
    OsdBrightness => "Brightness {0}", "亮度 {0}";
    OsdContrast => "Contrast {0}", "对比度 {0}";
    OsdSaturation => "Saturation {0}", "饱和度 {0}";
    OsdGamma => "Gamma {0}", "伽马 {0}";
    OsdHue => "Hue {0}", "色相 {0}";
    OsdColorAdjustmentsReset => "Color adjustments reset", "色彩调整已重置";
    OsdVideoCrop => "Video crop: {0}", "视频裁切：{0}";
    OsdSeekThumbnails => "Seek-bar thumbnails {0}", "进度条缩略图：{0}";
    OsdAudioDelay => "Audio delay {0}s", "音频延迟 {0}s";
    OsdEqualizerOff => "Equalizer off", "均衡器已关闭";
    OsdEqualizer => "Equalizer: {0}", "均衡器：{0}";
    OsdAudioDevice => "Audio device: {0}", "音频设备：{0}";
    OsdLoudnessNormalization => "Loudness normalization: {0}", "响度归一化：{0}";
    OsdReplayGain => "ReplayGain: {0} ({1} dB)", "ReplayGain：{0}（{1} dB）";
    OsdGaplessAudio => "Gapless audio: {0}", "无缝音频：{0}";
    OsdChannelMix => "Channel mix: {0}", "声道混合：{0}";
    OsdAudioCrossfade => "Audio crossfade: {0}s", "音频淡入淡出：{0}s";
    OsdEqPresetNotFound => "EQ preset not found: {0}", "未找到均衡器预设：{0}";
    OsdScreenshotSaved => "Screenshot saved: {0}", "截图已保存：{0}";
    OsdScreenshotFailed => "Screenshot failed: {0}", "截图失败：{0}";
    OsdFrameStepForward => "Frame +1", "下一帧";
    OsdFrameStepBackward => "Frame -1", "上一帧";
    OsdAbLoopCleared => "A-B loop cleared", "A-B 循环已清除";
    OsdAbLoopA => "A-B loop: A at {0}", "A-B 循环：A 点 {0}";
    OsdAbLoopB => "A-B loop: B at {0}", "A-B 循环：B 点 {0}";
    OsdAbLoopRange => "A-B loop: {0} – {1}", "A-B 循环：{0} – {1}";
    OsdBookmarkNotFound => "Bookmark not found", "未找到书签";
    OsdBookmarkAt => "Bookmark at {0}", "书签：{0}";
    OsdBookmarkEntry => "{0} ({1})", "{0}（{1}）";
    OsdBookmarkAdded => "Bookmark added: {0}", "已添加书签：{0}";
    OsdBookmarkJumped => "Bookmark: {0}", "书签：{0}";
    OsdBookmarkRenamed => "Bookmark renamed", "书签已重命名";
    OsdBookmarkUpdated => "Bookmark updated", "书签已更新";
    OsdBookmarkNoteUpdated => "Bookmark note updated", "书签备注已更新";
    OsdBookmarkDeleted => "Bookmark deleted", "书签已删除";
    OsdBookmarkAddFailed => "Failed to add bookmark: {0}", "添加书签失败：{0}";
    OsdBookmarkRenameFailed => "Failed to rename bookmark: {0}", "重命名书签失败：{0}";
    OsdBookmarkUpdateFailed => "Failed to update bookmark: {0}", "更新书签失败：{0}";
    OsdBookmarkNoteUpdateFailed => "Failed to update bookmark note: {0}", "更新书签备注失败：{0}";
    OsdBookmarkDeleteFailed => "Failed to delete bookmark: {0}", "删除书签失败：{0}";
    OsdBookmarkNotSegment => "Bookmark is not a segment", "书签不是片段";
    OsdNoAbLoopOrSubtitleCue => "No A-B loop or active subtitle cue", "没有 A-B 循环或可用字幕台词";
    OsdSegmentBookmarkAdded => "Segment bookmark added: {0} [{1} - {2}]", "已添加片段书签：{0} [{1} - {2}]";
    OsdSegmentBookmarkAddFailed => "Failed to add segment bookmark: {0}", "添加片段书签失败：{0}";
    OsdSleepTimerOff => "Sleep timer off", "睡眠定时已关闭";
    OsdSleepTimerEndOfFile => "Sleep timer: End of file", "睡眠定时：本集结束";
    OsdSleepTimerSet => "Sleep timer: {0}", "睡眠定时：{0}";
    OsdSleepTimerCancelled => "Sleep timer cancelled", "睡眠定时已取消";
    OsdSleepTimerPausedAtEof => "Sleep timer: paused at end of file", "睡眠定时：已在文件末尾暂停";
    OsdSleepTimerQuittingAtEof => "Sleep timer: quitting at end of file", "睡眠定时：将在文件末尾退出";
    OsdSleepTimerSuspendAtEof => "Sleep timer: suspending system at end of file", "睡眠定时：将在文件末尾挂起系统";
    OsdSleepTimerLockAtEof => "Sleep timer: locking screen at end of file", "睡眠定时：将在文件末尾锁定屏幕";
    OsdSleepTimerFinishedPaused => "Sleep timer finished: playback paused", "睡眠定时结束：已暂停播放";
    OsdSleepTimerFinishedQuitting => "Sleep timer finished: quitting", "睡眠定时结束：正在退出";
    OsdSleepTimerFinishedSuspending => "Sleep timer finished: suspending system", "睡眠定时结束：正在挂起系统";
    OsdSleepTimerFinishedLocking => "Sleep timer finished: locking screen", "睡眠定时结束：正在锁定屏幕";
    OsdQueueSorted => "Queue sorted: {0}", "队列已排序：{0}";
    OsdQueueSortTitleAsc => "A–Z", "A–Z";
    OsdQueueSortTitleDesc => "Z–A", "Z–A";
    OsdQueueSortDurationAsc => "duration ascending", "按时长升序";
    OsdQueueSortDurationDesc => "duration descending", "按时长降序";
    OsdQueueReversed => "Queue reversed", "队列已反转";
    OsdNoQueueDuplicates => "No duplicate queue items found", "未发现重复的队列项目";
    OsdQueueDuplicatesRemovedOne => "Removed 1 duplicate queue item", "已移除 1 个重复的队列项目";
    OsdQueueDuplicatesRemovedMany => "Removed {0} duplicate queue items", "已移除 {0} 个重复的队列项目";
    OsdFavoriteAdded => "Added to favorites", "已添加到收藏";
    OsdFavoriteRemoved => "Removed from favorites", "已从收藏中移除";
    OsdFavoriteUpdateFailed => "Failed to update favorites: {0}", "更新收藏失败：{0}";
    OsdLibraryFolderAdded => "Library folder added", "已添加媒体库文件夹";
    OsdLibraryFolderRemoved => "Library folder removed", "已移除媒体库文件夹";
    OsdLibraryFolderAddFailed => "Failed to add library folder: {0}", "添加媒体库文件夹失败：{0}";
    OsdLibraryFolderRemoveFailed => "Failed to remove library folder: {0}", "移除媒体库文件夹失败：{0}";
    OsdLibraryScanComplete => "Library scan complete: {0} items", "媒体库扫描完成：{0} 个项目";
    OsdLibraryScanFailed => "Failed to update library: {0}", "更新媒体库失败：{0}";
    OsdNotAFolder => "Not a folder: {0}", "不是文件夹：{0}";
    OsdInvalidPlaylistName => "Invalid playlist name", "无效的播放列表名称";
    OsdPlaylistAlreadyExists => "Playlist already exists: {0}", "播放列表已存在：{0}";
    OsdPlaylistCreateFailed => "Failed to create playlist: {0}", "创建播放列表失败：{0}";
    OsdPlaylistCreated => "Playlist created: {0}", "已创建播放列表：{0}";
    OsdPlaylistSaveFailed => "Failed to save playlist: {0}", "保存播放列表失败：{0}";
    OsdPlaylistSaved => "Saved playlist: {0}", "已保存播放列表：{0}";
    OsdNothingPlaying => "Nothing is playing", "当前没有正在播放的内容";
    OsdPlaylistItemAdded => "Added to playlist", "已添加到播放列表";
    OsdPlaylistUpdateFailed => "Failed to update playlist: {0}", "更新播放列表失败：{0}";
    OsdPlaylistEmpty => "Playlist is empty", "播放列表为空";
    OsdSmartPlaylistEmpty => "Smart playlist is empty", "智能播放列表为空";
    OsdSmartPlaylistNameEmpty => "Smart playlist name cannot be empty", "智能播放列表名称不能为空";
    OsdSmartPlaylistAlreadyExists => "Smart playlist already exists: {0}", "智能播放列表已存在：{0}";
    OsdSmartPlaylistInvalidLimit => "Smart playlist limit must be between 1 and 500", "智能播放列表数量限制必须在 1 到 500 之间";
    OsdSmartPlaylistInvalidDurationRange => "Smart playlist minimum duration cannot exceed maximum duration", "智能播放列表最短时长不能大于最长时长";
    OsdSmartPlaylistInvalidAddedWithin => "Smart playlist added-within days must be a positive whole number", "智能播放列表添加天数必须是正整数";
    OsdSmartPlaylistCreated => "Smart playlist created: {0}", "已创建智能播放列表：{0}";
    OsdSmartPlaylistUpdated => "Smart playlist updated: {0}", "已更新智能播放列表：{0}";
    OsdSmartPlaylistCreateFailed => "Failed to create smart playlist: {0}", "创建智能播放列表失败：{0}";
    OsdSmartPlaylistUpdateFailed => "Failed to update smart playlist: {0}", "更新智能播放列表失败：{0}";
    OsdSmartPlaylistDeleted => "Smart playlist deleted", "已删除智能播放列表";
    OsdSmartPlaylistNotFound => "Smart playlist not found", "未找到智能播放列表";
    OsdSmartPlaylistDeleteFailed => "Failed to delete smart playlist: {0}", "删除智能播放列表失败：{0}";
    OsdStreamQuality => "Stream quality: {0}", "串流画质：{0}";
    OsdPlaylistItemNotFound => "Playlist item not found", "未找到播放列表项目";
    OsdPlaylistLoaded => "Loaded playlist", "已加载播放列表";
    OsdPlaylistRenamed => "Renamed playlist to {0}", "已将播放列表重命名为 {0}";
    OsdPlaylistNameUnavailable => "Playlist not found or name is reserved", "未找到播放列表或名称已被保留";
    OsdPlaylistRenameFailed => "Failed to rename playlist: {0}", "重命名播放列表失败：{0}";
    OsdPlaylistDeleted => "Playlist deleted", "已删除播放列表";
    OsdPlaylistNotFound => "Playlist not found", "未找到播放列表";
    OsdPlaylistDeleteFailed => "Failed to delete playlist: {0}", "删除播放列表失败：{0}";
    OsdPlaylistItemRemoved => "Removed from playlist", "已从播放列表中移除";
    OsdUrlEmpty => "URL cannot be empty", "链接不能为空";
    OsdInvalidUrl => "Invalid URL: {0}", "无效的链接：{0}";
    OsdPlaylistReadFailed => "Failed to read playlist {0}: {1}", "读取播放列表 {0} 失败：{1}";
    OsdPlaylistNoEntries => "No entries found in {0}", "{0} 中没有条目";
    OsdPlaylistImportedOne => "Imported 1 playlist item", "已导入 1 个播放列表条目";
    OsdPlaylistImportedMany => "Imported {0} playlist items", "已导入 {0} 个播放列表条目";
    OsdSettingsSaved => "Settings saved", "设置已保存";
    OsdNetworkSettingsSaved => "Network settings saved", "网络设置已保存";
    OsdAppearanceSettingsSaved => "Appearance settings saved", "外观设置已保存";
    OsdExportSettingsSaved => "Export settings saved", "导出设置已保存";
    OsdWatchStatsReset => "Watch statistics reset", "观看统计已重置";
    OsdWatchStatsResetFailed => "Failed to reset statistics: {0}", "重置统计失败：{0}";
    OsdDanmaku => "Danmaku {0}", "弹幕：{0}";
    OsdContactSheetGrid => "Contact sheet grid: {0}", "缩略图拼板网格：{0}";
    OsdFileNotFound => "File not found: {0}", "未找到文件：{0}";
    OsdNotAMediaFile => "Not a media file: {0}", "不是媒体文件：{0}";
    OsdUnsupportedMediaFile => "Unsupported media file: {0}", "不支持的媒体文件：{0}";
    OsdNoPlayableMedia => "No playable media found", "未找到可播放的媒体";
    OsdNoMediaLoaded => "No media loaded", "尚未加载媒体";
    OsdNoVideoLoaded => "No video loaded", "尚未加载视频";
    AutoLabel => "Auto", "自动";
    OsdOn => "on", "开启";
    OsdOff => "off", "关闭";
    // --- Desktop HUD tooltips, platform tray/dialog localization & remaining time ---
    TooltipRepeatMode => "Repeat Mode", "循环模式";
    TooltipShowRemaining => "Show remaining time", "显示剩余时间";
    TooltipShowTotal => "Show total duration", "显示总时长";
    TooltipMinimize => "Minimize", "最小化";
    TrayShow => "Show", "显示";
    TrayHide => "Hide", "隐藏";
    TrayTooltipDescription => "Media player", "媒体播放器";
    NotificationNowPlaying => "Now playing", "正在播放";
    DialogOpenMediaTitle => "Open Media", "打开媒体";
    DialogOpenFolderTitle => "Open Folder", "打开文件夹";
    DialogChooseFolderTitle => "Choose Folder", "选择文件夹";
    DialogLoadSubtitleTitle => "Load External Subtitle", "加载外部字幕";
    DialogLoadLyricsTitle => "Load Lyrics", "加载歌词";
    DialogLoadDanmakuTitle => "Load Danmaku", "加载弹幕";
    DialogImportPlaylistTitle => "Import Playlist", "导入播放列表";
    DialogExportPlaylistTitle => "Export Playlist", "导出播放列表";
    DialogImportShadersTitle => "Import GLSL Shaders", "导入 GLSL 着色器";
    DialogChooseCoverTitle => "Choose Cover Art", "选择封面";
    DialogMediaFilesFilter => "Media files", "媒体文件";
    DialogAllFilesFilter => "All files", "所有文件";
    DialogSubtitleFilesFilter => "Subtitle files", "字幕文件";
    DialogLyricsFilesFilter => "Lyrics files", "歌词文件";
    DialogDanmakuFilesFilter => "Danmaku files", "弹幕文件";
    DialogPlaylistFilesFilter => "Playlist files", "播放列表文件";
    DialogM3uPlaylistFilter => "M3U playlist", "M3U 播放列表";
    DialogGlslShadersFilter => "GLSL shaders", "GLSL 着色器";
    DialogImagesFilter => "Images", "图片";
    DialogBookmarkTsvFilter => "Anki TSV", "Anki TSV 文件";
    DialogBookmarkCsvFilter => "CSV", "CSV 文件";
    DialogBookmarkMarkdownFilter => "Markdown", "Markdown 文件";
    SettingsExtraMpvOptionsRestartHint => "Restart Lumina Player to apply: extra libmpv options take effect when the playback engine restarts.", "请重启 Lumina Player：额外 libmpv 选项会在播放引擎重新启动后生效。";
    SettingsExport => "Export", "导出";
    SettingsExportDirectory => "Export folder", "导出文件夹";
    SettingsFfmpegPath => "ffmpeg binary path", "ffmpeg 可执行文件路径";
    SettingsFfmpegPathPlaceholder => "Auto-detect (leave empty)", "自动检测（留空）";

    // Capability gating
    CapabilityBackendUnsupported => "Not supported by the current playback backend", "当前播放后端不支持此功能";
    CapabilitySettingsUnavailableHint => "Some settings are unavailable with the current playback backend.", "部分设置在当前播放后端上不可用。";
    CapabilityExternalFfmpegUnavailable => "External ffmpeg is unavailable on this platform", "此平台无法使用外部 ffmpeg";
    CapabilityExternalYtdlpUnavailable => "External yt-dlp is unavailable on this platform", "此平台无法使用外部 yt-dlp";
    SettingsAudioOutputDeviceHint => "Choose a detected device or enter a custom libmpv audio device name; leave empty for the system default.", "选择检测到的设备或输入自定义 libmpv 音频设备名称；留空使用系统默认。";
    CodepageAuto => "Auto", "自动";
    AspectRatioAuto => "Auto", "自动";
    ReplayGainBadge => "RG {0} ({1})", "RG {0}（{1}）";
    SaveEqPresetTitle => "Save EQ Preset", "保存均衡器预设";
    SaveEqPresetSubtitle => "Save the current equalizer curve as a named preset", "将当前均衡器曲线保存为命名预设";
    SaveEqPresetNameLabel => "Preset name", "预设名称";
    SaveEqPresetPlaceholder => "My EQ preset", "我的均衡器预设";
    SaveEqPresetNameEmpty => "Preset name cannot be empty", "预设名称不能为空";

    // W-A2 shared content/library/playlist keys (Lantern request)
    Remove => "Remove", "移除";
    Delete => "Delete", "删除";
    AddCurrent => "Add Current", "添加当前项";
    ImportMedia => "Import Media…", "导入媒体…";
    ImportComplete => "Imported media into the library folder", "已将媒体导入媒体库文件夹";
    ImportFailed => "Failed to import media into the library folder", "导入媒体到媒体库文件夹失败";
    ScanFailed => "Library scan failed", "媒体库扫描失败";
    NoCurrentMedia => "Open media first", "请先打开媒体";
    UnsupportedM3u => "Choose an .m3u or .m3u8 playlist", "请选择 .m3u 或 .m3u8 播放列表";
    PlaylistImportFailed => "Failed to import playlist", "导入播放列表失败";

    // --- Mobile parity P2: core experience ---
    @P2 P2SubtitleDiscovery => "Subtitle discovery", "字幕发现";
    @P2 P2SubtitleDiscoveryHint => "Find sidecar and online subtitles for the current media", "为当前媒体查找同目录及在线字幕";
    @P2 P2SubtitleStyling => "Subtitle appearance", "字幕外观";
    @P2 P2SubtitleStylingHint => "Adjust font, size, outline and background", "调整字体、字号、描边和背景";
    @P2 P2SubtitlesNotFound => "No subtitles found for this media", "未找到此媒体的字幕";
    @P2 P2LibraryScan => "Library scan", "媒体库扫描";
    @P2 P2LibraryScanHint => "Scan library folders for local media", "扫描媒体库文件夹中的本地媒体";
    @P2 P2LibraryViewMode => "View mode", "视图模式";
    @P2 P2ResumePrompt => "Resume from {0}?", "从 {0} 继续播放？";
    @P2 P2ResumeAction => "Resume", "继续播放";
    @P2 P2StartOver => "Start Over", "从头播放";
    @P2 P2ClearHistory => "Clear History", "清除历史";
    @P2 P2ClearHistoryConfirm => "Clear all playback history?", "确定清除所有播放历史？";
    @P2 P2RemoveFromHistory => "Remove from History", "从历史中移除";
    @P2 P2SearchPlaylistsPlaceholder => "Search playlists…", "搜索播放列表…";
    @P2 P2ThemeLocale => "Theme & Locale", "主题与语言";
    @P2 P2ThemeLocaleHint => "Choose light, dark or system appearance and the display language", "选择浅色、深色或跟随系统外观以及显示语言";
    @P2 P2LanguageHint => "Choose the app display language", "选择应用显示语言";
    @P2 P2ThemeHint => "Choose light, dark or follow the system theme", "选择浅色、深色或跟随系统主题";
    @P2 P2BackgroundAudio => "Background Audio", "后台音频";
    @P2 P2BackgroundAudioHint => "Keep playing audio while the app is in the background", "应用在后台时继续播放音频";
    @P2 P2PictureInPicture => "Picture-in-Picture", "画中画";
    @P2 P2MiniPlayerHint => "Show playback controls in a compact window", "在紧凑窗口中显示播放控制";
    @P2 P2MediaSession => "Media Session", "媒体会话";
    @P2 P2MediaSessionHint => "Show playback controls in system notifications and on the lock screen", "在系统通知和锁屏中显示播放控制";
    @P2 P2SystemIntegration => "System Integration", "系统集成";
    @P2 P2SystemIntegrationHint => "Integrate playback with system media controls and notifications", "将播放与系统媒体控制和通知集成";
    @P2 P2KeyboardShortcuts => "Keyboard Shortcuts", "键盘快捷键";
    @P2 P2RemoteShortcuts => "Remote Control Shortcuts", "遥控器快捷键";
    @P2 P2MediaKeyShortcuts => "Media Key Shortcuts", "媒体键快捷键";
    @P2 P2ShortcutsHint => "Configure shortcuts available on this device", "配置此设备上可用的快捷键";

    // --- Mobile parity P3: advanced feature parity ---
    @P3 P3SubtitleTools => "Advanced Subtitle Tools", "高级字幕工具";
    @P3 P3SubtitleSync => "Subtitle Sync", "字幕同步";
    @P3 P3SubtitleSyncHint => "Adjust subtitle timing to match audio and video", "调整字幕时间以匹配音视频";
    @P3 P3SubtitleDownloadHint => "Search and download subtitles in your preferred languages", "搜索并下载首选语言的字幕";
    @P3 P3SubtitleCodepageHint => "Choose the text encoding for external subtitles", "选择外部字幕的文本编码";
    @P3 P3SubtitleStyleHint => "Customize primary and secondary subtitle styles", "自定义主字幕和次字幕样式";
    @P3 P3AudioEngine => "Audio Engine", "音频引擎";
    @P3 P3AudioEngineHint => "Equalizer, crossfade, gapless playback, ReplayGain and channel mix", "均衡器、淡入淡出、无缝播放、ReplayGain 与声道混合";
    @P3 P3EqualizerBands => "Equalizer bands", "均衡器频段";
    @P3 P3CrossfadeDuration => "Crossfade duration", "淡入淡出时长";
    @P3 P3ReplayGainHint => "Normalize track and album loudness with ReplayGain metadata", "使用 ReplayGain 元数据统一单曲和专辑响度";
    @P3 P3GaplessHint => "Play consecutive tracks without gaps", "不间断地播放连续曲目";
    @P3 P3VideoTransforms => "Video Transforms", "视频变换";
    @P3 P3Crop => "Crop", "裁切";
    @P3 P3RotateHint => "Rotate the video in 90-degree steps", "以 90 度为步进旋转视频";
    @P3 P3DeinterlaceHint => "Remove interlacing artifacts from interlaced video", "去除隔行视频中的交错伪影";
    @P3 P3AspectRatioHint => "Choose how the video fits the screen", "选择视频在屏幕上的适应方式";
    @P3 P3HdrColor => "HDR & Color", "HDR 与色彩";
    @P3 P3ToneMappingHint => "Map HDR brightness to your display", "将 HDR 亮度映射到屏幕";
    @P3 P3ColorAdjustments => "Color Adjustments", "色彩调整";
    @P3 P3SeekThumbnails => "Seek Thumbnails", "进度条缩略图";
    @P3 P3SeekThumbnailsHint => "Show preview frames while scrubbing", "拖动进度条时显示预览帧";
    @P3 P3DanmakuSettings => "Danmaku Settings", "弹幕设置";
    @P3 P3DanmakuHint => "Overlay scrolling viewer comments on video", "在视频上叠加滚动弹幕";
    @P3 P3ProfilesHint => "Match playback settings to media automatically", "根据媒体自动匹配播放设置";
    @P3 P3ChapterSkipHint => "Automatically skip intros and outros based on chapter titles", "根据章节标题自动跳过片头和片尾";
    @P3 P3BookmarksHint => "Save and jump to timestamps or media segments", "保存并跳转到时间点或媒体片段";
    @P3 P3WatchStats => "Watch Stats", "观看统计";
    @P3 P3WatchStatsHint => "Track watch time and play counts", "记录观看时长和播放次数";
    @P3 P3ContinueWatchingHint => "Resume media you have not finished", "继续播放尚未看完的媒体";
    @P3 P3SleepTimerHint => "Pause or stop playback after a set time", "在设定时间后暂停或停止播放";

    // --- Mobile parity exemptions: graceful unavailable explanations ---
    @Exemption ExemptActionUnavailable => "Unavailable on this platform", "此平台不可用";
    @Exemption ExemptExplanation => "{0} is not available on this platform.", "{0} 在此平台上不可用。";
    @Exemption ExemptExplanationHint => "This feature requires desktop-only tooling and is disabled on this platform; other playback features still work.", "此功能需要桌面专用工具，在此平台上已禁用；其他播放功能仍可正常使用。";
    @Exemption ExemptDisabledNote => "Disabled on this platform to avoid unsupported behavior.", "此功能在此平台上已禁用，以避免出现不受支持的行为。";
    @Exemption ExemptShadersTitle => "GLSL Shaders & mpv Filters", "GLSL 着色器与 mpv 滤镜";
    @Exemption ExemptShadersUnavailable => "GLSL shaders and mpv-only filters are not available on this platform", "此平台不提供 GLSL 着色器和 mpv 专用滤镜";
    @Exemption ExemptShadersHint => "Debanding, motion interpolation and custom mpv filter graphs require the desktop mpv renderer and are unavailable on mobile platforms.", "去色带、运动插值和自定义 mpv 滤镜图需要桌面 mpv 渲染器，在移动平台上不可用。";
    @Exemption ExemptDebandUnavailable => "Debanding is unavailable on this platform", "此平台无法使用去色带";
    @Exemption ExemptInterpolationUnavailable => "Motion interpolation is unavailable on this platform", "此平台无法使用运动插值";
    @Exemption ExemptMpvFiltersUnavailable => "mpv-only filters are unavailable on this platform", "此平台无法使用 mpv 专用滤镜";
    @Exemption ExemptYtdlpTitle => "yt-dlp Stream Resolution", "yt-dlp 流解析";
    @Exemption ExemptYtdlpUnavailable => "yt-dlp stream resolution is unavailable on this platform", "此平台无法使用 yt-dlp 解析流";
    @Exemption ExemptYtdlpHint => "Direct HTTP, HTTPS and HLS links still play; open the media URL directly.", "直接 HTTP、HTTPS 和 HLS 链接仍可播放；请直接打开媒体链接。";
    @Exemption ExemptOpenDirectUrl => "Open Direct URL", "打开直接链接";
    @Exemption ExemptFfmpegTitle => "ffmpeg Export & Extraction", "ffmpeg 导出与提取";
    @Exemption ExemptFfmpegUnavailable => "Clip export, contact sheets, subtitle burn-in and embedded transcript extraction are unavailable on this platform", "此平台无法使用片段导出、缩略图拼板、字幕烧录和内嵌字幕文本提取";
    @Exemption ExemptFfmpegHint => "These tools rely on the external ffmpeg CLI, which is unavailable in the mobile sandbox.", "这些工具依赖外部 ffmpeg 命令行工具，在移动沙箱中不可用。";
    @Exemption ExemptClipExportUnavailable => "Clip and GIF export are unavailable on this platform", "此平台无法使用片段和 GIF 导出";
    @Exemption ExemptContactSheetUnavailable => "Contact sheet generation is unavailable on this platform", "此平台无法生成缩略图拼板";
    @Exemption ExemptSubtitleBurnInUnavailable => "Subtitle burn-in is unavailable on this platform", "此平台无法烧录字幕";
    @Exemption ExemptTranscriptExtractionUnavailable => "Embedded transcript extraction is unavailable on this platform", "此平台无法提取内嵌字幕文本";
}

/// Convenience alias for [`translate`].
pub fn text(locale: Locale, key: Key) -> &'static str {
    translate(locale, key)
}

/// Localized shortcut action label for the 62 logical actions.
pub fn shortcut_label(locale: Locale, action: &str) -> Option<&'static str> {
    let key = match action {
        "play_pause" => Key::ActionPlayPause,
        "seek_backward" => Key::ActionSeekBackward,
        "seek_forward" => Key::ActionSeekForward,
        "seek_backward_large" => Key::ActionSeekBackwardLarge,
        "seek_forward_large" => Key::ActionSeekForwardLarge,
        "volume_up" => Key::ActionVolumeUp,
        "volume_down" => Key::ActionVolumeDown,
        "mute" => Key::ActionMute,
        "fullscreen" => Key::ActionFullscreen,
        "exit_fullscreen" => Key::ActionExitFullscreen,
        "speed_down" => Key::ActionSpeedDown,
        "speed_up" => Key::ActionSpeedUp,
        "speed_reset" => Key::ActionSpeedReset,
        "cycle_subtitle" => Key::ActionCycleSubtitle,
        "cycle_secondary_subtitle" => Key::ActionCycleSecondarySubtitle,
        "cycle_audio" => Key::ActionCycleAudio,
        "subtitle_delay_down" => Key::ActionSubtitleDelayDown,
        "subtitle_delay_up" => Key::ActionSubtitleDelayUp,
        "stats" => Key::ActionStats,
        "toggle_sidebar" => Key::ActionToggleSidebar,
        "open_file" => Key::ActionOpenFile,
        "open_url" => Key::ActionOpenUrl,
        "open_settings" => Key::ActionOpenSettings,
        "next" => Key::ActionNext,
        "previous" => Key::ActionPrevious,
        "quit" => Key::ActionQuit,
        "chapter_prev" => Key::ActionChapterPrev,
        "chapter_next" => Key::ActionChapterNext,
        "ab_loop" => Key::ActionAbLoop,
        "ab_loop_clear" => Key::ActionAbLoopClear,
        "screenshot" => Key::ActionScreenshot,
        "screenshot_video" => Key::ActionScreenshotVideo,
        "frame_step_forward" => Key::ActionFrameStepForward,
        "frame_step_backward" => Key::ActionFrameStepBackward,
        "audio_delay_down" => Key::ActionAudioDelayDown,
        "audio_delay_up" => Key::ActionAudioDelayUp,
        "rotate_video" => Key::ActionRotateVideo,
        "toggle_always_on_top" => Key::ActionToggleAlwaysOnTop,
        "add_bookmark" => Key::ActionAddBookmark,
        "toggle_bookmarks" => Key::ActionToggleBookmarks,
        "toggle_lyrics" => Key::ActionToggleLyrics,
        "toggle_mini_player" => Key::ActionToggleMiniPlayer,
        "global_search" => Key::ActionGlobalSearch,
        "toggle_favorite" => Key::ActionToggleFavorite,
        "zoom_in" => Key::ActionZoomIn,
        "zoom_out" => Key::ActionZoomOut,
        "zoom_reset" => Key::ActionZoomReset,
        "cycle_deinterlace" => Key::ActionCycleDeinterlace,
        "subtitle_scale_up" => Key::ActionSubtitleScaleUp,
        "subtitle_scale_down" => Key::ActionSubtitleScaleDown,
        "toggle_sleep_timer" => Key::ActionToggleSleepTimer,
        "toggle_sub_visibility" => Key::ActionToggleSubVisibility,
        "sub_seek_prev" => Key::ActionSubSeekPrev,
        "sub_seek_next" => Key::ActionSubSeekNext,
        "toggle_deband" => Key::ActionToggleDeband,
        "open_media_info" => Key::ActionOpenMediaInfo,
        "skip_chapter" => Key::ActionSkipChapter,
        // --- Audiophile Engine ---
        "lyrics_offset_down" => Key::ActionLyricsOffsetDown,
        "lyrics_offset_up" => Key::ActionLyricsOffsetUp,
        // --- Subtitle Study Tools ---
        "toggle_sentence_repeat" => Key::ActionToggleSentenceRepeat,
        // --- Video Crop, Export & Danmaku ---
        "cycle_video_crop" => Key::ActionCycleVideoCrop,
        "toggle_danmaku" => Key::ActionToggleDanmaku,
        // --- Profiles & Workflow ---
        "cycle_profile" => Key::ActionCycleProfile,
        "open_command_palette" => Key::ActionOpenCommandPalette,
        _ => return None,
    };
    Some(translate(locale, key))
}

/// Localized danmaku screen-region label.
pub fn danmaku_region_label(locale: Locale, region: DanmakuRegion) -> &'static str {
    match region {
        DanmakuRegion::TopThird => translate(locale, Key::DanmakuRegionTopThird),
        DanmakuRegion::Half => translate(locale, Key::DanmakuRegionHalf),
        DanmakuRegion::Full => translate(locale, Key::DanmakuRegionFull),
    }
}

/// Localized clip export format label.
pub fn export_format_label(locale: Locale, format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::CopyVideo => translate(locale, Key::ExportFormatCopyVideo),
        ExportFormat::EncodeMp4 => translate(locale, Key::ExportFormatEncodeMp4),
        ExportFormat::AudioOnly => translate(locale, Key::ExportFormatAudioOnly),
        ExportFormat::Gif => translate(locale, Key::ExportFormatGif),
        ExportFormat::WebP => translate(locale, Key::ExportFormatWebP),
    }
}

/// Localized bookmark export action label.
pub fn bookmark_export_label(locale: Locale, format: BookmarkExportFormat) -> &'static str {
    match format {
        BookmarkExportFormat::AnkiTsv => translate(locale, Key::ExportBookmarksAnki),
        BookmarkExportFormat::Csv => translate(locale, Key::ExportBookmarksCsv),
        BookmarkExportFormat::Markdown => translate(locale, Key::ExportBookmarksMarkdown),
    }
}

/// Localized quality preset label.
pub fn quality_label(locale: Locale, quality: StreamQuality) -> &'static str {
    match quality {
        StreamQuality::Best => translate(locale, Key::QualityBest),
        StreamQuality::Max1080p => translate(locale, Key::QualityMax1080p),
        StreamQuality::Max720p => translate(locale, Key::QualityMax720p),
        StreamQuality::Max480p => translate(locale, Key::QualityMax480p),
        StreamQuality::AudioOnly => translate(locale, Key::QualityAudioOnly),
    }
}

/// Localized repeat mode label.
pub fn repeat_label(locale: Locale, mode: RepeatMode) -> &'static str {
    match mode {
        RepeatMode::Off => translate(locale, Key::RepeatOff),
        RepeatMode::RepeatAll => translate(locale, Key::RepeatAll),
        RepeatMode::RepeatOne => translate(locale, Key::RepeatOne),
        RepeatMode::Shuffle => translate(locale, Key::Shuffle),
    }
}

/// Localized deinterlace mode label.
pub fn deinterlace_label(locale: Locale, mode: DeinterlaceMode) -> &'static str {
    match mode {
        DeinterlaceMode::Off => translate(locale, Key::Off),
        DeinterlaceMode::Auto => translate(locale, Key::DeinterlaceAuto),
        DeinterlaceMode::On => translate(locale, Key::DeinterlaceOn),
    }
}

/// Localized HDR tone mapping mode label.
pub fn tone_mapping_label(locale: Locale, mode: ToneMappingMode) -> &'static str {
    match mode {
        ToneMappingMode::Auto => translate(locale, Key::ToneMappingAuto),
        ToneMappingMode::Clip => translate(locale, Key::ToneMappingClip),
        ToneMappingMode::Hable => translate(locale, Key::ToneMappingHable),
        ToneMappingMode::Reinhard => translate(locale, Key::ToneMappingReinhard),
        ToneMappingMode::Bt2390 => translate(locale, Key::ToneMappingBt2390),
        ToneMappingMode::Spline => translate(locale, Key::ToneMappingSpline),
    }
}

/// Localized audio loudness normalization label.
pub fn audio_norm_label(locale: Locale, mode: AudioNormalization) -> &'static str {
    match mode {
        AudioNormalization::Off => translate(locale, Key::Off),
        AudioNormalization::Dynamic => translate(locale, Key::AudioNormDynamic),
        AudioNormalization::EbuR128 => translate(locale, Key::AudioNormEbuR128),
    }
}

/// Localized display label for a subtitle codepage value.
pub fn subtitle_codepage_label(locale: Locale, codepage: &str) -> String {
    match lumina_core::normalize_codepage(codepage).as_str() {
        lumina_core::SUBTITLE_CODEPAGE_AUTO => translate(locale, Key::CodepageAuto).to_string(),
        "utf-8" => "UTF-8".to_string(),
        "gb18030" => "GB18030".to_string(),
        "big5" => "Big5".to_string(),
        "shift_jis" => "Shift-JIS".to_string(),
        "euc-kr" => "EUC-KR".to_string(),
        "windows-1252" => "Windows-1252".to_string(),
        "utf-16le" => "UTF-16LE".to_string(),
        "utf-16be" => "UTF-16BE".to_string(),
        other => other.to_string(),
    }
}

/// Localized aspect ratio label (`Auto` is translated, ratios are literal).
pub fn aspect_ratio_label(locale: Locale, aspect: AspectRatio) -> &'static str {
    match aspect {
        AspectRatio::Auto => translate(locale, Key::AspectRatioAuto),
        other => other.label(),
    }
}

/// Localized display name for built-in starter profiles, preserving custom
/// profile names verbatim.
pub fn profile_name_label(locale: Locale, name: &str) -> String {
    let key = if name.eq_ignore_ascii_case("Anime") {
        Some(Key::ProfileAnime)
    } else if name.eq_ignore_ascii_case("HDR Cinema") {
        Some(Key::ProfileHdrCinema)
    } else if name.eq_ignore_ascii_case("Music") {
        Some(Key::ProfileMusic)
    } else {
        None
    };
    match key {
        Some(key) => translate(locale, key).to_string(),
        None => name.to_string(),
    }
}

// --- Audiophile Engine ---

/// Localized ReplayGain mode label.
pub fn replaygain_label(locale: Locale, mode: lumina_core::ReplayGainMode) -> &'static str {
    use lumina_core::ReplayGainMode;
    match mode {
        ReplayGainMode::Off => translate(locale, Key::Off),
        ReplayGainMode::Track => translate(locale, Key::ReplayGainTrack),
        ReplayGainMode::Album => translate(locale, Key::ReplayGainAlbum),
    }
}

/// Localized gapless audio mode label.
pub fn gapless_label(locale: Locale, mode: lumina_core::GaplessAudioMode) -> &'static str {
    use lumina_core::GaplessAudioMode;
    match mode {
        GaplessAudioMode::Off => translate(locale, Key::Off),
        GaplessAudioMode::Weak => translate(locale, Key::GaplessWeak),
        GaplessAudioMode::On => translate(locale, Key::On),
    }
}

/// Localized channel mix mode label.
pub fn channel_mix_label(locale: Locale, mix: lumina_core::AudioChannelMix) -> &'static str {
    use lumina_core::AudioChannelMix;
    match mix {
        AudioChannelMix::Auto => translate(locale, Key::ChannelMixAuto),
        AudioChannelMix::StereoDownmix => translate(locale, Key::ChannelMixStereoDownmix),
        AudioChannelMix::Mono => translate(locale, Key::ChannelMixMono),
        AudioChannelMix::NightMode => translate(locale, Key::ChannelMixNightMode),
    }
}

/// Localized ten-band equalizer preset label.
pub fn eq_preset_label(locale: Locale, preset: lumina_core::AudioEqPreset) -> &'static str {
    use lumina_core::AudioEqPreset;
    let key = match preset {
        AudioEqPreset::Flat => Key::EqFlat,
        AudioEqPreset::BassBoost => Key::EqBassBoost,
        AudioEqPreset::Vocal => Key::EqVocal,
        AudioEqPreset::Treble => Key::EqTreble,
        AudioEqPreset::Cinema => Key::EqCinema,
        AudioEqPreset::Rock => Key::EqRock,
        AudioEqPreset::Classical => Key::EqClassical,
        AudioEqPreset::Electronic => Key::EqElectronic,
        AudioEqPreset::Custom => Key::EqCustom,
    };
    translate(locale, key)
}

/// Localized smart chapter skip mode label.
pub fn skip_chapter_mode_label(locale: Locale, mode: SkipChapterMode) -> &'static str {
    match mode {
        SkipChapterMode::Off => translate(locale, Key::Off),
        SkipChapterMode::Prompt => translate(locale, Key::SkipModePrompt),
        SkipChapterMode::AutoSkip => translate(locale, Key::SkipModeAutoSkip),
    }
}

/// Localized intro/outro skip kind label.
pub fn skip_chapter_kind_label(locale: Locale, kind: ChapterSkipKind) -> &'static str {
    match kind {
        ChapterSkipKind::Intro => translate(locale, Key::SkipIntro),
        ChapterSkipKind::Outro => translate(locale, Key::SkipOutro),
    }
}

// --- Audio Visuals, Tags & Groups ---

/// Localized audio visualizer mode label.
pub fn visualizer_mode_label(locale: Locale, mode: lumina_core::VisualizerMode) -> &'static str {
    match mode {
        lumina_core::VisualizerMode::Off => translate(locale, Key::Off),
        lumina_core::VisualizerMode::SpectrumBars => translate(locale, Key::VisualizerSpectrumBars),
        lumina_core::VisualizerMode::Waveform => translate(locale, Key::VisualizerWaveform),
    }
}

/// Localized media-kind filter label for custom smart playlists.
pub fn smart_playlist_media_label(locale: Locale, kind: SmartPlaylistMediaKind) -> &'static str {
    match kind {
        SmartPlaylistMediaKind::Any => translate(locale, Key::SmartPlaylistMediaAny),
        SmartPlaylistMediaKind::Video => translate(locale, Key::SmartPlaylistMediaVideo),
        SmartPlaylistMediaKind::Audio => translate(locale, Key::SmartPlaylistMediaAudio),
    }
}

/// Localized watched-state filter label for custom smart playlists.
pub fn smart_playlist_watched_label(locale: Locale, watched: SmartPlaylistWatched) -> &'static str {
    match watched {
        SmartPlaylistWatched::Any => translate(locale, Key::SmartPlaylistWatchedAny),
        SmartPlaylistWatched::Watched => translate(locale, Key::SmartPlaylistWatchedWatched),
        SmartPlaylistWatched::Unwatched => translate(locale, Key::SmartPlaylistWatchedUnwatched),
    }
}

/// Localized resume-state label for custom smart playlists.
pub fn smart_playlist_resume_label(locale: Locale, resume: SmartPlaylistResume) -> &'static str {
    match resume {
        SmartPlaylistResume::Any => translate(locale, Key::SmartPlaylistResumeAny),
        SmartPlaylistResume::InProgress => translate(locale, Key::SmartPlaylistResumeInProgress),
        SmartPlaylistResume::NotInProgress => {
            translate(locale, Key::SmartPlaylistResumeNotInProgress)
        }
    }
}

/// Localized sort-order label for custom smart playlists.
pub fn smart_playlist_sort_label(locale: Locale, sort: SmartPlaylistSort) -> &'static str {
    match sort {
        SmartPlaylistSort::RecentlyAdded => translate(locale, Key::SmartPlaylistSortRecentlyAdded),
        SmartPlaylistSort::MostPlayed => translate(locale, Key::SmartPlaylistSortMostPlayed),
        SmartPlaylistSort::Title => translate(locale, Key::SmartPlaylistSortTitle),
        SmartPlaylistSort::Duration => translate(locale, Key::SmartPlaylistSortDuration),
    }
}

/// Localized folder-scope label for custom smart playlists.
pub fn smart_playlist_folder_scope_label(
    locale: Locale,
    scope: SmartPlaylistFolderScope,
) -> &'static str {
    match scope {
        SmartPlaylistFolderScope::Any => translate(locale, Key::SmartPlaylistFolderAny),
        SmartPlaylistFolderScope::All => translate(locale, Key::SmartPlaylistFolderAll),
    }
}

fn on_off_state(locale: Locale, enabled: bool) -> &'static str {
    translate(locale, if enabled { Key::OsdOn } else { Key::OsdOff })
}

fn hwdec_label(locale: Locale, mode: HwDecMode) -> &'static str {
    match mode {
        HwDecMode::AutoSafe => translate(locale, Key::AutoSafe),
        HwDecMode::VaApi => translate(locale, Key::VaApi),
        HwDecMode::NvDec => translate(locale, Key::NvDec),
        HwDecMode::Vulkan => translate(locale, Key::VulkanVideo),
        HwDecMode::VideoToolbox => translate(locale, Key::VideoToolbox),
        HwDecMode::D3d11va => translate(locale, Key::D3d11va),
        HwDecMode::Off => translate(locale, Key::Software),
    }
}

fn video_crop_label(locale: Locale, mode: VideoCropMode) -> &'static str {
    match mode {
        VideoCropMode::Off => translate(locale, Key::Off),
        VideoCropMode::AutoDetect => translate(locale, Key::CropAuto),
        VideoCropMode::Ratio235 => "2.35:1",
        VideoCropMode::Ratio169 => "16:9",
        VideoCropMode::Ratio43 => "4:3",
        VideoCropMode::Custom { .. } => translate(locale, Key::CropCustom),
    }
}

fn queue_sort_label(locale: Locale, sort_by: QueueSortBy) -> &'static str {
    match sort_by {
        QueueSortBy::TitleAsc => translate(locale, Key::OsdQueueSortTitleAsc),
        QueueSortBy::TitleDesc => translate(locale, Key::OsdQueueSortTitleDesc),
        QueueSortBy::DurationAsc => translate(locale, Key::OsdQueueSortDurationAsc),
        QueueSortBy::DurationDesc => translate(locale, Key::OsdQueueSortDurationDesc),
    }
}

fn bookmark_entry(locale: Locale, label: &str, time: &str) -> String {
    let label = label.trim();
    if label.is_empty() {
        locale.fmt(Key::OsdBookmarkAt, &[time])
    } else {
        locale.fmt(Key::OsdBookmarkEntry, &[label, time])
    }
}

fn format_track_parts(locale: Locale, parts: &[String], id: i64, external: bool) -> String {
    let base = if parts.is_empty() {
        locale.fmt(Key::TrackFallback, &[&id.to_string()])
    } else {
        parts.join(" · ")
    };
    if external {
        locale.fmt(Key::TrackExternalSuffix, &[&base])
    } else {
        base
    }
}

/// Localized short track label, e.g. `English · eng (external)` or `Track 2`.
pub fn track_label(locale: Locale, track: &TrackInfo) -> String {
    format_track_parts(locale, &track.label_parts(), track.id, track.external)
}

/// Localized track label for structured core track OSD messages.
pub fn track_osd_label(locale: Locale, label: &TrackLabel) -> String {
    format_track_parts(locale, &label.parts, label.id, label.external)
}

/// Localized chapter label, falling back to `Chapter N` / `章节 N`.
pub fn chapter_label(locale: Locale, chapter: &ChapterInfo) -> String {
    match chapter.title_text() {
        Some(title) => title.to_string(),
        None => locale.fmt(Key::ChapterFallback, &[&(chapter.index + 1).to_string()]),
    }
}

fn track_osd_label_or_off(locale: Locale, label: Option<&TrackLabel>) -> String {
    match label {
        Some(label) => track_osd_label(locale, label),
        None => translate(locale, Key::Off).to_string(),
    }
}

/// Format a structured core OSD message in the active UI locale.
pub fn format_osd(locale: Locale, message: &OsdMessage) -> String {
    use OsdMessage::*;
    match message {
        Error(error) => locale.fmt(Key::OsdError, &[error]),
        ResumedAt(time) => locale.fmt(Key::OsdResumedAt, &[time]),
        Seek(time) => locale.fmt(Key::OsdSeek, &[time]),
        SeekRelative { delta_secs, target } => {
            let sign = if *delta_secs >= 0 { "+" } else { "" };
            let delta = format!("{sign}{delta_secs}");
            locale.fmt(Key::OsdSeekRelative, &[&delta, target])
        }
        Volume(volume) => locale.fmt(Key::OsdVolume, &[&format!("{volume:.0}")]),
        Muted => translate(locale, Key::OsdMuted).to_string(),
        Unmuted => translate(locale, Key::OsdUnmuted).to_string(),
        Speed(speed) => locale.fmt(Key::OsdSpeed, &[&format_speed(*speed)]),
        PlaybackMode(mode) => locale.fmt(Key::OsdPlaybackMode, &[repeat_label(locale, *mode)]),
        HardwareDecoding(mode) => {
            locale.fmt(Key::OsdHardwareDecoding, &[hwdec_label(locale, *mode)])
        }
        Visualizer(mode) => locale.fmt(Key::OsdVisualizer, &[visualizer_mode_label(locale, *mode)]),
        StreamQuality(quality) => {
            locale.fmt(Key::OsdStreamQuality, &[quality_label(locale, *quality)])
        }
        AudioTrack(label) => {
            let label = track_osd_label_or_off(locale, label.as_ref());
            locale.fmt(Key::OsdAudioTrack, &[&label])
        }
        SubtitleTrack(label) => {
            let label = track_osd_label_or_off(locale, label.as_ref());
            locale.fmt(Key::OsdSubtitleTrack, &[&label])
        }
        SecondarySubtitleTrack(label) => {
            let label = track_osd_label_or_off(locale, label.as_ref());
            locale.fmt(Key::OsdSecondarySubtitleTrack, &[&label])
        }
        SubtitleLoaded(name) => locale.fmt(Key::OsdSubtitleLoaded, &[name]),
        SubtitleDelay(delay) => locale.fmt(Key::OsdSubtitleDelay, &[&format!("{delay:+.1}s")]),
        SubtitleScale(scale) => locale.fmt(Key::OsdSubtitleScale, &[&format!("{scale:.0}")]),
        SubtitlePosition(pos) => locale.fmt(Key::OsdSubtitlePosition, &[&pos.to_string()]),
        SubtitlesVisible(true) => translate(locale, Key::OsdSubtitlesShown).to_string(),
        SubtitlesVisible(false) => translate(locale, Key::OsdSubtitlesHidden).to_string(),
        SubtitleCue { previous: true } => translate(locale, Key::OsdPreviousSubtitle).to_string(),
        SubtitleCue { previous: false } => translate(locale, Key::OsdNextSubtitle).to_string(),
        PreferredLanguagesUpdated => {
            translate(locale, Key::OsdPreferredLanguagesUpdated).to_string()
        }
        SubtitleEncoding(encoding) => {
            let label = subtitle_codepage_label(locale, encoding);
            locale.fmt(Key::OsdSubtitleEncoding, &[&label])
        }
        SentenceRepeatOff => translate(locale, Key::OsdSentenceRepeatOff).to_string(),
        NoActiveSubtitleCue => translate(locale, Key::OsdNoActiveSubtitleCue).to_string(),
        SentenceRepeatRange { start, end } => {
            locale.fmt(Key::OsdSentenceRepeatRange, &[start, end])
        }
        SubtitleDelayZero => translate(locale, Key::OsdSubtitleDelayZero).to_string(),
        NoExternalSrtSelected => translate(locale, Key::OsdNoExternalSrtSelected).to_string(),
        SaveDelaySrtOnly => translate(locale, Key::OsdSaveDelaySrtOnly).to_string(),
        SubtitleDelaySavedToSrt(delay) => {
            locale.fmt(Key::OsdSubtitleDelaySavedToSrt, &[&format!("{delay:+.1}")])
        }
        SubtitleDelaySaveFailed(error) => locale.fmt(Key::OsdSubtitleDelaySaveFailed, &[error]),
        SubtitleDelaySavedToFile {
            delay,
            format,
            cues,
        } => {
            let delay = format!("{delay:+.1}");
            let cue_count = *cues;
            let cues = cue_count.to_string();
            let key = if cue_count == 1 {
                Key::OsdSubtitleDelaySavedToFileOne
            } else {
                Key::OsdSubtitleDelaySavedToFileMany
            };
            locale.fmt(key, &[&delay, format.as_str(), &cues])
        }
        NoSubtitleCuesFound => translate(locale, Key::OsdNoSubtitleCuesFound).to_string(),
        UnsupportedSubtitleDelayFormat => {
            translate(locale, Key::OsdUnsupportedSubtitleDelayFormat).to_string()
        }
        NoExternalSubtitleSelected => {
            translate(locale, Key::OsdNoExternalSubtitleSelected).to_string()
        }
        SubtitleCacheWriteRefused => {
            translate(locale, Key::OsdSubtitleCacheWriteRefused).to_string()
        }
        OpenMediaBeforeSubtitles => translate(locale, Key::OpenMediaBeforeSubtitles).to_string(),
        NoChapters => translate(locale, Key::OsdNoChapters).to_string(),
        ChapterNotFound => translate(locale, Key::OsdChapterNotFound).to_string(),
        Chapter {
            number,
            label,
            time,
        } => {
            let number = number.to_string();
            if label.trim().is_empty() {
                locale.fmt(Key::OsdChapterUntitled, &[&number, time])
            } else {
                locale.fmt(Key::OsdChapter, &[&number, label, time])
            }
        }
        FirstChapter => translate(locale, Key::OsdFirstChapter).to_string(),
        LastChapter => translate(locale, Key::OsdLastChapter).to_string(),
        NoSkippableChapter => translate(locale, Key::OsdNoSkippableChapter).to_string(),
        ChapterSkipSettingsUpdated => {
            translate(locale, Key::OsdChapterSkipSettingsUpdated).to_string()
        }
        Deband(enabled) => locale.fmt(Key::OsdDebanding, &[on_off_state(locale, *enabled)]),
        Interpolation(enabled) => {
            locale.fmt(Key::OsdInterpolation, &[on_off_state(locale, *enabled)])
        }
        ShadersActive(count) => locale.fmt(Key::OsdShadersActive, &[&count.to_string()]),
        UnsupportedShaderFile => translate(locale, Key::OsdUnsupportedShaderFile).to_string(),
        ShaderAlreadyActive(path) => locale.fmt(Key::OsdShaderAlreadyActive, &[path]),
        ShaderAdded { path, active } => {
            locale.fmt(Key::OsdShaderAdded, &[path, &active.to_string()])
        }
        ShaderNotActive(path) => locale.fmt(Key::OsdShaderNotActive, &[path]),
        ShaderRemoved { path, active } => {
            locale.fmt(Key::OsdShaderRemoved, &[path, &active.to_string()])
        }
        ShaderMovedUp => translate(locale, Key::OsdShaderMovedUp).to_string(),
        ShaderMovedDown => translate(locale, Key::OsdShaderMovedDown).to_string(),
        ShaderOrderUpdated => translate(locale, Key::OsdShaderOrderUpdated).to_string(),
        ShadersCleared => translate(locale, Key::OsdShadersCleared).to_string(),
        ShaderPresetNameEmpty => translate(locale, Key::OsdShaderPresetNameEmpty).to_string(),
        NoActiveShadersToSave => translate(locale, Key::OsdNoActiveShadersToSave).to_string(),
        ShaderPresetSaved(name) => locale.fmt(Key::OsdShaderPresetSaved, &[name]),
        ShaderPresetNotFound(name) => locale.fmt(Key::OsdShaderPresetNotFound, &[name]),
        ShaderPresetApplied { name, count } => {
            locale.fmt(Key::OsdShaderPresetApplied, &[name, &count.to_string()])
        }
        ShaderPresetDeleted(name) => locale.fmt(Key::OsdShaderPresetDeleted, &[name]),
        VideoTransformUpdated => translate(locale, Key::OsdVideoTransformUpdated).to_string(),
        VideoRotation(rotation) => {
            locale.fmt(Key::OsdVideoRotation, &[&rotation.degrees().to_string()])
        }
        FlipHorizontal(enabled) => {
            locale.fmt(Key::OsdFlipHorizontal, &[on_off_state(locale, *enabled)])
        }
        FlipVertical(enabled) => {
            locale.fmt(Key::OsdFlipVertical, &[on_off_state(locale, *enabled)])
        }
        AspectRatio(aspect) => {
            locale.fmt(Key::OsdAspectRatio, &[aspect_ratio_label(locale, *aspect)])
        }
        VideoTransformReset => translate(locale, Key::OsdVideoTransformReset).to_string(),
        Zoom(percent) => locale.fmt(Key::OsdZoom, &[&format!("{percent:.0}")]),
        Pan { x, y } => locale.fmt(Key::OsdPan, &[&format!("{x:+.0}"), &format!("{y:+.0}")]),
        PanCentered => translate(locale, Key::OsdPanCentered).to_string(),
        Deinterlace(mode) => locale.fmt(Key::OsdDeinterlace, &[deinterlace_label(locale, *mode)]),
        ToneMapping(mode) => locale.fmt(Key::OsdToneMapping, &[tone_mapping_label(locale, *mode)]),
        ColorAdjustmentsUpdated => translate(locale, Key::OsdColorAdjustmentsUpdated).to_string(),
        Brightness(value) => locale.fmt(Key::OsdBrightness, &[&format!("{value:+.0}")]),
        Contrast(value) => locale.fmt(Key::OsdContrast, &[&format!("{value:+.0}")]),
        Saturation(value) => locale.fmt(Key::OsdSaturation, &[&format!("{value:+.0}")]),
        Gamma(value) => locale.fmt(Key::OsdGamma, &[&format!("{value:+.0}")]),
        Hue(value) => locale.fmt(Key::OsdHue, &[&format!("{value:+.0}")]),
        ColorAdjustmentsReset => translate(locale, Key::OsdColorAdjustmentsReset).to_string(),
        VideoCrop(mode) => locale.fmt(Key::OsdVideoCrop, &[video_crop_label(locale, *mode)]),
        SeekThumbnails(enabled) => {
            locale.fmt(Key::OsdSeekThumbnails, &[on_off_state(locale, *enabled)])
        }
        AudioDelay(delay) => locale.fmt(Key::OsdAudioDelay, &[&format!("{delay:+.2}")]),
        EqualizerOff => translate(locale, Key::OsdEqualizerOff).to_string(),
        Equalizer(preset) => locale.fmt(Key::OsdEqualizer, &[eq_preset_label(locale, *preset)]),
        AudioDevice(label) => locale.fmt(Key::OsdAudioDevice, &[label]),
        LoudnessNormalization(mode) => locale.fmt(
            Key::OsdLoudnessNormalization,
            &[audio_norm_label(locale, *mode)],
        ),
        ReplayGain { mode, preamp_db } => locale.fmt(
            Key::OsdReplayGain,
            &[replaygain_label(locale, *mode), &format!("{preamp_db:+.1}")],
        ),
        GaplessAudio(mode) => locale.fmt(Key::OsdGaplessAudio, &[gapless_label(locale, *mode)]),
        ChannelMix(mix) => locale.fmt(Key::OsdChannelMix, &[channel_mix_label(locale, *mix)]),
        AudioCrossfade(secs) => locale.fmt(Key::OsdAudioCrossfade, &[&format!("{secs:.1}")]),
        EqPresetSaved(name) => locale.fmt(Key::EqPresetSaved, &[name]),
        EqPresetNotFound(name) => locale.fmt(Key::OsdEqPresetNotFound, &[name]),
        EqPresetDeleted(name) => locale.fmt(Key::EqPresetDeleted, &[name]),
        ScreenshotSaved(path) => locale.fmt(Key::OsdScreenshotSaved, &[path]),
        ScreenshotFailed(message) => locale.fmt(Key::OsdScreenshotFailed, &[message]),
        FrameStepForward => translate(locale, Key::OsdFrameStepForward).to_string(),
        FrameStepBackward => translate(locale, Key::OsdFrameStepBackward).to_string(),
        AbLoopCleared => translate(locale, Key::OsdAbLoopCleared).to_string(),
        AbLoopA(time) => locale.fmt(Key::OsdAbLoopA, &[time]),
        AbLoopB(time) => locale.fmt(Key::OsdAbLoopB, &[time]),
        AbLoopRange { start, end } => locale.fmt(Key::OsdAbLoopRange, &[start, end]),
        BookmarkNotFound => translate(locale, Key::OsdBookmarkNotFound).to_string(),
        BookmarkAdded { label, time } => {
            let entry = bookmark_entry(locale, label, time);
            locale.fmt(Key::OsdBookmarkAdded, &[&entry])
        }
        BookmarkJumped { label, time } => {
            let entry = bookmark_entry(locale, label, time);
            locale.fmt(Key::OsdBookmarkJumped, &[&entry])
        }
        BookmarkLabelEmpty => translate(locale, Key::BookmarkLabelEmpty).to_string(),
        BookmarkRenamed => translate(locale, Key::OsdBookmarkRenamed).to_string(),
        BookmarkUpdated => translate(locale, Key::OsdBookmarkUpdated).to_string(),
        BookmarkNoteUpdated => translate(locale, Key::OsdBookmarkNoteUpdated).to_string(),
        BookmarkDeleted => translate(locale, Key::OsdBookmarkDeleted).to_string(),
        BookmarkAddFailed(error) => locale.fmt(Key::OsdBookmarkAddFailed, &[error]),
        BookmarkRenameFailed(error) => locale.fmt(Key::OsdBookmarkRenameFailed, &[error]),
        BookmarkUpdateFailed(error) => locale.fmt(Key::OsdBookmarkUpdateFailed, &[error]),
        BookmarkNoteUpdateFailed(error) => locale.fmt(Key::OsdBookmarkNoteUpdateFailed, &[error]),
        BookmarkDeleteFailed(error) => locale.fmt(Key::OsdBookmarkDeleteFailed, &[error]),
        BookmarkNotSegment => translate(locale, Key::OsdBookmarkNotSegment).to_string(),
        NoAbLoopOrSubtitleCue => translate(locale, Key::OsdNoAbLoopOrSubtitleCue).to_string(),
        SegmentBookmarkAdded { label, start, end } => {
            locale.fmt(Key::OsdSegmentBookmarkAdded, &[label, start, end])
        }
        SegmentBookmarkAddFailed(error) => locale.fmt(Key::OsdSegmentBookmarkAddFailed, &[error]),
        SleepTimerOff => translate(locale, Key::OsdSleepTimerOff).to_string(),
        SleepTimerEndOfFile => translate(locale, Key::OsdSleepTimerEndOfFile).to_string(),
        SleepTimerSet(time) => locale.fmt(Key::OsdSleepTimerSet, &[time]),
        SleepTimerCancelled => translate(locale, Key::OsdSleepTimerCancelled).to_string(),
        SleepTimerPausedAtEof => translate(locale, Key::OsdSleepTimerPausedAtEof).to_string(),
        SleepTimerQuittingAtEof => translate(locale, Key::OsdSleepTimerQuittingAtEof).to_string(),
        SleepTimerSuspendAtEof => translate(locale, Key::OsdSleepTimerSuspendAtEof).to_string(),
        SleepTimerLockAtEof => translate(locale, Key::OsdSleepTimerLockAtEof).to_string(),
        SleepTimerFinishedPaused => translate(locale, Key::OsdSleepTimerFinishedPaused).to_string(),
        SleepTimerFinishedQuitting => {
            translate(locale, Key::OsdSleepTimerFinishedQuitting).to_string()
        }
        SleepTimerFinishedSuspending => {
            translate(locale, Key::OsdSleepTimerFinishedSuspending).to_string()
        }
        SleepTimerFinishedLocking => {
            translate(locale, Key::OsdSleepTimerFinishedLocking).to_string()
        }
        QueueSorted(sort_by) => {
            locale.fmt(Key::OsdQueueSorted, &[queue_sort_label(locale, *sort_by)])
        }
        QueueReversed => translate(locale, Key::OsdQueueReversed).to_string(),
        NoQueueDuplicates => translate(locale, Key::OsdNoQueueDuplicates).to_string(),
        QueueDuplicatesRemoved(count) if *count == 1 => {
            translate(locale, Key::OsdQueueDuplicatesRemovedOne).to_string()
        }
        QueueDuplicatesRemoved(count) => {
            locale.fmt(Key::OsdQueueDuplicatesRemovedMany, &[&count.to_string()])
        }
        FavoriteAdded => translate(locale, Key::OsdFavoriteAdded).to_string(),
        FavoriteRemoved => translate(locale, Key::OsdFavoriteRemoved).to_string(),
        FavoriteUpdateFailed(error) => locale.fmt(Key::OsdFavoriteUpdateFailed, &[error]),
        LibraryFolderAdded => translate(locale, Key::OsdLibraryFolderAdded).to_string(),
        LibraryFolderRemoved => translate(locale, Key::OsdLibraryFolderRemoved).to_string(),
        LibraryFolderAddFailed(error) => locale.fmt(Key::OsdLibraryFolderAddFailed, &[error]),
        LibraryFolderRemoveFailed(error) => locale.fmt(Key::OsdLibraryFolderRemoveFailed, &[error]),
        LibraryScanComplete(count) => {
            locale.fmt(Key::OsdLibraryScanComplete, &[&count.to_string()])
        }
        LibraryScanFailed(error) => locale.fmt(Key::OsdLibraryScanFailed, &[error]),
        NotAFolder(path) => locale.fmt(Key::OsdNotAFolder, &[path]),
        InvalidPlaylistName => translate(locale, Key::OsdInvalidPlaylistName).to_string(),
        PlaylistAlreadyExists(name) => locale.fmt(Key::OsdPlaylistAlreadyExists, &[name]),
        PlaylistCreateFailed(error) => locale.fmt(Key::OsdPlaylistCreateFailed, &[error]),
        PlaylistCreated(name) => locale.fmt(Key::OsdPlaylistCreated, &[name]),
        PlaylistSaveFailed(error) => locale.fmt(Key::OsdPlaylistSaveFailed, &[error]),
        PlaylistSaved(name) => locale.fmt(Key::OsdPlaylistSaved, &[name]),
        NothingPlaying => translate(locale, Key::OsdNothingPlaying).to_string(),
        PlaylistItemAdded => translate(locale, Key::OsdPlaylistItemAdded).to_string(),
        PlaylistUpdateFailed(error) => locale.fmt(Key::OsdPlaylistUpdateFailed, &[error]),
        PlaylistEmpty => translate(locale, Key::OsdPlaylistEmpty).to_string(),
        SmartPlaylistEmpty => translate(locale, Key::OsdSmartPlaylistEmpty).to_string(),
        SmartPlaylistNameEmpty => translate(locale, Key::OsdSmartPlaylistNameEmpty).to_string(),
        SmartPlaylistAlreadyExists(name) => locale.fmt(Key::OsdSmartPlaylistAlreadyExists, &[name]),
        SmartPlaylistInvalidLimit => {
            translate(locale, Key::OsdSmartPlaylistInvalidLimit).to_string()
        }
        SmartPlaylistInvalidDurationRange => {
            translate(locale, Key::OsdSmartPlaylistInvalidDurationRange).to_string()
        }
        SmartPlaylistInvalidAddedWithin => {
            translate(locale, Key::OsdSmartPlaylistInvalidAddedWithin).to_string()
        }
        SmartPlaylistCreated(name) => locale.fmt(Key::OsdSmartPlaylistCreated, &[name]),
        SmartPlaylistUpdated(name) => locale.fmt(Key::OsdSmartPlaylistUpdated, &[name]),
        SmartPlaylistCreateFailed(error) => locale.fmt(Key::OsdSmartPlaylistCreateFailed, &[error]),
        SmartPlaylistUpdateFailed(error) => locale.fmt(Key::OsdSmartPlaylistUpdateFailed, &[error]),
        SmartPlaylistDeleted => translate(locale, Key::OsdSmartPlaylistDeleted).to_string(),
        SmartPlaylistNotFound => translate(locale, Key::OsdSmartPlaylistNotFound).to_string(),
        SmartPlaylistDeleteFailed(error) => locale.fmt(Key::OsdSmartPlaylistDeleteFailed, &[error]),
        PlaylistItemNotFound => translate(locale, Key::OsdPlaylistItemNotFound).to_string(),
        PlaylistLoaded => translate(locale, Key::OsdPlaylistLoaded).to_string(),
        PlaylistRenamed(name) => locale.fmt(Key::OsdPlaylistRenamed, &[name]),
        PlaylistNameUnavailable => translate(locale, Key::OsdPlaylistNameUnavailable).to_string(),
        PlaylistRenameFailed(error) => locale.fmt(Key::OsdPlaylistRenameFailed, &[error]),
        PlaylistDeleted => translate(locale, Key::OsdPlaylistDeleted).to_string(),
        PlaylistNotFound => translate(locale, Key::OsdPlaylistNotFound).to_string(),
        PlaylistDeleteFailed(error) => locale.fmt(Key::OsdPlaylistDeleteFailed, &[error]),
        PlaylistItemRemoved => translate(locale, Key::OsdPlaylistItemRemoved).to_string(),
        UrlEmpty => translate(locale, Key::OsdUrlEmpty).to_string(),
        InvalidUrl(url) => locale.fmt(Key::OsdInvalidUrl, &[url]),
        PlaylistReadFailed { path, error } => {
            locale.fmt(Key::OsdPlaylistReadFailed, &[path, error])
        }
        PlaylistNoEntries(path) => locale.fmt(Key::OsdPlaylistNoEntries, &[path]),
        PlaylistImported(count) if *count == 1 => {
            translate(locale, Key::OsdPlaylistImportedOne).to_string()
        }
        PlaylistImported(count) => locale.fmt(Key::OsdPlaylistImportedMany, &[&count.to_string()]),
        SettingsSaved => translate(locale, Key::OsdSettingsSaved).to_string(),
        NetworkSettingsSaved => translate(locale, Key::OsdNetworkSettingsSaved).to_string(),
        AppearanceSettingsSaved => translate(locale, Key::OsdAppearanceSettingsSaved).to_string(),
        ExportSettingsSaved => translate(locale, Key::OsdExportSettingsSaved).to_string(),
        WatchStatsReset => translate(locale, Key::OsdWatchStatsReset).to_string(),
        WatchStatsResetFailed(error) => locale.fmt(Key::OsdWatchStatsResetFailed, &[error]),
        Danmaku(enabled) => locale.fmt(Key::OsdDanmaku, &[on_off_state(locale, *enabled)]),
        ContactSheetGrid(grid) => locale.fmt(Key::OsdContactSheetGrid, &[grid.label()]),
        ProfileApplied(name) => {
            let label = profile_name_label(locale, name);
            locale.fmt(Key::ProfileApplied, &[&label])
        }
        ProfileCleared => translate(locale, Key::ProfileCleared).to_string(),
        ProfileNotFound(name) => locale.fmt(Key::ProfileNotFound, &[name]),
        ProfileNameEmpty => translate(locale, Key::ProfileNameEmpty).to_string(),
        ProfileSaved(name) => locale.fmt(Key::ProfileSaved, &[name]),
        ProfileSaveFailed(error) => locale.fmt(Key::ProfileSaveFailed, &[error]),
        ProfileAuto(name) => {
            let label = profile_name_label(locale, name);
            locale.fmt(Key::ProfileBadge, &[&label])
        }
        NoPlaybackProfiles => translate(locale, Key::ProfilesNone).to_string(),
        FileNotFound(path) => locale.fmt(Key::OsdFileNotFound, &[path]),
        NotAMediaFile(path) => locale.fmt(Key::OsdNotAMediaFile, &[path]),
        UnsupportedMediaFile(path) => locale.fmt(Key::OsdUnsupportedMediaFile, &[path]),
        NoPlayableMedia => translate(locale, Key::OsdNoPlayableMedia).to_string(),
        NoMediaLoaded => translate(locale, Key::OsdNoMediaLoaded).to_string(),
        NoVideoLoaded => translate(locale, Key::OsdNoVideoLoaded).to_string(),
        Custom(text) => text.clone(),
    }
}

/// Localized labels for the system tray menu, dynamic actions and tooltip.
pub fn tray_labels(locale: Locale) -> lumina_platform::TrayLabels {
    lumina_platform::TrayLabels {
        show: translate(locale, Key::TrayShow).to_string(),
        hide: translate(locale, Key::TrayHide).to_string(),
        play: translate(locale, Key::Play).to_string(),
        pause: translate(locale, Key::Pause).to_string(),
        next: translate(locale, Key::Next).to_string(),
        previous: translate(locale, Key::Previous).to_string(),
        quit: translate(locale, Key::ActionQuit).to_string(),
        tooltip_title: translate(locale, Key::AppName).to_string(),
        tooltip_description: translate(locale, Key::TrayTooltipDescription).to_string(),
    }
}

/// Localized titles and filters for native file dialogs.
pub fn dialog_labels(locale: Locale) -> lumina_platform::dialog::DialogLabels {
    lumina_platform::dialog::DialogLabels {
        open_media: translate(locale, Key::DialogOpenMediaTitle).to_string(),
        open_folder: translate(locale, Key::DialogOpenFolderTitle).to_string(),
        choose_folder: translate(locale, Key::DialogChooseFolderTitle).to_string(),
        load_external_subtitle: translate(locale, Key::DialogLoadSubtitleTitle).to_string(),
        load_lyrics: translate(locale, Key::DialogLoadLyricsTitle).to_string(),
        load_danmaku: translate(locale, Key::DialogLoadDanmakuTitle).to_string(),
        import_playlist: translate(locale, Key::DialogImportPlaylistTitle).to_string(),
        export_playlist: translate(locale, Key::DialogExportPlaylistTitle).to_string(),
        import_shaders: translate(locale, Key::DialogImportShadersTitle).to_string(),
        choose_cover_art: translate(locale, Key::DialogChooseCoverTitle).to_string(),
        media_files_filter: translate(locale, Key::DialogMediaFilesFilter).to_string(),
        all_files_filter: translate(locale, Key::DialogAllFilesFilter).to_string(),
        subtitle_files_filter: translate(locale, Key::DialogSubtitleFilesFilter).to_string(),
        lyrics_files_filter: translate(locale, Key::DialogLyricsFilesFilter).to_string(),
        danmaku_files_filter: translate(locale, Key::DialogDanmakuFilesFilter).to_string(),
        playlist_files_filter: translate(locale, Key::DialogPlaylistFilesFilter).to_string(),
        m3u_playlist_filter: translate(locale, Key::DialogM3uPlaylistFilter).to_string(),
        glsl_shaders_filter: translate(locale, Key::DialogGlslShadersFilter).to_string(),
        images_filter: translate(locale, Key::DialogImagesFilter).to_string(),
        export_bookmarks: translate(locale, Key::ExportBookmarks).to_string(),
        bookmark_export_tsv_filter: translate(locale, Key::DialogBookmarkTsvFilter).to_string(),
        bookmark_export_csv_filter: translate(locale, Key::DialogBookmarkCsvFilter).to_string(),
        bookmark_export_markdown_filter: translate(locale, Key::DialogBookmarkMarkdownFilter)
            .to_string(),
    }
}

/// Localized fallback body for desktop track notifications.
pub fn notification_now_playing(locale: Locale) -> &'static str {
    translate(locale, Key::NotificationNowPlaying)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_non_empty_translations_in_both_locales() {
        assert!(!Key::ALL.is_empty());
        for locale in Locale::ALL {
            for key in Key::ALL {
                let text = translate(locale, *key);
                assert!(!text.trim().is_empty(), "{locale:?} {key:?} is empty");
            }
        }
    }

    #[test]
    fn unsynced_lyrics_lifecycle_keys_are_localized() {
        for key in [
            Key::LyricsUnsynced,
            Key::SavePlainLyrics,
            Key::ClearPlainLyrics,
            Key::LyricsPlainSaved,
            Key::LyricsPlainSaveFailed,
            Key::LyricsPlainSaveSynced,
            Key::LyricsPlainCleared,
            Key::LyricsPlainClearFailed,
            Key::LyricsPlainNotCached,
        ] {
            let en = translate(Locale::En, key);
            let zh = translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty(), "{key:?} English is empty");
            assert!(!zh.trim().is_empty(), "{key:?} Chinese is empty");
            assert_ne!(en, zh, "{key:?} should be localized");
        }
        assert_eq!(translate(Locale::En, Key::LyricsUnsynced), "Unsynced");
        assert_eq!(translate(Locale::ZhCn, Key::LyricsUnsynced), "未同步");
    }

    #[test]
    fn secret_storage_note_and_subtitle_key_hints_are_localized() {
        for key in [
            Key::SettingsSecretStorageNote,
            Key::SettingsOpenSubtitlesHint,
        ] {
            let en = translate(Locale::En, key);
            let zh = translate(Locale::ZhCn, key);
            assert!(en.contains("config.toml"), "{key:?}: {en}");
            assert!(zh.contains("config.toml"), "{key:?}: {zh}");
            assert_ne!(en, zh, "{key:?} should be localized");
        }
        let en = translate(Locale::En, Key::SettingsSecretStorageNote);
        assert!(en.contains("plain text"), "{en}");
        assert!(en.contains("0600"), "{en}");
        assert!(en.contains("yt-dlp"), "{en}");
        assert!(en.contains("config file"), "{en}");
        assert!(
            !en.contains("argv"),
            "the note should describe the private config file, not argv"
        );
        let zh = translate(Locale::ZhCn, Key::SettingsSecretStorageNote);
        assert!(zh.contains("明文"), "{zh}");
        assert!(zh.contains("0600"), "{zh}");
        assert!(zh.contains("yt-dlp"), "{zh}");
        assert!(zh.contains("配置文件"), "{zh}");
    }

    #[test]
    fn bilingual_export_subtitle_toggle_is_localized() {
        let en = translate(Locale::En, Key::ExportBurnSecondarySubtitleToggle);
        let zh = translate(Locale::ZhCn, Key::ExportBurnSecondarySubtitleToggle);
        assert!(en.contains("secondary") && en.contains("bilingual"), "{en}");
        assert!(zh.contains("次字幕") && zh.contains("双语"), "{zh}");
        assert_ne!(en, zh);
    }

    #[test]
    fn bookmark_export_copy_and_labels_are_localized() {
        for key in [
            Key::ExportBookmarks,
            Key::ExportBookmarksAnki,
            Key::ExportBookmarksCsv,
            Key::ExportBookmarksMarkdown,
            Key::BookmarkExported,
            Key::NoBookmarksToExport,
        ] {
            let en = translate(Locale::En, key);
            let zh = translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{key:?} should be localized");
        }
        for format in BookmarkExportFormat::ALL {
            let en = bookmark_export_label(Locale::En, format);
            let zh = bookmark_export_label(Locale::ZhCn, format);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh);
        }
    }

    #[test]
    fn bookmark_edit_modal_and_note_osd_are_localized() {
        for key in [
            Key::BookmarkRenameTitle,
            Key::BookmarkRenameSubtitle,
            Key::BookmarkLabelHint,
            Key::BookmarkLabelPlaceholder,
            Key::BookmarkLabelEmpty,
            Key::BookmarkNoteHint,
            Key::BookmarkNotePlaceholder,
        ] {
            let en = translate(Locale::En, key);
            let zh = translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty(), "{key:?} English is empty");
            assert!(!zh.trim().is_empty(), "{key:?} Chinese is empty");
            assert_ne!(en, zh, "{key:?} should be localized");
        }
        for message in [
            OsdMessage::BookmarkUpdated,
            OsdMessage::BookmarkNoteUpdated,
            OsdMessage::BookmarkUpdateFailed("locked".into()),
            OsdMessage::BookmarkNoteUpdateFailed("locked".into()),
        ] {
            let en = format_osd(Locale::En, &message);
            let zh = format_osd(Locale::ZhCn, &message);
            assert!(!en.trim().is_empty(), "{message:?} English is empty");
            assert!(!zh.trim().is_empty(), "{message:?} Chinese is empty");
            assert_ne!(en, zh, "{message:?} should be localized");
        }
    }

    #[test]
    fn stream_quality_and_smart_playlist_osd_are_localized() {
        let en_quality = format_osd(
            Locale::En,
            &OsdMessage::StreamQuality(StreamQuality::Max1080p),
        );
        let zh_quality = format_osd(
            Locale::ZhCn,
            &OsdMessage::StreamQuality(StreamQuality::Max1080p),
        );
        assert!(en_quality.contains("Stream quality"), "{en_quality}");
        assert!(en_quality.contains("1080p"), "{en_quality}");
        assert!(zh_quality.contains("串流画质"), "{zh_quality}");
        assert_ne!(en_quality, zh_quality);

        assert_eq!(
            format_osd(Locale::En, &OsdMessage::SmartPlaylistEmpty),
            "Smart playlist is empty"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::SmartPlaylistEmpty),
            "智能播放列表为空"
        );
    }

    #[test]
    fn custom_smart_playlist_labels_and_osd_are_localized() {
        for kind in SmartPlaylistMediaKind::ALL {
            let en = smart_playlist_media_label(Locale::En, kind);
            let zh = smart_playlist_media_label(Locale::ZhCn, kind);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{kind:?} media label should be localized");
        }
        for watched in SmartPlaylistWatched::ALL {
            let en = smart_playlist_watched_label(Locale::En, watched);
            let zh = smart_playlist_watched_label(Locale::ZhCn, watched);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{watched:?} watched label should be localized");
        }
        for resume in SmartPlaylistResume::ALL {
            let en = smart_playlist_resume_label(Locale::En, resume);
            let zh = smart_playlist_resume_label(Locale::ZhCn, resume);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{resume:?} resume label should be localized");
        }
        for sort in SmartPlaylistSort::ALL {
            let en = smart_playlist_sort_label(Locale::En, sort);
            let zh = smart_playlist_sort_label(Locale::ZhCn, sort);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{sort:?} sort label should be localized");
        }
        for scope in SmartPlaylistFolderScope::ALL {
            let en = smart_playlist_folder_scope_label(Locale::En, scope);
            let zh = smart_playlist_folder_scope_label(Locale::ZhCn, scope);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{scope:?} folder scope label should be localized");
        }
        for key in [
            Key::SmartPlaylistNew,
            Key::SmartPlaylistEditTitle,
            Key::SmartPlaylistCreateHint,
            Key::SmartPlaylistEditHint,
            Key::SmartPlaylistNamePlaceholder,
            Key::SmartPlaylistQueryLabel,
            Key::SmartPlaylistQueryPlaceholder,
            Key::SmartPlaylistMediaKindLabel,
            Key::SmartPlaylistWatchedLabel,
            Key::SmartPlaylistSortLabel,
            Key::SmartPlaylistLimitLabel,
            Key::SmartPlaylistMinPlayCountLabel,
            Key::SmartPlaylistMinPlayCountPlaceholder,
            Key::SmartPlaylistNameEmpty,
            Key::SmartPlaylistInvalidMinPlayCount,
            Key::SmartPlaylistTagLabel,
            Key::SmartPlaylistTagPlaceholder,
            Key::SmartPlaylistExcludedTagsLabel,
            Key::SmartPlaylistExcludedTagsPlaceholder,
            Key::SmartPlaylistTagMatchLabel,
            Key::SmartPlaylistTagMatchAll,
            Key::SmartPlaylistTagMatchAny,
            Key::SmartPlaylistFolderScopeLabel,
            Key::SmartPlaylistFolderScopeHint,
            Key::SmartPlaylistFolderAny,
            Key::SmartPlaylistFolderAll,
            Key::SmartPlaylistFoldersClear,
            Key::SmartPlaylistFolderMissingHint,
            Key::SmartPlaylistResumeLabel,
            Key::SmartPlaylistMinDurationLabel,
            Key::SmartPlaylistMaxDurationLabel,
            Key::SmartPlaylistDurationPlaceholder,
            Key::SmartPlaylistAddedWithinLabel,
            Key::SmartPlaylistAddedWithinPlaceholder,
            Key::SmartPlaylistPreview,
            Key::SmartPlaylistPreviewCount,
            Key::SmartPlaylistPreviewList,
            Key::SmartPlaylistPreviewMore,
            Key::SmartPlaylistInvalidMinDuration,
            Key::SmartPlaylistInvalidMaxDuration,
            Key::SmartPlaylistInvalidDurationRange,
            Key::SmartPlaylistInvalidAddedWithin,
            Key::SmartPlaylistCopyName,
            Key::SmartPlaylistCopyNameNumbered,
        ] {
            let en = translate(Locale::En, key);
            let zh = translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty(), "{key:?}");
            assert!(!zh.trim().is_empty(), "{key:?}");
            assert_ne!(en, zh, "{key:?} should be localized");
        }
        for message in [
            OsdMessage::SmartPlaylistNameEmpty,
            OsdMessage::SmartPlaylistAlreadyExists("Road".into()),
            OsdMessage::SmartPlaylistInvalidLimit,
            OsdMessage::SmartPlaylistInvalidDurationRange,
            OsdMessage::SmartPlaylistInvalidAddedWithin,
            OsdMessage::SmartPlaylistCreated("Road".into()),
            OsdMessage::SmartPlaylistUpdated("Road".into()),
            OsdMessage::SmartPlaylistCreateFailed("boom".into()),
            OsdMessage::SmartPlaylistUpdateFailed("boom".into()),
            OsdMessage::SmartPlaylistDeleted,
            OsdMessage::SmartPlaylistNotFound,
            OsdMessage::SmartPlaylistDeleteFailed("boom".into()),
        ] {
            let en = format_osd(Locale::En, &message);
            let zh = format_osd(Locale::ZhCn, &message);
            assert!(!en.trim().is_empty(), "{message:?}");
            assert!(!zh.trim().is_empty(), "{message:?}");
            assert_ne!(en, zh, "{message:?} should be localized");
            assert!(!en.contains('{') && !zh.contains('{'), "{en} / {zh}");
        }
    }

    #[test]
    fn track_and_chapter_fallbacks_are_localized() {
        let plain = TrackInfo {
            id: 2,
            track_type: lumina_core::TrackType::Audio,
            title: None,
            lang: None,
            codec: None,
            selected: false,
            external: true,
            external_filename: None,
            default: false,
        };
        assert_eq!(track_label(Locale::En, &plain), "Track 2 (external)");
        assert_eq!(track_label(Locale::ZhCn, &plain), "曲目 2（外部）");

        let titled = TrackInfo {
            id: 1,
            title: Some("English".into()),
            lang: Some("eng".into()),
            external: true,
            ..plain.clone()
        };
        assert_eq!(track_label(Locale::En, &titled), "English · eng (external)");
        assert_eq!(track_label(Locale::ZhCn, &titled), "English · eng（外部）");

        let untitled = ChapterInfo {
            index: 0,
            title: "   ".into(),
            start_secs: 0.0,
        };
        assert_eq!(chapter_label(Locale::En, &untitled), "Chapter 1");
        assert_eq!(chapter_label(Locale::ZhCn, &untitled), "章节 1");
        let named = ChapterInfo {
            index: 1,
            title: "  Intro  ".into(),
            start_secs: 10.0,
        };
        assert_eq!(chapter_label(Locale::ZhCn, &named), "Intro");

        let fallback = TrackLabel {
            parts: Vec::new(),
            id: 2,
            external: true,
        };
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::AudioTrack(Some(fallback))),
            "音轨：曲目 2（外部）"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::AudioTrack(None)),
            "Audio: Off"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::AudioTrack(None)),
            "音轨：关闭"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::Chapter {
                    number: 1,
                    label: String::new(),
                    time: "0:10".into(),
                }
            ),
            "章节 1（0:10）"
        );
    }

    #[test]
    fn settings_placeholders_and_engine_restart_hint_are_localized() {
        for key in [
            Key::SettingsSubtitleFontPlaceholder,
            Key::SettingsChapterIntroPatternsPlaceholder,
            Key::SettingsChapterOutroPatternsPlaceholder,
            Key::SettingsPreferredAudioPlaceholder,
            Key::SettingsPreferredSubtitlePlaceholder,
            Key::SettingsHeadersPlaceholder,
        ] {
            for locale in Locale::ALL {
                assert!(
                    !translate(locale, key).trim().is_empty(),
                    "{locale:?} {key:?} is empty"
                );
            }
        }
        assert_eq!(
            translate(Locale::En, Key::SettingsSubtitleFontPlaceholder),
            "Noto Sans CJK SC"
        );
        assert!(
            translate(Locale::ZhCn, Key::SettingsChapterIntroPatternsPlaceholder)
                .starts_with("片头")
        );
        assert_eq!(
            translate(Locale::En, Key::SettingsPreferredAudioPlaceholder),
            "ja,zh,en"
        );
        assert_eq!(
            translate(Locale::ZhCn, Key::SettingsPreferredSubtitlePlaceholder),
            "zh,chs,chi,sc,en"
        );

        let en_hint = translate(Locale::En, Key::SettingsExtraMpvOptionsRestartHint);
        let zh_hint = translate(Locale::ZhCn, Key::SettingsExtraMpvOptionsRestartHint);
        assert!(en_hint.contains("Lumina Player"), "{en_hint}");
        assert!(en_hint.contains("playback engine"), "{en_hint}");
        assert!(!en_hint.contains("restarting playback"), "{en_hint}");
        assert!(zh_hint.contains("Lumina Player"), "{zh_hint}");
        assert!(zh_hint.contains("播放引擎"), "{zh_hint}");
        assert!(!zh_hint.contains("重新启动播放"), "{zh_hint}");
    }

    #[test]
    fn locale_language_resolution_and_formatting() {
        assert_eq!(
            Language::resolve_from_env(Some("zh_CN.UTF-8"), None, None),
            Language::ZhCn
        );
        assert_eq!(Locale::from(Language::ZhCn), Locale::ZhCn);
        assert_eq!(Locale::from(Language::En), Locale::En);
        assert_eq!(
            Locale::ZhCn.fmt(Key::LoadingMedia, &["视频"]),
            "正在加载 视频…"
        );
        assert_eq!(
            Locale::En.fmt(Key::LoadingMedia, &["video"]),
            "Loading video…"
        );
        for action in [
            "play_pause",
            "toggle_mini_player",
            "global_search",
            "toggle_favorite",
            "zoom_in",
            "zoom_out",
            "zoom_reset",
            "cycle_deinterlace",
            "subtitle_scale_up",
            "subtitle_scale_down",
            "toggle_sleep_timer",
            "toggle_sub_visibility",
            "sub_seek_prev",
            "sub_seek_next",
            "toggle_deband",
            "open_media_info",
            "skip_chapter",
            "lyrics_offset_down",
            "lyrics_offset_up",
            "toggle_sentence_repeat",
            "cycle_video_crop",
            "toggle_danmaku",
            // --- Profiles & Workflow ---
            "cycle_profile",
            "open_command_palette",
        ] {
            assert!(shortcut_label(Locale::En, action).is_some());
            assert!(shortcut_label(Locale::ZhCn, action).is_some());
        }
        assert!(shortcut_label(Locale::En, "missing").is_none());
        assert_eq!(crate::modals::ACTION_LABELS.len(), 64);
        for (action, _) in crate::modals::ACTION_LABELS {
            for locale in Locale::ALL {
                let label = shortcut_label(locale, action)
                    .unwrap_or_else(|| panic!("missing shortcut label for {action}"));
                assert!(!label.trim().is_empty());
            }
        }
    }

    #[test]
    fn platform_labels_localize_tray_dialogs_and_notifications() {
        let en_tray = tray_labels(Locale::En);
        let zh_tray = tray_labels(Locale::ZhCn);
        assert_eq!(en_tray.show, "Show");
        assert_eq!(en_tray.hide, "Hide");
        assert_eq!(en_tray.play, "Play");
        assert_eq!(en_tray.pause, "Pause");
        assert_eq!(en_tray.quit, "Quit");
        assert_eq!(zh_tray.show, "显示");
        assert_eq!(zh_tray.hide, "隐藏");
        assert_eq!(zh_tray.play, "播放");
        assert_eq!(zh_tray.pause, "暂停");
        assert_eq!(zh_tray.quit, "退出");
        for labels in [&en_tray, &zh_tray] {
            for value in [
                &labels.show,
                &labels.hide,
                &labels.play,
                &labels.pause,
                &labels.next,
                &labels.previous,
                &labels.quit,
                &labels.tooltip_title,
                &labels.tooltip_description,
            ] {
                assert!(!value.trim().is_empty());
            }
        }
        let en_dialog = dialog_labels(Locale::En);
        let zh_dialog = dialog_labels(Locale::ZhCn);
        assert_eq!(en_dialog.open_media, "Open Media");
        assert_eq!(zh_dialog.open_media, "打开媒体");
        assert_eq!(en_dialog.choose_cover_art, "Choose Cover Art");
        assert_eq!(en_dialog.export_bookmarks, "Export Bookmarks");
        assert_eq!(zh_dialog.export_bookmarks, "导出书签");
        assert_ne!(
            en_dialog.bookmark_export_tsv_filter,
            zh_dialog.bookmark_export_tsv_filter
        );
        assert_ne!(
            en_dialog.bookmark_export_csv_filter,
            zh_dialog.bookmark_export_csv_filter
        );
        assert_ne!(
            en_dialog.bookmark_export_markdown_filter,
            zh_dialog.bookmark_export_markdown_filter
        );
        assert_eq!(zh_dialog.glsl_shaders_filter, "GLSL 着色器");
        assert_ne!(en_dialog.all_files_filter, zh_dialog.all_files_filter);
        assert_eq!(notification_now_playing(Locale::En), "Now playing");
        assert_eq!(notification_now_playing(Locale::ZhCn), "正在播放");
    }

    // --- Profiles & Workflow ---
    #[test]
    fn profiles_workflow_keys_have_english_and_chinese_copy() {
        for key in [
            Key::Profiles,
            Key::CommandPaletteTitle,
            Key::CommandPalettePlaceholder,
            Key::WelcomeContinueWatching,
            Key::SleepTimerSuspend,
            Key::SleepTimerLockScreen,
            Key::ActionCycleProfile,
            Key::ActionOpenCommandPalette,
        ] {
            let en = translate(Locale::En, key);
            let zh = translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{key:?} should be localized");
        }
        assert_eq!(
            shortcut_label(Locale::En, "cycle_profile"),
            Some("Cycle Playback Profile")
        );
        assert_eq!(
            shortcut_label(Locale::ZhCn, "open_command_palette"),
            Some("命令面板")
        );
    }

    #[test]
    fn profile_override_and_management_labels_are_localized() {
        for key in [
            Key::ProfileOverrides,
            Key::ProfileOverridesHint,
            Key::ProfileInherit,
            Key::ProfileOverride,
            Key::ProfileSpeed,
            Key::ProfileSpeedPlaceholder,
            Key::ProfileSpeedInvalid,
            Key::ProfileSubtitleScale,
            Key::ProfileSubtitleScalePlaceholder,
            Key::ProfileSubtitleScaleInvalid,
            Key::ProfileShaders,
            Key::ProfileShadersPlaceholder,
            Key::ProfilePreferredAudioLangs,
            Key::ProfilePreferredSubtitleLangs,
            Key::ProfilePreferredLangsPlaceholder,
            Key::ProfileMoveUp,
            Key::ProfileMoveDown,
            Key::ProfileDuplicate,
            Key::ProfileDuplicated,
            Key::ProfileOrderUpdated,
            Key::ProfileSaveFailed,
        ] {
            let en = translate(Locale::En, key);
            let zh = translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty(), "{key:?} English is empty");
            assert!(!zh.trim().is_empty(), "{key:?} Chinese is empty");
            assert_ne!(en, zh, "{key:?} should be localized");
        }
        assert_eq!(
            Locale::En.fmt(Key::ProfileDuplicated, &["Anime Copy"]),
            "Profile duplicated: Anime Copy"
        );
        assert_eq!(
            Locale::ZhCn.fmt(Key::ProfileDuplicated, &["Anime Copy"]),
            "已复制配置：Anime Copy"
        );
    }

    #[test]
    fn osd_messages_format_in_english_and_simplified_chinese() {
        let track = |parts: &[&str]| {
            Some(TrackLabel {
                parts: parts.iter().map(|part| (*part).to_string()).collect(),
                id: 1,
                external: false,
            })
        };
        let samples = vec![
            OsdMessage::Error("backend offline".into()),
            OsdMessage::ResumedAt("0:42".into()),
            OsdMessage::Seek("0:42".into()),
            OsdMessage::SeekRelative {
                delta_secs: -30,
                target: "1:00".into(),
            },
            OsdMessage::Volume(75.0),
            OsdMessage::Muted,
            OsdMessage::Unmuted,
            OsdMessage::Speed(1.25),
            OsdMessage::PlaybackMode(RepeatMode::RepeatAll),
            OsdMessage::HardwareDecoding(HwDecMode::VaApi),
            OsdMessage::Visualizer(lumina_core::VisualizerMode::SpectrumBars),
            OsdMessage::AudioTrack(track(&["English"])),
            OsdMessage::SubtitleTrack(track(&["Chinese"])),
            OsdMessage::SecondarySubtitleTrack(track(&["English"])),
            OsdMessage::SubtitleLoaded("movie.srt".into()),
            OsdMessage::SubtitleDelay(0.5),
            OsdMessage::SubtitleScale(125.0),
            OsdMessage::SubtitlePosition(90),
            OsdMessage::SubtitlesVisible(false),
            OsdMessage::SubtitleCue { previous: true },
            OsdMessage::PreferredLanguagesUpdated,
            OsdMessage::SubtitleEncoding("gb18030".into()),
            OsdMessage::SentenceRepeatRange {
                start: "0:01".into(),
                end: "0:02".into(),
            },
            OsdMessage::SubtitleDelaySavedToSrt(0.5),
            OsdMessage::SubtitleDelaySaveFailed("read-only".into()),
            OsdMessage::SubtitleDelaySavedToFile {
                delay: 0.5,
                format: lumina_core::SubtitleFormat::Vtt,
                cues: 3,
            },
            OsdMessage::SubtitleDelaySavedToFile {
                delay: -0.5,
                format: lumina_core::SubtitleFormat::Ass,
                cues: 1,
            },
            OsdMessage::NoSubtitleCuesFound,
            OsdMessage::UnsupportedSubtitleDelayFormat,
            OsdMessage::NoExternalSubtitleSelected,
            OsdMessage::SubtitleCacheWriteRefused,
            OsdMessage::OpenMediaBeforeSubtitles,
            OsdMessage::NoChapters,
            OsdMessage::Chapter {
                number: 2,
                label: "Intro".into(),
                time: "0:30".into(),
            },
            OsdMessage::NoSkippableChapter,
            OsdMessage::Deband(true),
            OsdMessage::Interpolation(false),
            OsdMessage::ShadersActive(2),
            OsdMessage::ShaderAdded {
                path: "film.glsl".into(),
                active: 1,
            },
            OsdMessage::ShaderPresetApplied {
                name: "Cinema".into(),
                count: 2,
            },
            OsdMessage::ShaderPresetNotFound("Missing".into()),
            OsdMessage::VideoRotation(lumina_core::VideoRotation::Deg90),
            OsdMessage::FlipHorizontal(true),
            OsdMessage::AspectRatio(AspectRatio::Auto),
            OsdMessage::Zoom(150.0),
            OsdMessage::Pan { x: 5.0, y: -2.0 },
            OsdMessage::Deinterlace(DeinterlaceMode::Auto),
            OsdMessage::ToneMapping(ToneMappingMode::Hable),
            OsdMessage::Brightness(12.0),
            OsdMessage::ColorAdjustmentsReset,
            OsdMessage::VideoCrop(VideoCropMode::AutoDetect),
            OsdMessage::SeekThumbnails(true),
            OsdMessage::AudioDelay(-0.25),
            OsdMessage::Equalizer(lumina_core::AudioEqPreset::Cinema),
            OsdMessage::EqualizerOff,
            OsdMessage::AudioDevice("HDMI".into()),
            OsdMessage::LoudnessNormalization(AudioNormalization::EbuR128),
            OsdMessage::ReplayGain {
                mode: lumina_core::ReplayGainMode::Track,
                preamp_db: -3.5,
            },
            OsdMessage::GaplessAudio(lumina_core::GaplessAudioMode::Weak),
            OsdMessage::ChannelMix(lumina_core::AudioChannelMix::StereoDownmix),
            OsdMessage::AudioCrossfade(1.5),
            OsdMessage::EqPresetSaved("Warm".into()),
            OsdMessage::EqPresetDeleted("Warm".into()),
            OsdMessage::ScreenshotSaved("/tmp/a.png".into()),
            OsdMessage::ScreenshotFailed("disk full".into()),
            OsdMessage::FrameStepForward,
            OsdMessage::AbLoopRange {
                start: "0:10".into(),
                end: "0:20".into(),
            },
            OsdMessage::BookmarkAdded {
                label: "Chorus".into(),
                time: "0:45".into(),
            },
            OsdMessage::BookmarkJumped {
                label: String::new(),
                time: "0:12".into(),
            },
            OsdMessage::BookmarkLabelEmpty,
            OsdMessage::BookmarkUpdated,
            OsdMessage::BookmarkNoteUpdated,
            OsdMessage::BookmarkUpdateFailed("missing".into()),
            OsdMessage::BookmarkNoteUpdateFailed("readonly".into()),
            OsdMessage::SegmentBookmarkAdded {
                label: "Lesson".into(),
                start: "0:10".into(),
                end: "0:20".into(),
            },
            OsdMessage::SleepTimerSet("5:00".into()),
            OsdMessage::SleepTimerPausedAtEof,
            OsdMessage::QueueSorted(QueueSortBy::DurationDesc),
            OsdMessage::QueueDuplicatesRemoved(2),
            OsdMessage::FavoriteAdded,
            OsdMessage::LibraryScanComplete(12),
            OsdMessage::NotAFolder("/tmp/file".into()),
            OsdMessage::PlaylistAlreadyExists("Mix".into()),
            OsdMessage::PlaylistRenamed("Mix".into()),
            OsdMessage::UrlEmpty,
            OsdMessage::PlaylistReadFailed {
                path: "a.m3u".into(),
                error: "denied".into(),
            },
            OsdMessage::PlaylistImported(2),
            OsdMessage::SettingsSaved,
            OsdMessage::WatchStatsResetFailed("locked".into()),
            OsdMessage::Danmaku(true),
            OsdMessage::ContactSheetGrid(lumina_core::ContactSheetGrid::FourByFour),
            OsdMessage::ProfileApplied("Anime".into()),
            OsdMessage::ProfileSaveFailed("denied".into()),
            OsdMessage::ProfileAuto("Cinema".into()),
            OsdMessage::ProfileNotFound("Missing".into()),
            OsdMessage::NoPlaybackProfiles,
            OsdMessage::FileNotFound("/tmp/missing.mkv".into()),
            OsdMessage::UnsupportedMediaFile("/tmp/a.txt".into()),
            OsdMessage::NoPlayableMedia,
            OsdMessage::NoVideoLoaded,
            OsdMessage::Custom("raw".into()),
        ];
        for message in &samples {
            for locale in Locale::ALL {
                let text = format_osd(locale, message);
                assert!(
                    !text.trim().is_empty(),
                    "{locale:?} {message:?} formatted to an empty string"
                );
            }
        }
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::Volume(75.0)),
            "Volume 75%"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::Volume(75.0)),
            "音量 75%"
        );
        assert_eq!(format_osd(Locale::ZhCn, &OsdMessage::Muted), "已静音");
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::Seek("0:42".into())),
            "Seek 0:42"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::Seek("0:42".into())),
            "跳转 0:42"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::SubtitleDelay(60.0)),
            "Subtitle delay +60.0s"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::SubtitleDelay(60.0)),
            "字幕延迟 +60.0s"
        );
        assert_eq!(
            format_osd(
                Locale::En,
                &OsdMessage::SubtitleDelaySavedToFile {
                    delay: 0.5,
                    format: lumina_core::SubtitleFormat::Vtt,
                    cues: 3,
                }
            ),
            "Subtitle delay +0.5s saved to .vtt (3 cues)"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::SubtitleDelaySavedToFile {
                    delay: 0.5,
                    format: lumina_core::SubtitleFormat::Vtt,
                    cues: 3,
                }
            ),
            "字幕延迟 +0.5s 已保存到 .vtt（3 条字幕）"
        );
        assert_eq!(
            format_osd(
                Locale::En,
                &OsdMessage::SubtitleDelaySavedToFile {
                    delay: -0.5,
                    format: lumina_core::SubtitleFormat::Ass,
                    cues: 1,
                }
            ),
            "Subtitle delay -0.5s saved to .ass (1 cue)"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::SubtitleDelaySavedToFile {
                    delay: -0.5,
                    format: lumina_core::SubtitleFormat::Ass,
                    cues: 1,
                }
            ),
            "字幕延迟 -0.5s 已保存到 .ass（1 条字幕）"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::SubtitleDelaySaveFailed("read-only".into())
            ),
            "保存字幕延迟失败：read-only"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::SubtitleDelayZero),
            "Subtitle delay is zero"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::SubtitleDelayZero),
            "字幕延迟为零"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::NoSubtitleCuesFound),
            "No subtitle cues found; subtitle delay unchanged"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::NoSubtitleCuesFound),
            "未找到字幕台词；字幕延迟保持不变"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::UnsupportedSubtitleDelayFormat),
            "Save delay is only available for .srt, .vtt, .ass, and .ssa subtitles"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::UnsupportedSubtitleDelayFormat),
            "仅 .srt、.vtt、.ass 和 .ssa 字幕支持保存延迟"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::NoExternalSubtitleSelected),
            "No external subtitle selected"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::NoExternalSubtitleSelected),
            "未选择外部字幕"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::SubtitleCacheWriteRefused),
            "Refusing to write subtitle delay to extracted subtitle cache"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::SubtitleCacheWriteRefused),
            "拒绝将字幕延迟写入提取的字幕缓存"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::VideoCrop(VideoCropMode::Ratio43)),
            "Video crop: 4:3"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::VideoCrop(VideoCropMode::Ratio43)),
            "视频裁切：4:3"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::ProfileApplied("Anime".into())),
            "Profile applied: Anime"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::ProfileApplied("Anime".into())),
            "已应用配置：动漫"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::ProfileApplied("HDR Cinema".into())
            ),
            "已应用配置：HDR 影院"
        );
        assert_eq!(
            format_osd(
                Locale::En,
                &OsdMessage::ProfileApplied("Custom Profile".into())
            ),
            "Profile applied: Custom Profile"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::ProfileApplied("Custom Profile".into())
            ),
            "已应用配置：Custom Profile"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::ProfileSaveFailed("denied".into())),
            "Failed to save profile: denied"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::ProfileSaveFailed("denied".into())
            ),
            "保存配置失败：denied"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::ProfileAuto("Music".into())),
            "Profile: Music"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::ProfileAuto("Music".into())),
            "配置：音乐"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::ProfileAuto("Cinema".into())),
            "配置：Cinema"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::SubtitleEncoding("auto".into())),
            "Subtitle encoding: Auto"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::SubtitleEncoding("auto".into())),
            "字幕编码：自动"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::SubtitleEncoding("uchardet".into())
            ),
            "字幕编码：自动"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::SubtitleEncoding("gb18030".into())),
            "Subtitle encoding: GB18030"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::AspectRatio(AspectRatio::Auto)),
            "Aspect ratio Auto"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::AspectRatio(AspectRatio::Auto)),
            "宽高比 自动"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::EqPresetSaved("Warm".into())),
            "Saved EQ preset: Warm"
        );
        assert_eq!(
            format_osd(Locale::ZhCn, &OsdMessage::EqPresetSaved("Warm".into())),
            "已保存均衡器预设：Warm"
        );
        assert_eq!(
            format_osd(
                Locale::En,
                &OsdMessage::ScreenshotSaved("/tmp/a.png".into())
            ),
            "Screenshot saved: /tmp/a.png"
        );
        assert_eq!(
            format_osd(
                Locale::ZhCn,
                &OsdMessage::ScreenshotSaved("/tmp/a.png".into())
            ),
            "截图已保存：/tmp/a.png"
        );
        assert_eq!(
            format_osd(Locale::En, &OsdMessage::Custom("raw".into())),
            "raw"
        );
    }

    #[test]
    fn capability_gating_keys_have_english_and_chinese_copy() {
        for key in [
            Key::CapabilityBackendUnsupported,
            Key::CapabilitySettingsUnavailableHint,
            Key::CapabilityExternalFfmpegUnavailable,
            Key::CapabilityExternalYtdlpUnavailable,
        ] {
            let en = translate(Locale::En, key);
            let zh = translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty(), "{key:?} English is empty");
            assert!(!zh.trim().is_empty(), "{key:?} Chinese is empty");
            assert_ne!(en, zh, "{key:?} should be localized");
        }
        assert_eq!(
            translate(Locale::En, Key::CapabilityExternalFfmpegUnavailable),
            "External ffmpeg is unavailable on this platform"
        );
        assert_eq!(
            translate(Locale::ZhCn, Key::CapabilityExternalYtdlpUnavailable),
            "此平台无法使用外部 yt-dlp"
        );
    }

    #[test]
    fn localization_helpers_cover_codepage_aspect_and_starter_profiles() {
        assert_eq!(subtitle_codepage_label(Locale::En, "uchardet"), "Auto");
        assert_eq!(subtitle_codepage_label(Locale::ZhCn, "auto"), "自动");
        assert_eq!(subtitle_codepage_label(Locale::En, "gb18030"), "GB18030");
        assert_eq!(subtitle_codepage_label(Locale::En, "utf-8"), "UTF-8");
        assert_eq!(aspect_ratio_label(Locale::En, AspectRatio::Auto), "Auto");
        assert_eq!(aspect_ratio_label(Locale::ZhCn, AspectRatio::Auto), "自动");
        assert_eq!(
            aspect_ratio_label(Locale::En, AspectRatio::Ratio16x9),
            "16:9"
        );
        assert_eq!(profile_name_label(Locale::En, "Anime"), "Anime");
        assert_eq!(profile_name_label(Locale::ZhCn, "Anime"), "动漫");
        assert_eq!(profile_name_label(Locale::ZhCn, "HDR Cinema"), "HDR 影院");
        assert_eq!(profile_name_label(Locale::ZhCn, "Music"), "音乐");
        assert_eq!(
            profile_name_label(Locale::ZhCn, "Custom Profile"),
            "Custom Profile"
        );
    }

    fn escape_catalog_field(value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        for ch in value.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '\t' => out.push_str("\\t"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                other => out.push(other),
            }
        }
        out
    }

    fn unescape_catalog_field(value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        let mut chars = value.chars();
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            match chars.next().expect("dangling escape in catalog") {
                '\\' => out.push('\\'),
                't' => out.push('\t'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                other => panic!("unknown catalog escape: \\{other}"),
            }
        }
        out
    }

    fn catalog_tsv() -> String {
        let mut out = String::new();
        out.push_str(&format!("# schema: {I18N_CATALOG_SCHEMA}\n"));
        out.push_str(
            "# format: tab-separated columns: id, category, en, zh_cn (comment lines start with #)\n",
        );
        out.push_str(
            "# id is the stable Key variant name; category is common, p2, p3 or exemption.\n",
        );
        out.push_str("# escaping: backslash escapes \\\\, \\t, \\n and \\r in copy fields.\n");
        for key in Key::ALL {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                key.stable_id(),
                key.category().as_str(),
                escape_catalog_field(translate(Locale::En, *key)),
                escape_catalog_field(translate(Locale::ZhCn, *key)),
            ));
        }
        out
    }

    #[test]
    fn exported_i18n_catalog_matches_rust_catalog_in_both_directions() {
        use std::collections::HashSet;

        let mut seen = HashSet::new();
        let mut rows = 0usize;
        for line in I18N_CATALOG_ASSET.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let columns: Vec<&str> = line.split('\t').collect();
            assert_eq!(columns.len(), 4, "unexpected catalog row: {line}");
            let id = columns[0];
            assert!(!id.is_empty(), "empty catalog identifier");
            assert!(
                seen.insert(id.to_string()),
                "duplicate catalog identifier {id}"
            );
            let key = Key::ALL
                .iter()
                .copied()
                .find(|key| key.stable_id() == id)
                .unwrap_or_else(|| panic!("exported key {id} is missing from Key::ALL"));
            assert_eq!(columns[1], key.category().as_str(), "{id} category");
            assert_eq!(
                unescape_catalog_field(columns[2]),
                translate(Locale::En, key),
                "{id} English copy"
            );
            assert_eq!(
                unescape_catalog_field(columns[3]),
                translate(Locale::ZhCn, key),
                "{id} Chinese copy"
            );
            rows += 1;
        }
        assert_eq!(rows, Key::ALL.len(), "catalog row count");
        for key in Key::ALL {
            assert!(
                seen.contains(key.stable_id()),
                "Key::ALL identifier {} is missing from the exported catalog",
                key.stable_id()
            );
        }
        assert_eq!(I18N_CATALOG_ASSET, catalog_tsv());
    }

    #[test]
    #[ignore = "regenerates crates/lumina-ui/assets/i18n_catalog.tsv"]
    fn regenerate_i18n_catalog_asset() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/i18n_catalog.tsv");
        std::fs::write(path, catalog_tsv()).expect("write i18n catalog asset");
    }

    #[test]
    fn parity_categories_cover_expected_p2_p3_and_exemption_areas() {
        let by_category = |category: KeyCategory| -> Vec<Key> {
            Key::ALL
                .iter()
                .copied()
                .filter(|key| key.category() == category)
                .collect()
        };
        let p2 = by_category(KeyCategory::P2);
        let p3 = by_category(KeyCategory::P3);
        let exemptions = by_category(KeyCategory::Exemption);
        assert!(!p2.is_empty(), "P2 category should not be empty");
        assert!(!p3.is_empty(), "P3 category should not be empty");
        assert!(
            !exemptions.is_empty(),
            "exemption category should not be empty"
        );
        assert!(!by_category(KeyCategory::Common).is_empty());

        for category in [KeyCategory::P2, KeyCategory::P3, KeyCategory::Exemption] {
            for key in by_category(category) {
                let en = translate(Locale::En, key);
                let zh = translate(Locale::ZhCn, key);
                assert!(!en.trim().is_empty(), "{key:?} English is empty");
                assert!(!zh.trim().is_empty(), "{key:?} Chinese is empty");
                assert_ne!(en, zh, "{key:?} should be localized");
            }
        }

        let expected_p2 = [
            "P2SubtitleDiscovery",
            "P2SubtitleStyling",
            "P2LibraryScan",
            "P2LibraryViewMode",
            "P2ResumePrompt",
            "P2ClearHistory",
            "P2SearchPlaylistsPlaceholder",
            "P2ThemeLocale",
            "P2BackgroundAudio",
            "P2PictureInPicture",
            "P2MediaSession",
            "P2SystemIntegration",
            "P2KeyboardShortcuts",
            "P2RemoteShortcuts",
        ];
        let expected_p3 = [
            "P3SubtitleTools",
            "P3SubtitleSync",
            "P3SubtitleDownloadHint",
            "P3SubtitleCodepageHint",
            "P3SubtitleStyleHint",
            "P3AudioEngine",
            "P3EqualizerBands",
            "P3CrossfadeDuration",
            "P3ReplayGainHint",
            "P3GaplessHint",
            "P3VideoTransforms",
            "P3Crop",
            "P3RotateHint",
            "P3DeinterlaceHint",
            "P3AspectRatioHint",
            "P3HdrColor",
            "P3ToneMappingHint",
            "P3ColorAdjustments",
            "P3SeekThumbnails",
            "P3DanmakuSettings",
            "P3ProfilesHint",
            "P3ChapterSkipHint",
            "P3BookmarksHint",
            "P3SleepTimerHint",
            "P3WatchStatsHint",
            "P3ContinueWatchingHint",
        ];
        let expected_exemptions = [
            "ExemptActionUnavailable",
            "ExemptExplanation",
            "ExemptExplanationHint",
            "ExemptShadersUnavailable",
            "ExemptShadersHint",
            "ExemptDebandUnavailable",
            "ExemptInterpolationUnavailable",
            "ExemptMpvFiltersUnavailable",
            "ExemptYtdlpUnavailable",
            "ExemptYtdlpHint",
            "ExemptFfmpegUnavailable",
            "ExemptFfmpegHint",
            "ExemptClipExportUnavailable",
            "ExemptContactSheetUnavailable",
            "ExemptSubtitleBurnInUnavailable",
            "ExemptTranscriptExtractionUnavailable",
        ];
        for id in expected_p2 {
            let key = Key::ALL
                .iter()
                .copied()
                .find(|key| key.stable_id() == id)
                .unwrap_or_else(|| panic!("missing P2 key {id}"));
            assert_eq!(key.category(), KeyCategory::P2, "{id} category");
        }
        for id in expected_p3 {
            let key = Key::ALL
                .iter()
                .copied()
                .find(|key| key.stable_id() == id)
                .unwrap_or_else(|| panic!("missing P3 key {id}"));
            assert_eq!(key.category(), KeyCategory::P3, "{id} category");
        }
        for id in expected_exemptions {
            let key = Key::ALL
                .iter()
                .copied()
                .find(|key| key.stable_id() == id)
                .unwrap_or_else(|| panic!("missing exemption key {id}"));
            assert_eq!(key.category(), KeyCategory::Exemption, "{id} category");
        }

        for key in [
            Key::ExemptShadersUnavailable,
            Key::ExemptYtdlpUnavailable,
            Key::ExemptFfmpegUnavailable,
            Key::ExemptClipExportUnavailable,
            Key::ExemptContactSheetUnavailable,
            Key::ExemptSubtitleBurnInUnavailable,
            Key::ExemptTranscriptExtractionUnavailable,
        ] {
            let en = translate(Locale::En, key);
            assert!(
                en.contains("unavailable") || en.contains("not available"),
                "{key:?} should explain unavailability: {en}"
            );
        }
    }

    #[test]
    fn existing_desktop_key_translations_are_untouched() {
        assert_eq!(Key::AppName.category(), KeyCategory::Common);
        assert_eq!(translate(Locale::En, Key::AppName), "Lumina Player");
        assert_eq!(translate(Locale::En, Key::SettingsTitle), "Settings");
        assert_eq!(translate(Locale::ZhCn, Key::SettingsTitle), "设置");
        assert_eq!(translate(Locale::En, Key::PlaybackSpeed), "Playback Speed");
        assert_eq!(translate(Locale::ZhCn, Key::PlaybackSpeed), "播放速度");
        assert_eq!(
            translate(Locale::En, Key::CapabilityExternalFfmpegUnavailable),
            "External ffmpeg is unavailable on this platform"
        );
    }

    #[test]
    fn wa2_shared_catalog_keys_are_pinned_for_lantern_contract() {
        let expected = [
            (Key::Remove, "Remove", "Remove", "移除"),
            (Key::Delete, "Delete", "Delete", "删除"),
            (Key::AddCurrent, "AddCurrent", "Add Current", "添加当前项"),
            (
                Key::ImportMedia,
                "ImportMedia",
                "Import Media…",
                "导入媒体…",
            ),
            (
                Key::ImportComplete,
                "ImportComplete",
                "Imported media into the library folder",
                "已将媒体导入媒体库文件夹",
            ),
            (
                Key::ImportFailed,
                "ImportFailed",
                "Failed to import media into the library folder",
                "导入媒体到媒体库文件夹失败",
            ),
            (
                Key::ScanFailed,
                "ScanFailed",
                "Library scan failed",
                "媒体库扫描失败",
            ),
            (
                Key::NoCurrentMedia,
                "NoCurrentMedia",
                "Open media first",
                "请先打开媒体",
            ),
            (
                Key::UnsupportedM3u,
                "UnsupportedM3u",
                "Choose an .m3u or .m3u8 playlist",
                "请选择 .m3u 或 .m3u8 播放列表",
            ),
            (
                Key::PlaylistImportFailed,
                "PlaylistImportFailed",
                "Failed to import playlist",
                "导入播放列表失败",
            ),
        ];
        for (key, id, en, zh) in expected {
            assert_eq!(key.stable_id(), id);
            assert_eq!(key.category(), KeyCategory::Common);
            assert_eq!(translate(Locale::En, key), en);
            assert_eq!(translate(Locale::ZhCn, key), zh);
        }
    }

    #[test]
    fn wa2_shared_sort_and_playlists_keys_are_pinned_for_sextant_contract() {
        let expected = [
            (
                Key::LibrarySortAscending,
                "LibrarySortAscending",
                "Ascending",
                "升序",
            ),
            (
                Key::LibrarySortDescending,
                "LibrarySortDescending",
                "Descending",
                "降序",
            ),
            (
                Key::PlaylistsTitle,
                "PlaylistsTitle",
                "Playlists",
                "播放列表",
            ),
        ];
        for (key, id, en, zh) in expected {
            assert_eq!(key.stable_id(), id);
            assert_eq!(key.category(), KeyCategory::Common);
            assert_eq!(translate(Locale::En, key), en);
            assert_eq!(translate(Locale::ZhCn, key), zh);
        }
    }

    #[test]
    fn parity_feature_key_map_matches_shared_contract_and_catalog() {
        use std::collections::{HashMap, HashSet};

        let valid_key_ids: HashSet<&str> = Key::ALL.iter().map(|key| key.stable_id()).collect();
        let mut seen_features = HashSet::new();
        let mut mapped: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut rows = 0usize;

        for line in I18N_PARITY_FEATURE_MAP_ASSET.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let columns: Vec<&str> = line.split('\t').collect();
            assert_eq!(columns.len(), 2, "unexpected parity map row: {line}");
            let feature = columns[0];
            assert!(!feature.is_empty(), "empty parity feature identifier");
            assert!(
                seen_features.insert(feature),
                "duplicate parity feature identifier {feature}"
            );
            let keys: Vec<&str> = columns[1].split(',').collect();
            assert!(!keys.is_empty(), "{feature} must map to at least one key");
            for key_id in &keys {
                assert!(!key_id.is_empty(), "empty key id for {feature}");
                assert!(
                    valid_key_ids.contains(key_id),
                    "{feature} maps to unknown catalog key {key_id}"
                );
            }
            mapped.insert(feature, keys);
            rows += 1;
        }

        let contract_ids: Vec<&str> = lumina_core::ParityFeature::ALL
            .iter()
            .map(|feature| feature.as_str())
            .collect();
        let contract_set: HashSet<&str> = contract_ids.iter().copied().collect();
        assert_eq!(rows, contract_ids.len(), "parity map row count");
        assert_eq!(
            seen_features.len(),
            contract_ids.len(),
            "parity map identifier count"
        );

        for feature in lumina_core::ParityFeature::ALL {
            let id = feature.as_str();
            let occurrences = I18N_PARITY_FEATURE_MAP_ASSET
                .lines()
                .filter(|line| !line.starts_with('#') && line.split('\t').next() == Some(id))
                .count();
            assert_eq!(occurrences, 1, "{id} must appear exactly once");
            let keys = mapped
                .get(id)
                .unwrap_or_else(|| panic!("missing parity mapping for {id}"));
            assert!(!keys.is_empty(), "{id} must resolve to at least one key");
            for key_id in keys {
                assert!(
                    valid_key_ids.contains(key_id),
                    "{id} maps to unknown catalog key {key_id}"
                );
            }
        }
        for mapped_id in mapped.keys() {
            assert!(
                contract_set.contains(mapped_id),
                "unknown parity feature identifier {mapped_id}"
            );
        }

        for (feature, expected_key_id) in [
            ("themes", "P2ThemeLocale"),
            ("locale", "P2LanguageHint"),
            ("shortcuts", "P2KeyboardShortcuts"),
        ] {
            let keys = mapped
                .get(feature)
                .unwrap_or_else(|| panic!("missing parity mapping for {feature}"));
            assert!(
                keys.contains(&expected_key_id),
                "{feature} should map to P2 key {expected_key_id}"
            );
            let key = Key::ALL
                .iter()
                .copied()
                .find(|key| key.stable_id() == expected_key_id)
                .expect("expected P2 key exists");
            assert_eq!(key.category(), KeyCategory::P2);
        }
    }
}
