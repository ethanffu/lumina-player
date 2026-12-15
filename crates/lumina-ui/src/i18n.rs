//! Compile-time-checked, zero-dependency internationalization (English /
//! 简体中文).

use lumina_core::{
    AudioNormalization, DeinterlaceMode, Language, RepeatMode, StreamQuality, ToneMappingMode,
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

macro_rules! catalog {
    ($($variant:ident => $en:expr, $zh:expr;)+) => {
        /// Every user-visible UI string key.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Key {
            $($variant),+
        }

        impl Key {
            pub const ALL: &'static [Key] = &[$(Key::$variant),+];
        }

        /// Translate `key` for `locale`. Exhaustive matching guarantees both
        /// locales define every key at compile time.
        pub fn translate(locale: Locale, key: Key) -> &'static str {
            match (locale, key) {
                $( (Locale::En, Key::$variant) => $en, (Locale::ZhCn, Key::$variant) => $zh, )+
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
    ChapterPosition => "{0} / {1}", "{0} / {1}";
    ChapterUnknownPosition => "– / {0}", "– / {0}";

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
    CtxMediaInfo => "Media Info", "媒体信息";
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
    BookmarkRenameTitle => "Rename Bookmark", "重命名书签";
    BookmarkRenameSubtitle => "Update the bookmark label", "更新书签标签";
    BookmarkLabelHint => "Enter a new label for this bookmark.", "输入此书签的新标签。";
    BookmarkLabelPlaceholder => "Bookmark label", "书签标签";
    BookmarkLabelEmpty => "Bookmark label cannot be empty", "书签标签不能为空";

    // Settings modal
    SettingsTitle => "Settings", "设置";
    SettingsSubtitle => "Preferences are saved to config.toml", "首选项会保存到 config.toml";
    TabPlayback => "Playback", "播放";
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
    SettingsHeadersPlaceholder => "Key: Value; Key2: Value2", "键: 值；键2: 值2";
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
    FailedSaveSettings => "Failed to save settings: {0}", "保存设置失败：{0}";

    // Shortcut action labels (44)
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
}

/// Convenience alias for [`translate`].
pub fn text(locale: Locale, key: Key) -> &'static str {
    translate(locale, key)
}

/// Localized shortcut action label for the 51 logical actions.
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
        _ => return None,
    };
    Some(translate(locale, key))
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
        ] {
            assert!(shortcut_label(Locale::En, action).is_some());
            assert!(shortcut_label(Locale::ZhCn, action).is_some());
        }
        assert!(shortcut_label(Locale::En, "missing").is_none());
        assert_eq!(crate::modals::ACTION_LABELS.len(), 51);
        for (action, _) in crate::modals::ACTION_LABELS {
            for locale in Locale::ALL {
                let label = shortcut_label(locale, action)
                    .unwrap_or_else(|| panic!("missing shortcut label for {action}"));
                assert!(!label.trim().is_empty());
            }
        }
    }
}
