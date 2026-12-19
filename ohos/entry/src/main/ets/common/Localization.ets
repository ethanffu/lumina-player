/**
 * In-app localization for OHOS P2 labels/controls.
 *
 * Keys whose ids exist in the Prism shared i18n catalog
 * (`crates/lumina-ui/assets/i18n_catalog.tsv`) use those exact stable key ids
 * and matching English/简体中文 strings. OHOS-only additions that are not yet in
 * the Prism catalog are explicitly namespaced with the `ohos.` prefix (see the
 * bottom of the switch) and are pending a Prism catalog addition via Helm;
 * `advertised_shortcuts_have_prism_or_local_labels_and_shell_mappings` locks
 * this boundary.
 */
export class L10n {
  private static pick(language: string, english: string, chinese: string): string {
    return language === 'zh_cn' ? chinese : english;
  }

  static text(keyId: string, language: string, fallback: string): string {
    switch (keyId) {
      // P2 subtitle discovery/styling
      case 'P2SubtitleDiscovery':
        return L10n.pick(language, 'Subtitle discovery', '字幕发现');
      case 'P2SubtitleDiscoveryHint':
        return L10n.pick(language, 'Find sidecar and online subtitles for the current media', '为当前媒体查找同目录及在线字幕');
      case 'P2SubtitleStyling':
        return L10n.pick(language, 'Subtitle appearance', '字幕外观');
      case 'P2SubtitleStylingHint':
        return L10n.pick(language, 'Adjust font, size, outline and background', '调整字体、字号、描边和背景');
      case 'P2SubtitlesNotFound':
        return L10n.pick(language, 'No subtitles found for this media', '未找到此媒体的字幕');
      case 'TabSubtitles':
        return L10n.pick(language, 'Subtitles', '字幕');
      case 'LoadExternalSubtitle':
        return L10n.pick(language, 'Load External Subtitle…', '加载外部字幕…');
      case 'ShowSubtitles':
        return L10n.pick(language, 'Show Subtitles', '显示字幕');
      case 'HideSubtitles':
        return L10n.pick(language, 'Hide Subtitles', '隐藏字幕');
      case 'SettingsSubtitleScale':
        return L10n.pick(language, 'Subtitle scale', '字幕缩放');
      case 'SettingsSubtitlePosition':
        return L10n.pick(language, 'Vertical position', '垂直位置');
      case 'SettingsSubtitleColor':
        return L10n.pick(language, 'Text color', '文字颜色');
      case 'SettingsSubtitleBorderSize':
        return L10n.pick(language, 'Outline size', '描边粗细');
      case 'SettingsSubtitleBorderColor':
        return L10n.pick(language, 'Outline color', '描边颜色');
      case 'SettingsSubtitleBgOpacity':
        return L10n.pick(language, 'Background box opacity', '背景框不透明度');
      case 'SettingsSubtitleBold':
        return L10n.pick(language, 'Bold text', '粗体字幕');

      // P2 theme & locale
      case 'P2ThemeLocale':
        return L10n.pick(language, 'Theme & Locale', '主题与语言');
      case 'P2ThemeLocaleHint':
        return L10n.pick(language, 'Choose light, dark or system appearance and the display language', '选择浅色、深色或跟随系统外观以及显示语言');
      case 'P2LanguageHint':
        return L10n.pick(language, 'Choose the app display language', '选择应用显示语言');
      case 'P2ThemeHint':
        return L10n.pick(language, 'Choose light, dark or follow the system theme', '选择浅色、深色或跟随系统主题');
      case 'SettingsLanguage':
        return L10n.pick(language, 'Language', '语言');
      case 'SettingsLanguageSystem':
        return L10n.pick(language, 'Follow System', '跟随系统');
      case 'SettingsLanguageEn':
        return 'English';
      case 'SettingsLanguageZhCn':
        return '简体中文';
      case 'SettingsThemeMode':
        return L10n.pick(language, 'Theme Mode', '主题模式');
      case 'SettingsThemeSystem':
        return L10n.pick(language, 'Follow System', '跟随系统');
      case 'SettingsThemeDark':
        return L10n.pick(language, 'Dark', '深色');
      case 'SettingsThemeLight':
        return L10n.pick(language, 'Light', '浅色');
      case 'SettingsAccent':
        return L10n.pick(language, 'Accent Color', '强调色');
      case 'AccentSky':
        return L10n.pick(language, 'Sky', '天蓝');
      case 'AccentViolet':
        return L10n.pick(language, 'Violet', '紫罗兰');
      case 'AccentEmerald':
        return L10n.pick(language, 'Emerald', '翡翠绿');
      case 'AccentAmber':
        return L10n.pick(language, 'Amber', '琥珀');
      case 'AccentRose':
        return L10n.pick(language, 'Rose', '玫瑰');
      case 'AccentCoral':
        return L10n.pick(language, 'Coral', '珊瑚');

      // P2 shortcuts
      case 'P2KeyboardShortcuts':
        return L10n.pick(language, 'Keyboard Shortcuts', '键盘快捷键');
      case 'P2RemoteShortcuts':
        return L10n.pick(language, 'Remote Control Shortcuts', '遥控器快捷键');
      case 'P2MediaKeyShortcuts':
        return L10n.pick(language, 'Media Key Shortcuts', '媒体键快捷键');
      case 'P2ShortcutsHint':
        return L10n.pick(language, 'Configure shortcuts available on this device', '配置此设备上可用的快捷键');
      case 'ActionPlayPause':
        return L10n.pick(language, 'Play / Pause', '播放 / 暂停');
      case 'ActionSeekBackward':
        return L10n.pick(language, 'Seek Backward 5s', '后退 5 秒');
      case 'ActionSeekForward':
        return L10n.pick(language, 'Seek Forward 5s', '前进 5 秒');
      case 'ActionSeekBackwardLarge':
        return L10n.pick(language, 'Seek Backward 30s', '后退 30 秒');
      case 'ActionSeekForwardLarge':
        return L10n.pick(language, 'Seek Forward 30s', '前进 30 秒');
      case 'ActionVolumeUp':
        return L10n.pick(language, 'Volume Up', '音量加');
      case 'ActionVolumeDown':
        return L10n.pick(language, 'Volume Down', '音量减');
      case 'ActionMute':
        return L10n.pick(language, 'Mute / Unmute', '静音 / 取消静音');
      case 'ActionFullscreen':
        return L10n.pick(language, 'Toggle Fullscreen', '切换全屏');
      case 'ActionExitFullscreen':
        return L10n.pick(language, 'Exit Fullscreen / Close', '退出全屏 / 关闭');
      case 'Rotate':
        return L10n.pick(language, 'Rotate', '旋转');
      case 'ActionNext':
        return L10n.pick(language, 'Next Item', '下一项');
      case 'ActionPrevious':
        return L10n.pick(language, 'Previous Item', '上一项');
      case 'ActionCycleSubtitle':
        return L10n.pick(language, 'Cycle Subtitle', '切换字幕');
      case 'ActionToggleSubVisibility':
        return L10n.pick(language, 'Toggle Subtitle Visibility', '切换字幕可见性');
      case 'ActionCycleAudio':
        return L10n.pick(language, 'Cycle Audio Track', '切换音轨');
      case 'ActionQuit':
        return L10n.pick(language, 'Quit', '退出');
      case 'ActionSpeedDown':
        return L10n.pick(language, 'Speed Down', '减速');
      case 'ActionSpeedUp':
        return L10n.pick(language, 'Speed Up', '加速');
      case 'ActionSpeedReset':
        return L10n.pick(language, 'Reset Speed', '重置速度');
      case 'ActionCycleProfile':
        return L10n.pick(language, 'Cycle Playback Profile', '切换播放配置');

      case 'Cancel':
        return L10n.pick(language, 'Cancel', '取消');
      case 'Create':
        return L10n.pick(language, 'Create', '创建');
      case 'Rename':
        return L10n.pick(language, 'Rename', '重命名');
      case 'Clear':
        return L10n.pick(language, 'Clear', '清除');
      case 'Play':
        return L10n.pick(language, 'Play', '播放');
      case 'Enqueue':
        return L10n.pick(language, 'Enqueue', '加入队列');
      case 'PlayAll':
        return L10n.pick(language, 'Play All', '全部播放');
      case 'Video':
        return L10n.pick(language, 'Video', '视频');
      case 'Audio':
        return L10n.pick(language, 'Audio', '音频');
      case 'All':
        return L10n.pick(language, 'All', '全部');
      case 'Search':
        return L10n.pick(language, 'Search', '搜索');
      case 'Favorite':
        return L10n.pick(language, 'Favorite', '收藏');
      case 'Unfavorite':
        return L10n.pick(language, 'Unfavorite', '取消收藏');
      case 'AddToFavorites':
        return L10n.pick(language, 'Add to Favorites', '添加到收藏');
      case 'RemoveFromFavorites':
        return L10n.pick(language, 'Remove Favorite', '取消收藏');
      case 'Add':
        return L10n.pick(language, 'Add', '添加');
      case 'Rescan':
        return L10n.pick(language, 'Rescan', '重新扫描');
      case 'Scanning':
        return L10n.pick(language, 'Scanning…', '正在扫描…');
      case 'Unknown':
        return L10n.pick(language, 'Unknown', '未知');
      case 'Empty':
        return L10n.pick(language, 'Empty', '空');
      case 'Playlist':
        return L10n.pick(language, 'Playlist', '播放列表');
      case 'Library':
        return L10n.pick(language, 'Library', '媒体库');
      case 'Favorites':
        return L10n.pick(language, 'Favorites', '收藏');
      case 'Saved':
        return L10n.pick(language, 'Saved', '已保存');
      case 'History':
        return L10n.pick(language, 'History', '历史');
      case 'PlaylistExported':
        return L10n.pick(language, 'Playlist exported', '播放列表已导出');
      case 'FolderScanFinished':
        return L10n.pick(language, 'Library scan finished: {0} items', '媒体库扫描完成：{0} 个项目');
      case 'FolderScanFailed':
        return L10n.pick(language, 'Library scan failed: {0}', '媒体库扫描失败：{0}');
      case 'PlaylistSave':
        return L10n.pick(language, 'Save Playlist', '保存播放列表');
      case 'PlaylistImport':
        return L10n.pick(language, 'Import M3U', '导入 M3U');
      case 'PlaylistExport':
        return L10n.pick(language, 'Export M3U', '导出 M3U');
      case 'PlaylistClear':
        return L10n.pick(language, 'Clear', '清空');
      case 'PlaylistEmpty':
        return L10n.pick(language, 'Playlist is empty', '播放列表为空');
      case 'SearchLibraryPlaceholder':
        return L10n.pick(language, 'Search library…', '搜索媒体库…');
      case 'LibraryNoFolders':
        return L10n.pick(language, 'No library folders yet', '还没有媒体库文件夹');
      case 'LibraryNoFoldersHint':
        return L10n.pick(language, 'Add a folder to index your local media.', '添加文件夹以索引本地媒体。');
      case 'LibraryNoItems':
        return L10n.pick(language, 'No library items', '没有媒体库项目');
      case 'LibraryNoItemsHint':
        return L10n.pick(language, 'Add a folder or adjust your search and filters.', '添加文件夹或调整搜索与筛选。');
      case 'SearchFavoritesPlaceholder':
        return L10n.pick(language, 'Search favorites…', '搜索收藏…');
      case 'FavoritesEmpty':
        return L10n.pick(language, 'No favorites yet', '还没有收藏');
      case 'FavoritesEmptyHint':
        return L10n.pick(language, 'Press H or use the favorite button while listening to star media.', '播放时按 H 或点击收藏按钮来收藏媒体。');
      case 'FavoritesNoMatches':
        return L10n.pick(language, 'No matching favorites', '没有匹配的收藏');
      case 'FavoritesNoMatchesHint':
        return L10n.pick(language, 'Clear the search to see all favorites.', '清除搜索以查看所有收藏。');
      case 'SavedNewPlaylist':
        return L10n.pick(language, 'New Playlist', '新建播放列表');
      case 'SavedSaveQueue':
        return L10n.pick(language, 'Save Queue', '保存队列');
      case 'SavedEmpty':
        return L10n.pick(language, 'No saved playlists', '没有已保存的播放列表');
      case 'SavedEmptyHint':
        return L10n.pick(language, 'Save the current queue as a named playlist or create a new one.', '将当前队列保存为命名播放列表，或新建一个。');
      case 'SmartPlaylists':
        return L10n.pick(language, 'Smart Playlists', '智能播放列表');
      case 'SmartPlaylistRecentlyAdded':
        return L10n.pick(language, 'Recently Added', '最近添加');
      case 'SmartPlaylistMostPlayed':
        return L10n.pick(language, 'Most Played', '播放最多');
      case 'SmartPlaylistUnwatchedVideos':
        return L10n.pick(language, 'Unwatched Videos', '未观看视频');
      case 'SmartPlaylistInProgress':
        return L10n.pick(language, 'In Progress', '进行中');
      case 'SmartPlaylistEmpty':
        return L10n.pick(language, 'No matching items', '没有匹配的项目');
      case 'ItemCountOne':
        return L10n.pick(language, '{0} item', '{0} 个项目');
      case 'ItemCountMany':
        return L10n.pick(language, '{0} items', '{0} 个项目');
      case 'HistoryEmpty':
        return L10n.pick(language, 'No playback history yet', '还没有播放历史');
      case 'HistoryEmptyHint':
        return L10n.pick(language, 'Media you play shows up here with its resume position.', '播放过的媒体会连同续播位置显示在这里。');
      case 'PlayCountOne':
        return L10n.pick(language, '{0} play', '播放 {0} 次');
      case 'PlayCountMany':
        return L10n.pick(language, '{0} plays', '播放 {0} 次');
      case 'HistoryDetailWithDuration':
        return L10n.pick(language, '{0}% · {1} / {2} · {3}', '{0}% · {1} / {2} · {3}');
      case 'HistoryDetailNoDuration':
        return L10n.pick(language, '{0} · {1}', '{0} · {1}');
      case 'PlaylistCreateTitle':
        return L10n.pick(language, 'New Playlist', '新建播放列表');
      case 'PlaylistCreateHint':
        return L10n.pick(language, 'Create an empty named playlist.', '创建一个空的命名播放列表。');
      case 'PlaylistRenameTitle':
        return L10n.pick(language, 'Rename Playlist', '重命名播放列表');
      case 'PlaylistRenameHint':
        return L10n.pick(language, 'Enter a new name for this playlist.', '输入此播放列表的新名称。');
      case 'PlaylistNamePlaceholder':
        return L10n.pick(language, 'Playlist name', '播放列表名称');
      case 'PlaylistNameEmpty':
        return L10n.pick(language, 'Playlist name cannot be empty', '播放列表名称不能为空');
      case 'PlaylistOverwriteTitle':
        return L10n.pick(language, 'Replace Playlist', '替换播放列表');
      case 'PlaylistOverwriteHint':
        return L10n.pick(language, 'A playlist with this name already exists. Saving will replace its items.', '已存在同名播放列表。保存将替换其中的项目。');
      case 'GlobalSearchTitle':
        return L10n.pick(language, 'Global Search', '全局搜索');
      case 'GlobalSearchSubtitle':
        return L10n.pick(language, 'Search queue, library, favorites, history and playlists', '搜索队列、媒体库、收藏、历史和播放列表');
      case 'GlobalSearchPlaceholder':
        return L10n.pick(language, 'Search queue, library, favorites, history and playlists…', '搜索队列、媒体库、收藏、历史和播放列表…');
      case 'GlobalSearchQueue':
        return L10n.pick(language, 'Queue', '队列');
      case 'GlobalSearchLibrary':
        return L10n.pick(language, 'Library', '媒体库');
      case 'GlobalSearchFavorites':
        return L10n.pick(language, 'Favorites', '收藏');
      case 'GlobalSearchHistory':
        return L10n.pick(language, 'History', '历史');
      case 'GlobalSearchSaved':
        return L10n.pick(language, 'Saved', '已保存');
      case 'GlobalSearchNoResults':
        return L10n.pick(language, 'No matches', '没有匹配结果');
      case 'GlobalSearchNoResultsHint':
        return L10n.pick(language, 'Try a different search term or category.', '请尝试其他搜索词或分类。');
      case 'GlobalSearchResults':
        return L10n.pick(language, '{0} results', '{0} 个结果');
      case 'GlobalSearchEnqueue':
        return L10n.pick(language, 'Enqueue', '加入队列');
      case 'LibrarySortName':
        return L10n.pick(language, 'Name', '名称');
      case 'LibrarySortRecent':
        return L10n.pick(language, 'Recent', '最近');
      case 'LibrarySortDuration':
        return L10n.pick(language, 'Duration', '时长');
      case 'LibraryMatchedCount':
        return L10n.pick(language, '{0} matched', '{0} 项匹配');
      case 'EnqueueAll':
        return L10n.pick(language, 'Enqueue All', '全部加入队列');
      case 'WelcomeContinueWatching':
        return L10n.pick(language, 'Continue Watching', '继续观看');
      case 'LibraryViewList':
        return L10n.pick(language, 'List', '列表');
      case 'LibraryViewGrid':
        return L10n.pick(language, 'Grid', '网格');
      case 'LibraryWatchedAll':
        return L10n.pick(language, 'All', '全部');
      case 'LibraryUnwatched':
        return L10n.pick(language, 'Unwatched', '未看');
      case 'LibraryWatched':
        return L10n.pick(language, 'Watched', '已看');
      case 'AllTags':
        return L10n.pick(language, 'All Tags', '全部标签');
      case 'LibraryTagPlaceholder':
        return L10n.pick(language, 'Add tag…', '添加标签…');
      case 'P2LibraryScan':
        return L10n.pick(language, 'Library scan', '媒体库扫描');
      case 'P2LibraryScanHint':
        return L10n.pick(language, 'Scan library folders for local media', '扫描媒体库文件夹中的本地媒体');
      case 'P2LibraryViewMode':
        return L10n.pick(language, 'View mode', '视图模式');
      case 'P2ResumePrompt':
        return L10n.pick(language, 'Resume from {0}?', '从 {0} 继续播放？');
      case 'P2ResumeAction':
        return L10n.pick(language, 'Resume', '继续播放');
      case 'P2ClearHistory':
        return L10n.pick(language, 'Clear History', '清除历史');
      case 'P2ClearHistoryConfirm':
        return L10n.pick(language, 'Clear all playback history?', '确定清除所有播放历史？');
      case 'P2RemoveFromHistory':
        return L10n.pick(language, 'Remove from History', '从历史中移除');
      // P2 content browser additions (Prism catalog ids)
      // Fixed exemption/degrade explanations
      case 'ExemptActionUnavailable':
        return L10n.pick(language, 'Unavailable on this platform', '此平台不可用');
      case 'ExemptExplanation':
        return L10n.pick(language, '{0} is not available on this platform.', '{0} 在此平台上不可用。');
      case 'ExemptExplanationHint':
        return L10n.pick(language, 'This feature requires desktop-only tooling and is disabled on this platform; other playback features still work.', '此功能需要桌面专用工具，在此平台上已禁用；其他播放功能仍可正常使用。');
      case 'ExemptDisabledNote':
        return L10n.pick(language, 'Disabled on this platform to avoid unsupported behavior.', '此功能在此平台上已禁用，以避免出现不受支持的行为。');
      case 'ExemptShadersTitle':
        return L10n.pick(language, 'GLSL Shaders & mpv Filters', 'GLSL 着色器与 mpv 滤镜');
      case 'ExemptShadersUnavailable':
        return L10n.pick(language, 'GLSL shaders and mpv-only filters are not available on this platform', '此平台不提供 GLSL 着色器和 mpv 专用滤镜');
      case 'ExemptShadersHint':
        return L10n.pick(language, 'Debanding, motion interpolation and custom mpv filter graphs require the desktop mpv renderer and are unavailable on mobile platforms.', '去色带、运动插值和自定义 mpv 滤镜图需要桌面 mpv 渲染器，在移动平台上不可用。');
      case 'ExemptDebandUnavailable':
        return L10n.pick(language, 'Debanding is unavailable on this platform', '此平台无法使用去色带');
      case 'ExemptInterpolationUnavailable':
        return L10n.pick(language, 'Motion interpolation is unavailable on this platform', '此平台无法使用运动插值');
      case 'ExemptMpvFiltersUnavailable':
        return L10n.pick(language, 'mpv-only filters are unavailable on this platform', '此平台无法使用 mpv 专用滤镜');
      case 'ExemptYtdlpTitle':
        return L10n.pick(language, 'yt-dlp Stream Resolution', 'yt-dlp 流解析');
      case 'ExemptYtdlpUnavailable':
        return L10n.pick(language, 'yt-dlp stream resolution is unavailable on this platform', '此平台无法使用 yt-dlp 解析流');
      case 'ExemptYtdlpHint':
        return L10n.pick(language, 'Direct HTTP, HTTPS and HLS links still play; open the media URL directly.', '直接 HTTP、HTTPS 和 HLS 链接仍可播放；请直接打开媒体链接。');
      case 'ExemptOpenDirectUrl':
        return L10n.pick(language, 'Open Direct URL', '打开直接链接');
      case 'ExemptFfmpegTitle':
        return L10n.pick(language, 'ffmpeg Export & Extraction', 'ffmpeg 导出与提取');
      case 'ExemptFfmpegUnavailable':
        return L10n.pick(language, 'Clip export, contact sheets, subtitle burn-in and embedded transcript extraction are unavailable on this platform', '此平台无法使用片段导出、缩略图拼板、字幕烧录和内嵌字幕文本提取');
      case 'ExemptFfmpegHint':
        return L10n.pick(language, 'These tools rely on the external ffmpeg CLI, which is unavailable in the mobile sandbox.', '这些工具依赖外部 ffmpeg 命令行工具，在移动沙箱中不可用。');
      case 'ExemptClipExportUnavailable':
        return L10n.pick(language, 'Clip and GIF export are unavailable on this platform', '此平台无法使用片段和 GIF 导出');
      case 'ExemptContactSheetUnavailable':
        return L10n.pick(language, 'Contact sheet generation is unavailable on this platform', '此平台无法生成缩略图拼板');
      case 'ExemptSubtitleBurnInUnavailable':
        return L10n.pick(language, 'Subtitle burn-in is unavailable on this platform', '此平台无法烧录字幕');
      case 'ExemptTranscriptExtractionUnavailable':
        return L10n.pick(language, 'Embedded transcript extraction is unavailable on this platform', '此平台无法提取内嵌字幕文本');

      case 'SubtitleDelay':
        return L10n.pick(language, 'Subtitle Delay', '字幕延迟');
      case 'On':
        return L10n.pick(language, 'On', '开启');
      case 'Off':
        return L10n.pick(language, 'Off', '关闭');

      // P1 shell keys shared with the Prism catalog
      case 'CtxFullscreen':
        return L10n.pick(language, 'Fullscreen', '全屏');
      case 'CtxOpen':
        return L10n.pick(language, 'Open', '打开');
      case 'Pause':
        return L10n.pick(language, 'Pause', '暂停');
      case 'StatsSpeed':
        return L10n.pick(language, 'Speed', '速度');
      case 'Queue':
        return L10n.pick(language, 'Queue', '队列');
      case 'StatsStatus':
        return L10n.pick(language, 'Status', '状态');
      case 'InfoTitle':
        return L10n.pick(language, 'Title', '标题');
      case 'Volume':
        return L10n.pick(language, 'Volume', '音量');
      case 'NotificationNowPlaying':
        return L10n.pick(language, 'Now playing', '正在播放');
      case 'AutoLabel':
        return L10n.pick(language, 'Auto', '自动');
      case 'Shuffle':
        return L10n.pick(language, 'Shuffle', '随机播放');
      case 'StatusIdle':
        return L10n.pick(language, 'Idle', '空闲');
      case 'StatusLoading':
        return L10n.pick(language, 'Loading', '加载中');
      case 'StatusPaused':
        return L10n.pick(language, 'Paused', '已暂停');
      case 'StatusPlaying':
        return L10n.pick(language, 'Playing', '播放中');
      case 'StatusStopped':
        return L10n.pick(language, 'Stopped', '已停止');
      case 'Default':
        return L10n.pick(language, 'Default', '默认');
      case 'SettingsAutoLoadSubs':
        return L10n.pick(language, 'Auto-load sibling subtitles', '自动加载同目录字幕');
      // OHOS-local keys not present in the Prism catalog yet (requested via
      // Helm -> Prism); keep the `ohos.` namespace to avoid catalog drift.
      // P1 shell resource strings (mirrored from base/zh_CN string.json)
      case 'ohos.p1.btn_add_local':
        return L10n.pick(language, 'Add to queue', '添加到队列');
      case 'ohos.p1.btn_audio_track':
        return L10n.pick(language, 'Audio track', '音轨');
      case 'ohos.p1.btn_clear_queue':
        return L10n.pick(language, 'Clear queue', '清空队列');
      case 'ohos.p1.btn_enqueue_url':
        return L10n.pick(language, 'Add URL', '添加 URL');
      case 'ohos.p1.btn_exit_fullscreen':
        return L10n.pick(language, 'Exit fullscreen', '退出全屏');
      case 'ohos.p1.btn_mute':
        return L10n.pick(language, 'Mute', '静音');
      case 'ohos.p1.btn_next':
        return L10n.pick(language, 'Next', '下一项');
      case 'ohos.p1.btn_open_url':
        return L10n.pick(language, 'Open URL', '打开 URL');
      case 'ohos.p1.btn_prev':
        return L10n.pick(language, 'Previous', '上一项');
      case 'ohos.p1.btn_repeat':
        return L10n.pick(language, 'Repeat', '循环模式');
      case 'ohos.p1.btn_seek_back':
        return L10n.pick(language, 'Seek -10s', '快退 10 秒');
      case 'ohos.p1.btn_seek_forward':
        return L10n.pick(language, 'Seek +10s', '快进 10 秒');
      case 'ohos.p1.btn_stop':
        return L10n.pick(language, 'Stop', '停止');
      case 'ohos.p1.btn_subtitle_track':
        return L10n.pick(language, 'Subtitle track', '字幕轨');
      case 'ohos.p1.btn_toggle_play':
        return L10n.pick(language, 'Play/Pause', '播放/暂停');
      case 'ohos.p1.btn_volume_down':
        return L10n.pick(language, 'Volume -', '音量 -');
      case 'ohos.p1.btn_volume_up':
        return L10n.pick(language, 'Volume +', '音量 +');
      case 'ohos.p1.buffering':
        return L10n.pick(language, 'Buffering', '缓冲中');
      case 'ohos.p1.empty_playlist':
        return L10n.pick(language, '0 items', '0 项');
      case 'ohos.p1.heading':
        return L10n.pick(language, 'Lumina Player - HarmonyOS shell', 'Lumina Player - HarmonyOS 外壳');
      case 'ohos.p1.label_item':
        return L10n.pick(language, 'item', '项');
      case 'ohos.p1.label_items':
        return L10n.pick(language, 'items', '项');
      case 'ohos.p1.label_message':
        return L10n.pick(language, 'Message', '消息');
      case 'ohos.p1.label_orientation':
        return L10n.pick(language, 'Orientation', '方向');
      case 'ohos.p1.label_position':
        return L10n.pick(language, 'Position', '位置');
      case 'ohos.p1.label_repeat':
        return L10n.pick(language, 'Repeat', '循环');
      case 'ohos.p1.label_subtitle':
        return L10n.pick(language, 'Subtitle', '字幕');
      case 'ohos.p1.label_url':
        return L10n.pick(language, 'Media URL', '媒体 URL');
      case 'ohos.p1.msg_action_failed':
        return L10n.pick(language, 'Action failed', '操作失败');
      case 'ohos.p1.msg_bridge_unavailable':
        return L10n.pick(language, 'Bridge unavailable', '桥接不可用');
      case 'ohos.p1.msg_fullscreen_off':
        return L10n.pick(language, 'Fullscreen disabled', '已退出全屏');
      case 'ohos.p1.msg_fullscreen_on':
        return L10n.pick(language, 'Fullscreen enabled', '已进入全屏');
      case 'ohos.p1.msg_import_failed':
        return L10n.pick(language, 'Failed to copy selected file into the app sandbox', '复制所选文件到应用沙箱失败');
      case 'ohos.p1.msg_imported':
        return L10n.pick(language, 'Imported file into app sandbox', '已导入文件到应用沙箱');
      case 'ohos.p1.msg_network_notice':
        return L10n.pick(language, 'Network URL playback is currently unavailable', '当前无法使用网络 URL 播放');
      case 'ohos.p1.msg_no_file_selected':
        return L10n.pick(language, 'No file selected', '未选择文件');
      case 'ohos.p1.msg_no_tracks':
        return L10n.pick(language, 'No selectable tracks are available', '没有可选择的轨道');
      case 'ohos.p1.msg_orientation_failed':
        return L10n.pick(language, 'Orientation change failed', '方向切换失败');
      case 'ohos.p1.msg_poll_failed':
        return L10n.pick(language, 'Event poll failed', '事件轮询失败');
      case 'ohos.p1.msg_restore_failed':
        return L10n.pick(language, 'Failed to restore saved settings', '恢复已保存设置失败');
      case 'ohos.p1.msg_sleep_lock':
        return L10n.pick(language, 'Sleep timer: lock', '定时停止：锁屏');
      case 'ohos.p1.msg_sleep_quit':
        return L10n.pick(language, 'Sleep timer: quit', '定时停止：退出');
      case 'ohos.p1.msg_sleep_suspend':
        return L10n.pick(language, 'Sleep timer: suspend', '定时停止：挂起');
      case 'ohos.p1.msg_snapshot_failed':
        return L10n.pick(language, 'Snapshot failed', '获取快照失败');
      case 'ohos.p1.msg_tracks_unsupported':
        return L10n.pick(language, 'Audio/subtitle track selection is not supported by this backend', '此后端不支持音频/字幕轨道选择');
      case 'ohos.p1.msg_url_empty':
        return L10n.pick(language, 'Enter a media URL', '请输入媒体 URL');
      case 'ohos.p1.msg_url_invalid':
        return L10n.pick(language, 'Invalid media URL', '媒体 URL 无效');
      case 'ohos.p1.msg_url_network_disabled':
        return L10n.pick(language, 'Network playback is unavailable (INTERNET permission or capability is disabled)', '网络播放不可用（INTERNET 权限或能力已禁用）');
      case 'ohos.p1.msg_url_unsupported_scheme':
        return L10n.pick(language, 'Only file://, http:// and https:// URLs are supported', '仅支持 file://、http:// 和 https:// URL');
      case 'ohos.p1.msg_window_failed':
        return L10n.pick(language, 'Window operation failed', '窗口操作失败');
      case 'ohos.p1.msg_window_unavailable':
        return L10n.pick(language, 'Window is unavailable', '窗口不可用');
      case 'ohos.p1.muted_suffix':
        return L10n.pick(language, ' (muted)', '（已静音）');
      case 'ohos.p1.no_media':
        return L10n.pick(language, 'No media', '无媒体');
      case 'ohos.p1.orientation_landscape':
        return L10n.pick(language, 'Landscape', '横屏');
      case 'ohos.p1.orientation_portrait':
        return L10n.pick(language, 'Portrait', '竖屏');
      case 'ohos.p1.repeat_all':
        return L10n.pick(language, 'Repeat all', '列表循环');
      case 'ohos.p1.repeat_one':
        return L10n.pick(language, 'Repeat one', '单曲循环');
      case 'ohos.p1.track_fallback':
        return L10n.pick(language, 'Track', '轨道');
      case 'ohos.p1.track_unsupported':
        return L10n.pick(language, 'Unsupported', '不支持');
      case 'ohos.p1.url_placeholder':
        return L10n.pick(language, 'http(s):// or file:// URL', 'http(s):// 或 file:// URL');
      case 'ohos.subtitle.use':
        return L10n.pick(language, 'Use', '使用');
      case 'ohos.subtitle.active':
        return L10n.pick(language, 'Active subtitle', '当前字幕');
      case 'ohos.subtitle.applyStyle':
        return L10n.pick(language, 'Apply subtitle style', '应用字幕样式');
      case 'ohos.subtitle.unsupportedFormat':
        return L10n.pick(language, 'Unsupported subtitle format (use .srt, .vtt, .ass or .ssa)', '不支持的字幕格式（请使用 .srt、.vtt、.ass 或 .ssa）');
      case 'ohos.shortcuts.show':
        return L10n.pick(language, 'Show shortcuts', '显示快捷键');
      case 'ohos.shortcuts.hide':
        return L10n.pick(language, 'Hide shortcuts', '隐藏快捷键');
      case 'ohos.shortcut.focusNext':
        return L10n.pick(language, 'Focus Next Control', '聚焦下一个控件');
      case 'ohos.platform.limitations':
        return L10n.pick(language, 'Platform limitations', '平台限制');
      case 'ImportMedia':
        return L10n.pick(language, 'Import Media…', '导入媒体…');
      case 'ImportComplete':
        return L10n.pick(language, 'Imported media into the library folder', '已将媒体导入媒体库文件夹');
      case 'ImportFailed':
        return L10n.pick(language, 'Failed to import media into the library folder', '导入媒体到媒体库文件夹失败');
      case 'ScanFailed':
        return L10n.pick(language, 'Library scan failed', '媒体库扫描失败');
      case 'Remove':
        return L10n.pick(language, 'Remove', '移除');
      case 'Delete':
        return L10n.pick(language, 'Delete', '删除');
      case 'NoCurrentMedia':
        return L10n.pick(language, 'Open media first', '请先打开媒体');
      case 'AddCurrent':
        return L10n.pick(language, 'Add Current', '添加当前项');
      case 'UnsupportedM3u':
        return L10n.pick(language, 'Choose an .m3u or .m3u8 playlist', '请选择 .m3u 或 .m3u8 播放列表');
      case 'PlaylistImportFailed':
        return L10n.pick(language, 'Failed to import playlist', '导入播放列表失败');
      case 'Save':
        return L10n.pick(language, 'Save', '保存');
      case 'ExportFailed':
        return L10n.pick(language, 'Export failed: {0}', '导出失败：{0}');
      case 'SmartPlaylistNew':
        return L10n.pick(language, 'New Smart Playlist', '新建智能播放列表');
      case 'SmartPlaylistEditTitle':
        return L10n.pick(language, 'Edit Smart Playlist', '编辑智能播放列表');
      case 'SmartPlaylistCreateHint':
        return L10n.pick(language, 'Filter the library with dynamic rules.', '使用动态规则筛选媒体库。');
      case 'SmartPlaylistEditHint':
        return L10n.pick(language, 'Update the rules for this smart playlist.', '更新此智能播放列表的规则。');
      case 'SmartPlaylistNamePlaceholder':
        return L10n.pick(language, 'Smart playlist name', '智能播放列表名称');
      case 'SmartPlaylistQueryPlaceholder':
        return L10n.pick(language, 'Search title, artist, album or URI', '搜索标题、艺术家、专辑或 URI');
      case 'SmartPlaylistTagPlaceholder':
        return L10n.pick(language, 'Comma-separated tags (optional)', '标签（逗号分隔，可选）');
      case 'SmartPlaylistMediaKindLabel':
        return L10n.pick(language, 'Media kind', '媒体类型');
      case 'SmartPlaylistMediaAny':
        return L10n.pick(language, 'Any', '任意');
      case 'SmartPlaylistMediaVideo':
        return L10n.pick(language, 'Video', '视频');
      case 'SmartPlaylistMediaAudio':
        return L10n.pick(language, 'Audio', '音频');
      case 'SmartPlaylistWatchedLabel':
        return L10n.pick(language, 'Watched state', '观看状态');
      case 'SmartPlaylistWatchedAny':
        return L10n.pick(language, 'Any', '任意');
      case 'SmartPlaylistWatchedWatched':
        return L10n.pick(language, 'Watched', '已观看');
      case 'SmartPlaylistWatchedUnwatched':
        return L10n.pick(language, 'Unwatched', '未观看');
      case 'SmartPlaylistResumeLabel':
        return L10n.pick(language, 'Resume state', '续播状态');
      case 'SmartPlaylistResumeAny':
        return L10n.pick(language, 'Any', '任意');
      case 'SmartPlaylistResumeInProgress':
        return L10n.pick(language, 'In progress', '进行中');
      case 'SmartPlaylistResumeNotInProgress':
        return L10n.pick(language, 'Not in progress', '未在进行中');
      case 'SmartPlaylistSortLabel':
        return L10n.pick(language, 'Sort', '排序');
      case 'SmartPlaylistSortRecentlyAdded':
        return L10n.pick(language, 'Recently Added', '最近添加');
      case 'SmartPlaylistSortMostPlayed':
        return L10n.pick(language, 'Most Played', '播放最多');
      case 'SmartPlaylistSortTitle':
        return L10n.pick(language, 'Title', '标题');
      case 'SmartPlaylistSortDuration':
        return L10n.pick(language, 'Duration', '时长');
      case 'SmartPlaylistLimitLabel':
        return L10n.pick(language, 'Item limit (1–500)', '项目上限（1–500）');
      case 'SmartPlaylistNameEmpty':
        return L10n.pick(language, 'Smart playlist name cannot be empty', '智能播放列表名称不能为空');
      case 'InfoTags':
        return L10n.pick(language, 'Tags', '标签');
      case 'QueueReverse':
        return L10n.pick(language, 'Reverse', '反转');
      case 'QueueDeduplicate':
        return L10n.pick(language, 'Deduplicate', '去重');
      case 'OsdError':
        return L10n.pick(language, 'Error: {0}', '错误：{0}');
      case 'OsdQueueSorted':
        return L10n.pick(language, 'Queue sorted: {0}', '队列已排序：{0}');
      case 'OsdQueueSortTitleAsc':
        return L10n.pick(language, 'A–Z', 'A–Z');
      case 'OsdQueueSortTitleDesc':
        return L10n.pick(language, 'Z–A', 'Z–A');
      case 'OsdQueueSortDurationAsc':
        return L10n.pick(language, 'duration ascending', '按时长升序');
      case 'OsdQueueSortDurationDesc':
        return L10n.pick(language, 'duration descending', '按时长降序');
      case 'OsdQueueReversed':
        return L10n.pick(language, 'Queue reversed', '队列已反转');
      case 'OsdQueueDuplicatesRemovedOne':
        return L10n.pick(language, 'Removed 1 duplicate queue item', '已移除 1 个重复的队列项目');
      case 'OsdQueueDuplicatesRemovedMany':
        return L10n.pick(language, 'Removed {0} duplicate queue items', '已移除 {0} 个重复的队列项目');
      case 'OsdFavoriteAdded':
        return L10n.pick(language, 'Added to favorites', '已添加到收藏');
      case 'OsdFavoriteRemoved':
        return L10n.pick(language, 'Removed from favorites', '已从收藏中移除');
      case 'OsdFavoriteUpdateFailed':
        return L10n.pick(language, 'Failed to update favorites: {0}', '更新收藏失败：{0}');
      case 'OsdLibraryFolderAdded':
        return L10n.pick(language, 'Library folder added', '已添加媒体库文件夹');
      case 'OsdLibraryFolderRemoved':
        return L10n.pick(language, 'Library folder removed', '已移除媒体库文件夹');
      case 'OsdLibraryFolderAddFailed':
        return L10n.pick(language, 'Failed to add library folder: {0}', '添加媒体库文件夹失败：{0}');
      case 'OsdLibraryFolderRemoveFailed':
        return L10n.pick(language, 'Failed to remove library folder: {0}', '移除媒体库文件夹失败：{0}');
      case 'OsdLibraryScanComplete':
        return L10n.pick(language, 'Library scan complete: {0} items', '媒体库扫描完成：{0} 个项目');
      case 'OsdLibraryScanFailed':
        return L10n.pick(language, 'Failed to update library: {0}', '更新媒体库失败：{0}');
      case 'OsdNotAFolder':
        return L10n.pick(language, 'Not a folder: {0}', '不是文件夹：{0}');
      case 'OsdInvalidPlaylistName':
        return L10n.pick(language, 'Invalid playlist name', '无效的播放列表名称');
      case 'OsdPlaylistAlreadyExists':
        return L10n.pick(language, 'Playlist already exists: {0}', '播放列表已存在：{0}');
      case 'OsdPlaylistCreateFailed':
        return L10n.pick(language, 'Failed to create playlist: {0}', '创建播放列表失败：{0}');
      case 'OsdPlaylistCreated':
        return L10n.pick(language, 'Playlist created: {0}', '已创建播放列表：{0}');
      case 'OsdPlaylistSaveFailed':
        return L10n.pick(language, 'Failed to save playlist: {0}', '保存播放列表失败：{0}');
      case 'OsdPlaylistSaved':
        return L10n.pick(language, 'Saved playlist: {0}', '已保存播放列表：{0}');
      case 'OsdNothingPlaying':
        return L10n.pick(language, 'Nothing is playing', '当前没有正在播放的内容');
      case 'OsdPlaylistItemAdded':
        return L10n.pick(language, 'Added to playlist', '已添加到播放列表');
      case 'OsdPlaylistUpdateFailed':
        return L10n.pick(language, 'Failed to update playlist: {0}', '更新播放列表失败：{0}');
      case 'OsdPlaylistEmpty':
        return L10n.pick(language, 'Playlist is empty', '播放列表为空');
      case 'OsdSmartPlaylistEmpty':
        return L10n.pick(language, 'Smart playlist is empty', '智能播放列表为空');
      case 'OsdSmartPlaylistNameEmpty':
        return L10n.pick(language, 'Smart playlist name cannot be empty', '智能播放列表名称不能为空');
      case 'OsdSmartPlaylistAlreadyExists':
        return L10n.pick(language, 'Smart playlist already exists: {0}', '智能播放列表已存在：{0}');
      case 'OsdSmartPlaylistInvalidLimit':
        return L10n.pick(language, 'Smart playlist limit must be between 1 and 500', '智能播放列表数量限制必须在 1 到 500 之间');
      case 'OsdSmartPlaylistInvalidDurationRange':
        return L10n.pick(language, 'Smart playlist minimum duration cannot exceed maximum duration', '智能播放列表最短时长不能大于最长时长');
      case 'OsdSmartPlaylistInvalidAddedWithin':
        return L10n.pick(language, 'Smart playlist added-within days must be a positive whole number', '智能播放列表添加天数必须是正整数');
      case 'OsdSmartPlaylistCreated':
        return L10n.pick(language, 'Smart playlist created: {0}', '已创建智能播放列表：{0}');
      case 'OsdSmartPlaylistUpdated':
        return L10n.pick(language, 'Smart playlist updated: {0}', '已更新智能播放列表：{0}');
      case 'OsdSmartPlaylistCreateFailed':
        return L10n.pick(language, 'Failed to create smart playlist: {0}', '创建智能播放列表失败：{0}');
      case 'OsdSmartPlaylistUpdateFailed':
        return L10n.pick(language, 'Failed to update smart playlist: {0}', '更新智能播放列表失败：{0}');
      case 'OsdSmartPlaylistDeleted':
        return L10n.pick(language, 'Smart playlist deleted', '已删除智能播放列表');
      case 'OsdSmartPlaylistNotFound':
        return L10n.pick(language, 'Smart playlist not found', '未找到智能播放列表');
      case 'OsdSmartPlaylistDeleteFailed':
        return L10n.pick(language, 'Failed to delete smart playlist: {0}', '删除智能播放列表失败：{0}');
      case 'OsdPlaylistItemNotFound':
        return L10n.pick(language, 'Playlist item not found', '未找到播放列表项目');
      case 'OsdPlaylistLoaded':
        return L10n.pick(language, 'Loaded playlist', '已加载播放列表');
      case 'OsdPlaylistRenamed':
        return L10n.pick(language, 'Renamed playlist to {0}', '已将播放列表重命名为 {0}');
      case 'OsdPlaylistNameUnavailable':
        return L10n.pick(language, 'Playlist not found or name is reserved', '未找到播放列表或名称已被保留');
      case 'OsdPlaylistRenameFailed':
        return L10n.pick(language, 'Failed to rename playlist: {0}', '重命名播放列表失败：{0}');
      case 'OsdPlaylistDeleted':
        return L10n.pick(language, 'Playlist deleted', '已删除播放列表');
      case 'OsdPlaylistNotFound':
        return L10n.pick(language, 'Playlist not found', '未找到播放列表');
      case 'OsdPlaylistDeleteFailed':
        return L10n.pick(language, 'Failed to delete playlist: {0}', '删除播放列表失败：{0}');
      case 'OsdPlaylistItemRemoved':
        return L10n.pick(language, 'Removed from playlist', '已从播放列表中移除');
      case 'OsdPlaylistReadFailed':
        return L10n.pick(language, 'Failed to read playlist {0}: {1}', '读取播放列表 {0} 失败：{1}');
      case 'OsdPlaylistNoEntries':
        return L10n.pick(language, 'No entries found in {0}', '{0} 中没有条目');
      case 'OsdPlaylistImportedOne':
        return L10n.pick(language, 'Imported 1 playlist item', '已导入 1 个播放列表条目');
      case 'OsdPlaylistImportedMany':
        return L10n.pick(language, 'Imported {0} playlist items', '已导入 {0} 个播放列表条目');
      case 'OsdNotAMediaFile':
        return L10n.pick(language, 'Not a media file: {0}', '不是媒体文件：{0}');
      case 'OsdNoQueueDuplicates':
        return L10n.pick(language, 'No duplicate queue items found', '未发现重复的队列项目');
      case 'ohos.queue.moveUp':
        return L10n.pick(language, 'Move Up', '上移');
      case 'ohos.queue.moveDown':
        return L10n.pick(language, 'Move Down', '下移');
      default:
        return fallback;
    }
  }
}
