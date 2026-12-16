//! Compile-time-checked, zero-dependency internationalization (English /
//! 简体中文).

use lumina_core::{
    AudioNormalization, ChapterSkipKind, DanmakuRegion, DeinterlaceMode, ExportFormat, Language,
    RepeatMode, SkipChapterMode, StreamQuality, ToneMappingMode,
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
    PlaylistOverwriteTitle => "Replace Playlist", "替换播放列表";
    PlaylistOverwriteHint => "A playlist with this name already exists. Saving will replace its items.", "已存在同名播放列表。保存将替换其中的项目。";
    Overwrite => "Replace", "替换";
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
    SettingsPreferredSubtitleLanguage => "Preferred subtitle language", "首选字幕语言";
    SettingsPreferredSubtitleLanguageHint => "Comma-separated codes passed to libmpv slang (e.g. zh,chs,chi,sc,en)", "传递给 libmpv slang 的逗号分隔语言代码（如 zh,chs,chi,sc,en）";
    SettingsChapterSkip => "Smart Chapter Skip", "智能章节跳过";
    SkipModePrompt => "Prompt", "提示";
    SkipModeAutoSkip => "Auto-Skip", "自动跳过";
    SettingsChapterIntroPatterns => "Intro patterns", "片头匹配模式";
    SettingsChapterOutroPatterns => "Outro patterns", "片尾匹配模式";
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
    SettingsOpenSubtitlesHint => "Stored in config.toml under [subtitles]; never logged.", "保存在 config.toml 的 [subtitles] 下；不会记录日志。";
    SettingsOpenSubtitlesPlaceholder => "Paste your OpenSubtitles API key", "粘贴 OpenSubtitles API 密钥";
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
    ExportFormatAudioOnly => "Audio Only (MKA)", "仅音频（MKA）";
    ExportFormatGif => "Animated GIF", "动态 GIF";
    ExportFormatWebP => "Animated WebP", "动态 WebP";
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
    ProfileNameEmpty => "Profile name cannot be empty", "配置名称不能为空";
    ProfileNoProfiles => "No playback profiles configured", "尚未配置播放配置";
    ProfileConditionsCount => "{0} conditions", "{0} 个条件";
    ProfileManualOnly => "Manual only", "仅手动";
    ProfileAddStarter => "Add {0}", "添加 {0}";
    ProfileRemove => "Remove", "移除";
    ProfileOff => "Off", "关闭";
    ProfileSaveCurrent => "Save Current…", "保存当前…";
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
    SettingsCloseToTrayHint => "Hide the window instead of quitting; use the tray menu to show or quit", "关闭窗口时隐藏到托盘，可通过托盘菜单显示或退出";
    SettingsInputGestures => "Input Gestures", "输入手势";
    SettingsSwipeSeek => "Horizontal swipe to seek", "水平滑动跳转";
    SettingsPinchZoom => "Ctrl+scroll / pinch zoom", "Ctrl+滚轮 / 捏合缩放";
    SettingsRightDragGestures => "Right-drag gestures", "右键拖动手势";
    SettingsAdvancedMpv => "Advanced mpv options", "高级 mpv 选项";
    SettingsExtraMpvOptions => "Extra libmpv options (key = value per line)", "额外 libmpv 选项（每行 key = value）";
    SettingsExtraMpvOptionsPlaceholder => "hwdec = auto-safe", "hwdec = auto-safe";
    SettingsExtraMpvOptionsHint => "Managed options vo, vid, idle, keep-open, osc and input-default-bindings are blocked for safety; unknown options are ignored with a warning.", "为防止冲突，vo、vid、idle、keep-open、osc 和 input-default-bindings 受保护；未知选项会被忽略并给出警告。";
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
        ExportFormat::AudioOnly => translate(locale, Key::ExportFormatAudioOnly),
        ExportFormat::Gif => translate(locale, Key::ExportFormatGif),
        ExportFormat::WebP => translate(locale, Key::ExportFormatWebP),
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
}
