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

      // OHOS-local keys not present in the Prism catalog yet (requested via
      // Helm -> Prism); keep the `ohos.` namespace to avoid catalog drift.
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
      default:
        return fallback;
    }
  }
}
