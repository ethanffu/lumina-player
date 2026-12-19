/// <reference path="../types/lumina_ohos_bridge.d.ts" />
import { common } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { fileIo, fileUri, picker } from '@kit.CoreFileKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { window } from '@kit.ArkUI';
import bridge from 'liblumina_ohos_bridge.so';
import { AvPlayerHost } from '../avplayer/AvPlayerHost';
import {
  PlayerSettingsData,
  PlayerSettingsStore
} from '../common/PlayerSettings';
import { L10n } from '../common/Localization';
import {
  ACCENT_NAMES,
  DARK_SURFACE,
  LIGHT_SURFACE,
  AccentPalette,
  accentKey,
  accentPalette
} from '../common/ThemeTokens';

const DOMAIN: number = 0x0000;
const TAG: string = 'LuminaOhos';
const WIDE_LAYOUT_MIN_WIDTH_VP: number = 720;
const GRID_COLUMNS: number = 12;
const VIDEO_ASPECT_RATIO: number = 16 / 9;
const SUPPORTED_SPEEDS: number[] = [0.5, 1.0, 1.25, 1.5, 2.0];
const CONTENT_LIBRARY_ITEM_LIMIT: number = 500;
const DEFAULT_LIBRARY_FILTER: BridgeLibraryFilter = {
  kind: null,
  query: '',
  sort: 'title_asc',
  watched: null,
  tag: null,
  limit: CONTENT_LIBRARY_ITEM_LIMIT
};
const DEFAULT_LIBRARY_SCAN: BridgeLibraryScan = {
  status: 'idle',
  total_files: 0,
  scanned_files: 0,
  imported_entries: 0,
  skipped_files: 0,
  failed_files: 0,
  progress_percent: null,
  message: null,
  folder_id: null
};

interface BridgeFileDescriptor {
  fd: number;
  display_name?: string;
}

interface BridgeMediaSource {
  local_path?: string;
  uri?: string;
  file_descriptor?: BridgeFileDescriptor;
}

interface BridgeSubtitleStyle {
  font_family?: string;
  font_scale_percent?: number;
  text_color_rgb?: number;
  background_color_rgb?: number;
  background_opacity_percent?: number;
  outline_color_rgb?: number;
  outline_enabled?: boolean;
  outline_size?: number;
  bold?: boolean;
  italic?: boolean;
  alignment?: string;
  vertical_margin_percent?: number;
}

interface BridgeAppearancePayload {
  language?: string;
  theme_mode?: string;
  accent_color?: string;
  hud_opacity?: number;
  hud_auto_hide_secs?: number;
}

interface BridgeAction {
  action: string;
  source?: BridgeMediaSource;
  sources?: BridgeMediaSource[];
  url?: string;
  enqueue?: boolean;
  seconds?: number;
  delta_secs?: number;
  volume?: number;
  muted?: boolean;
  speed?: number;
  width?: number;
  height?: number;
  index?: number;
  mode?: string;
  track_id?: number | null;
  surface_id?: string | null;
  media_path?: string;
  path?: string | null;
  base_dir?: string;
  preset?: string;
  style?: BridgeSubtitleStyle;
  visible?: boolean;
  auto_load?: boolean;
  delay_secs?: number;
  codepage?: string;
  language?: string;
  theme_mode?: string;
  accent_color?: string;
  hud_opacity?: number;
  hud_auto_hide_secs?: number;
  id?: string | number;
  folder_id?: number | null;
  filter?: BridgeLibraryFilter;
  uri?: string;
  title?: string;
  media_kind?: string | null;
  tag?: string;
  playlist_id?: number;
  position?: number;
  name?: string;
  overwrite?: boolean;
  query?: string;
  kind?: string;
  sort_by?: string;
  from?: number;
  to?: number;
  draft?: BridgeCustomSmartPlaylistDraft;
}

interface BridgeLibraryFilter {
  kind: string | null;
  query: string;
  sort: string;
  watched: boolean | null;
  tag: string | null;
  limit: number;
}

interface BridgeLibraryFolder {
  id: number;
  path: string;
  added_at: number;
  last_scanned_at?: number | null;
  item_count: number;
}

interface BridgeLibraryResume {
  position_secs: number;
  duration_secs: number;
  progress_percent?: number | null;
  resumable: boolean;
  updated_at?: number | null;
  watched: boolean;
}

interface BridgeLibraryThumbnail {
  width: number;
  height: number;
  bucket_width_secs: number;
  available: boolean;
}

interface BridgeLibraryProbe {
  duration_secs?: number | null;
  video_width?: number | null;
  video_height?: number | null;
  metadata_empty: boolean;
}

interface BridgeLibraryItem {
  id: number;
  folder_id: number;
  uri: string;
  title: string;
  artist?: string | null;
  album?: string | null;
  media_kind: string;
  duration_secs?: number | null;
  video_width?: number | null;
  video_height?: number | null;
  file_size?: number | null;
  modified_at?: number | null;
  scanned_at: number;
  tags: string[];
  favorite: boolean;
  resume: BridgeLibraryResume;
  thumbnail: BridgeLibraryThumbnail;
  probe: BridgeLibraryProbe;
}

interface BridgeHistoryEntry {
  uri: string;
  title: string;
  duration_secs: number;
  position_secs: number;
  progress_percent?: number | null;
  resumable: boolean;
  watched: boolean;
  audio_track?: number | null;
  subtitle_track?: number | null;
  secondary_subtitle_track?: number | null;
  play_count: number;
  updated_at: number;
  media_kind?: string | null;
}

interface BridgeSavedPlaylistItem {
  uri: string;
  title: string;
  duration_secs?: number | null;
  start_secs?: number | null;
  end_secs?: number | null;
}

interface BridgeSavedPlaylist {
  id: number;
  name: string;
  item_count: number;
  updated_at: number;
  items: BridgeSavedPlaylistItem[];
}

interface BridgeFavorite {
  uri: string;
  title: string;
  media_kind: string;
  added_at: number;
}

interface BridgeMediaTag {
  uri: string;
  tags: string[];
}

interface BridgeGlobalSearchHit {
  kind: string;
  category_key: string;
  title: string;
  uri: string;
  subtitle: string;
  playlist_id?: number | null;
  media_kind?: string | null;
  duration_secs?: number | null;
  source?: BridgeMediaSource | null;
}

interface BridgeSmartPlaylist {
  kind: string;
  name_key: string;
  item_count: number;
}

interface BridgeCustomSmartPlaylistDraft {
  name: string;
  media_kind: string;
  query: string;
  tag: string;
  excluded_tags: string;
  require_all_tags: boolean;
  watched: string;
  resume: string;
  min_play_count: number | null;
  min_duration_secs: number | null;
  max_duration_secs: number | null;
  added_within_days: number | null;
  sort: string;
  limit: number;
  folder_ids: number[];
  folder_scope: string;
}

interface BridgeCustomSmartPlaylist {
  id: number;
  name: string;
  item_count?: number;
  media_kind?: string;
  query?: string;
  tag?: string;
  excluded_tags?: string;
  require_all_tags?: boolean;
  watched?: string;
  resume?: string;
  min_play_count?: number | null;
  min_duration_secs?: number | null;
  max_duration_secs?: number | null;
  added_within_days?: number | null;
  sort?: string;
  limit?: number;
  folder_ids?: number[];
  folder_scope?: string;
}

interface BridgeDispatchOutcome {
  ok: boolean;
  events: BridgeEventPayload[];
}

interface BridgeLibraryScan {
  status: string;
  total_files: number;
  scanned_files: number;
  imported_entries: number;
  skipped_files: number;
  failed_files: number;
  progress_percent?: number | null;
  message?: string | null;
  folder_id?: number | null;
}

interface BridgeSubtitleCandidate {
  uri: string;
  display_name?: string;
  language?: string;
  format?: string;
  size_bytes?: number;
  match_score?: number;
}

interface BridgeEventPayload {
  event: string;
  kind?: string;
  text?: string | null;
  message_key?: string | null;
  message_args?: string[];
  candidates?: BridgeSubtitleCandidate[];
  start_secs?: number | null;
  end_secs?: number | null;
}

interface BridgeEventsEnvelope {
  events?: BridgeEventPayload[];
}

interface BridgeTrack {
  id: number;
  track_type?: string;
  title?: string | null;
  lang?: string | null;
  codec?: string | null;
  selected?: boolean;
  external?: boolean;
  external_filename?: string | null;
  default?: boolean;
}

interface SnapshotViewport {
  width: number;
  height: number;
}

interface SnapshotPlaylistItem {
  title: string;
  source: BridgeMediaSource;
  duration: number | null;
}

interface SnapshotPlaylist {
  items: SnapshotPlaylistItem[];
  cursor: number | null;
  repeat: string;
}

interface BridgeSubtitleCue {
  text?: string;
  start_secs?: number | null;
  end_secs?: number | null;
}

interface BridgeShortcutDefinition {
  id: string;
  chord: string;
  action: string;
  label_key: string;
}

interface BridgeSnapshot {
  status?: string;
  title?: string;
  source?: BridgeMediaSource | null;
  position?: number;
  duration?: number;
  volume?: number;
  muted?: boolean;
  speed?: number;
  buffering?: boolean;
  buffering_percent?: number | null;
  audio_tracks?: BridgeTrack[];
  subtitle_tracks?: BridgeTrack[];
  active_audio_track?: number | null;
  active_subtitle_track?: number | null;
  subtitle_visible?: boolean;
  subtitle_delay?: number;
  subtitle_codepage?: string;
  subtitle_auto_load?: boolean;
  subtitle_style?: BridgeSubtitleStyle;
  active_subtitle_cue?: BridgeSubtitleCue | null;
  subtitle_candidates?: BridgeSubtitleCandidate[];
  shortcuts?: BridgeShortcutDefinition[];
  appearance?: BridgeAppearancePayload;
  chapters?: Object[];
  current_chapter?: number | null;
  hwdec_requested?: string;
  hwdec_in_use?: string | null;
  viewport?: SnapshotViewport;
  playlist?: SnapshotPlaylist;
  last_error?: string | null;
  surface_id?: string | null;
  surface_bound?: boolean;
  is_favorite?: boolean;
  library_filter?: BridgeLibraryFilter;
  library_folders?: BridgeLibraryFolder[];
  library_items?: BridgeLibraryItem[];
  library_item_match_count?: number;
  library_scan?: BridgeLibraryScan;
  history_limit?: number;
  history?: BridgeHistoryEntry[];
  continue_watching?: BridgeHistoryEntry[];
  saved_playlists?: BridgeSavedPlaylist[];
  favorites_query?: string;
  favorites?: BridgeFavorite[];
  media_tags?: BridgeMediaTag[];
  all_tags?: string[];
  global_search_query?: string;
  global_search?: BridgeGlobalSearchHit[];
  smart_playlists?: BridgeSmartPlaylist[];
  custom_smart_playlists?: BridgeCustomSmartPlaylist[];
}

interface UiCapabilitiesPayload {
  features?: string[];
  unknown_features?: string[];
  hwdec_modes?: string[];
  volume_min?: number;
  volume_max?: number;
  speed_min?: number;
  speed_max?: number;
  revision?: number;
}

interface ParityCapabilitiesPayload {
  features?: string[];
}

interface P2CapabilitiesPayload {
  mediaLibrary?: boolean;
  historyPlaylistsFavoritesSearch?: boolean;
  themesLocale?: boolean;
  backgroundAudioMiniPlayer?: boolean;
  mediaSession?: boolean;
  keyboardPointerShortcuts?: boolean;
}

interface PlatformCapabilitiesPayload {
  externalFfmpeg?: boolean;
  externalYtdlp?: boolean;
}

interface BridgeExemptionStatus {
  supported?: boolean;
  reason?: string;
  reasonKey?: string;
}

interface BridgeExemptionsPayload {
  glslShadersMpvFilters?: BridgeExemptionStatus;
  ytdlpStreamResolution?: BridgeExemptionStatus;
  ffmpegCliDependentFeatures?: BridgeExemptionStatus;
}

interface BridgeCapabilities {
  api_version?: number;
  supported_commands?: string[];
  hwdec_modes?: string[];
  volume_max_percent?: number;
  supports_network?: boolean;
  supports_fd?: boolean;
  supports_surface?: boolean;
  supports_track_select?: boolean;
  supports_external_subtitle?: boolean;
  supports_screenshot?: boolean;
  supports_ab_loop?: boolean;
  uiCapabilities?: UiCapabilitiesPayload;
  parityCapabilities?: ParityCapabilitiesPayload;
  p2Capabilities?: P2CapabilitiesPayload;
  platformCapabilities?: PlatformCapabilitiesPayload;
  exemptions?: BridgeExemptionsPayload;
}

interface UiPlaylistItem {
  key: string;
  index: number;
  title: string;
  detail: string;
  isCurrent: boolean;
}

interface UriValidationResult {
  ok: boolean;
  errorKey: string;
}

interface UiSubtitleItem {
  key: string;
  uri: string;
  title: string;
  detail: string;
}

const FALLBACK_SHORTCUTS: BridgeShortcutDefinition[] = [
  { id: 'play_pause', chord: 'space', action: 'toggle_pause', label_key: 'ActionPlayPause' },
  { id: 'seek_backward', chord: 'left', action: 'seek_relative', label_key: 'ActionSeekBackward' },
  { id: 'seek_forward', chord: 'right', action: 'seek_relative', label_key: 'ActionSeekForward' },
  { id: 'volume_up', chord: 'up', action: 'set_volume', label_key: 'ActionVolumeUp' },
  { id: 'volume_down', chord: 'down', action: 'set_volume', label_key: 'ActionVolumeDown' },
  { id: 'mute', chord: 'm', action: 'set_muted', label_key: 'ActionMute' },
  { id: 'speed_down', chord: '[', action: 'set_speed', label_key: 'ActionSpeedDown' },
  { id: 'speed_up', chord: ']', action: 'set_speed', label_key: 'ActionSpeedUp' },
  { id: 'speed_reset', chord: 'backspace', action: 'set_speed', label_key: 'ActionSpeedReset' },
  { id: 'toggle_fullscreen', chord: 'f', action: 'toggle_fullscreen', label_key: 'ActionFullscreen' },
  { id: 'exit_fullscreen', chord: 'escape/back', action: 'exit_fullscreen', label_key: 'ActionExitFullscreen' },
  { id: 'rotate_orientation', chord: 'r', action: 'rotate_orientation', label_key: 'Rotate' },
  { id: 'next_track', chord: 'n', action: 'next_track', label_key: 'ActionNext' },
  { id: 'previous_track', chord: 'p', action: 'previous_track', label_key: 'ActionPrevious' },
  { id: 'cycle_subtitle', chord: 'v', action: 'cycle_subtitle_track', label_key: 'ActionCycleSubtitle' },
  { id: 'toggle_subtitles', chord: 'u', action: 'toggle_subtitle_visibility', label_key: 'ActionToggleSubVisibility' },
  { id: 'cycle_audio', chord: 'a', action: 'cycle_audio_track', label_key: 'ActionCycleAudio' },
  { id: 'focus_next', chord: 'tab', action: 'focus_next', label_key: 'ohos.shortcut.focusNext' }
];

const FOCUS_IDS: string[] = [
  'lumina_focus_open',
  'lumina_focus_play',
  'lumina_focus_seek_back',
  'lumina_focus_seek_forward',
  'lumina_focus_fullscreen',
  'lumina_focus_discover',
  'lumina_focus_load_subtitle',
  'lumina_focus_theme_system',
  'lumina_focus_theme_dark',
  'lumina_focus_theme_light'
];

class LuminaSurfaceController extends XComponentController {
  private host: AvPlayerHost;
  onSurfaceBound: ((surfaceId: string) => void) | undefined = undefined;
  onSurfaceCleared: ((surfaceId: string) => void) | undefined = undefined;

  constructor(host: AvPlayerHost) {
    super();
    this.host = host;
  }

  onSurfaceCreated(surfaceId: string): void {
    this.host.setSurface(surfaceId);
    if (this.onSurfaceBound !== undefined) {
      this.onSurfaceBound(surfaceId);
    }
  }

  onSurfaceChanged(surfaceId: string, rect: SurfaceRect): void {
    void rect;
    this.host.setSurface(surfaceId);
    if (this.onSurfaceBound !== undefined) {
      this.onSurfaceBound(surfaceId);
    }
  }

  onSurfaceDestroyed(surfaceId: string): void {
    this.host.clearSurface(surfaceId);
    if (this.onSurfaceCleared !== undefined) {
      this.onSurfaceCleared(surfaceId);
    }
  }
}

@Entry
@Component
struct Index {
  private host: AvPlayerHost = new AvPlayerHost();
  private settingsStore: PlayerSettingsStore = new PlayerSettingsStore();
  private surfaceController: LuminaSurfaceController = new LuminaSurfaceController(this.host);
  private eventTimer: number = -1;
  private snapshotTimer: number = -1;
  private active: boolean = false;
  private lastViewportWidth: number = 0;
  private lastViewportHeight: number = 0;
  private lastReportedSurfaceId: string = '';
  private orientationStep: number = 0;
  private focusIndex: number = -1;
  private uiFeatures: string[] = [];
  private parityFeatures: string[] = [];
  private unknownFeatures: string[] = [];
  private p2ThemesLocale: boolean = false;
  private p2Shortcuts: boolean = false;
  private subtitleStyleDirty: boolean = false;
  private textInputFocused: boolean = false;
  private pickerActive: boolean = false;

  @State isWideLayout: boolean = false;
  @State status: string = 'idle';
  @State statusLabel: string = 'Idle';
  @State title: string = 'No media';
  @State positionText: string = '00:00 / 00:00';
  @State positionSecs: number = 0;
  @State durationSecs: number = 0;
  @State seekValue: number = 0;
  @State isSeeking: boolean = false;
  @State volume: number = 100;
  @State volumeText: string = '100%';
  @State muted: boolean = false;
  @State speed: number = 1.0;
  @State speedText: string = '1x';
  @State buffering: boolean = false;
  @State bufferingText: string = '';
  @State playlistText: string = '0 items';
  @State playlistItems: UiPlaylistItem[] = [];
  @State repeatMode: string = 'off';
  @State repeatText: string = 'Off';
  @State message: string = '';
  @State bridgeInfo: string = '';
  @State urlInput: string = '';
  @State networkSupported: boolean = false;
  @State trackSelectSupported: boolean = false;
  @State capabilitiesLoaded: boolean = false;
  @State networkNoticeText: string = '';
  @State trackNoticeText: string = '';
  @State audioTrackText: string = 'Default';
  @State subtitleTrackText: string = 'Off';
  @State audioTrackCount: number = 0;
  @State subtitleTrackCount: number = 0;
  @State isFullscreen: boolean = false;
  @State orientationLabel: string = 'Auto';
  @State currentSource: BridgeMediaSource | null = null;
  @State language: string = 'system';
  @State themeMode: string = 'system';
  @State accentColor: string = 'sky';
  @State subtitleScalePercent: number = 100;
  @State subtitlePos: number = 100;
  @State subtitleColorHex: string = '#FFFFFF';
  @State subtitleOutlineEnabled: boolean = true;
  @State subtitleOutlineSize: number = 2.5;
  @State subtitleOutlineColorHex: string = '#000000';
  @State subtitleBgOpacityPercent: number = 0;
  @State subtitleBold: boolean = false;
  @State subtitleAutoLoad: boolean = true;
  @State subtitleDelaySecs: number = 0;
  @State subtitleVisible: boolean = true;
  @State subtitleCandidates: BridgeSubtitleCandidate[] = [];
  @State activeSubtitleCueText: string = '';
  @State subtitleDiscoverySupported: boolean = false;
  @State subtitleStyleSupported: boolean = false;
  @State themesLocaleSupported: boolean = false;
  @State shortcutsSupported: boolean = false;
  @State platformExternalFfmpeg: boolean = false;
  @State platformExternalYtdlp: boolean = false;
  @State exemptionNote: string = '';
  @State shortcutsHelpVisible: boolean = true;
  @State shortcutHelp: BridgeShortcutDefinition[] = FALLBACK_SHORTCUTS;
  @State subtitleNoticeText: string = '';
  @State activeSubtitlePath: string = '';
  // P2 media library / history / playlists / favorites / search state.
  @State librarySupported: boolean = false;
  @State historySupported: boolean = false;
  @State playlistsSupported: boolean = false;
  @State favoriteSupported: boolean = false;
  @State searchSupported: boolean = false;
  @State contentTab: string = 'library';
  @State libraryFolders: BridgeLibraryFolder[] = [];
  @State libraryItems: BridgeLibraryItem[] = [];
  @State libraryMatchCount: number = 0;
  @State libraryScan: BridgeLibraryScan = DEFAULT_LIBRARY_SCAN;
  @State libraryKindFilter: string = 'all';
  @State librarySort: string = 'title_asc';
  @State libraryWatchedFilter: string = 'all';
  @State libraryTagFilter: string = '';
  @State libraryQueryInput: string = '';
  @State libraryTagInput: string = '';
  @State libraryViewMode: string = 'grid';
  @State historyEntries: BridgeHistoryEntry[] = [];
  @State continueWatching: BridgeHistoryEntry[] = [];
  @State historyClearArmed: boolean = false;
  @State savedPlaylists: BridgeSavedPlaylist[] = [];
  @State smartPlaylists: BridgeSmartPlaylist[] = [];
  @State customSmartPlaylists: BridgeCustomSmartPlaylist[] = [];
  @State smartEditorVisible: boolean = false;
  @State smartEditId: number = -1;
  @State smartNameInput: string = '';
  @State smartQueryInput: string = '';
  @State smartTagInput: string = '';
  @State smartLimitInput: string = '50';
  @State smartMediaKind: string = 'any';
  @State smartWatched: string = 'any';
  @State smartResume: string = 'any';
  @State smartSort: string = 'recently_added';
  @State playlistNameInput: string = '';
  @State renamePlaylistId: number = -1;
  @State overwritePlaylistOnSave: boolean = false;
  @State favoritesList: BridgeFavorite[] = [];
  @State favoritesQueryInput: string = '';
  @State allTags: string[] = [];
  @State mediaTags: BridgeMediaTag[] = [];
  @State globalSearchHits: BridgeGlobalSearchHit[] = [];
  @State globalSearchQuery: string = '';
  @State searchQueryInput: string = '';
  @State isFavorite: boolean = false;
  @State currentUri: string = '';

  aboutToAppear(): void {
    this.active = true;
    this.title = this.l10n('ohos.p1.no_media', 'No media');
    this.statusLabel = this.statusText('idle');
    this.repeatText = this.repeatTextFor('off');
    this.orientationLabel = this.orientationLabelForStep();
    this.audioTrackText = this.l10n('Default', 'Default');
    this.subtitleTrackText = this.l10n('Off', 'Off');
    this.surfaceController.onSurfaceBound = (surfaceId: string): void => {
      this.handleSurfaceBound(surfaceId);
    };
    this.surfaceController.onSurfaceCleared = (surfaceId: string): void => {
      this.handleSurfaceCleared(surfaceId);
    };
    this.refreshBridgeInfo();
    this.loadCapabilities();
    this.host.start();
    this.restoreSettings();
    this.dispatchQuiet({ action: 'restore_saved_queue' });
    this.eventTimer = setInterval(() => {
      this.pollBridgeEvents();
    }, 100);
    this.snapshotTimer = setInterval(() => {
      this.refreshSnapshot();
    }, 250);
    this.refreshSnapshot();
  }

  aboutToDisappear(): void {
    this.active = false;
    this.saveSettings();
    if (this.eventTimer !== -1) {
      clearInterval(this.eventTimer);
      this.eventTimer = -1;
    }
    if (this.snapshotTimer !== -1) {
      clearInterval(this.snapshotTimer);
      this.snapshotTimer = -1;
    }
    this.host.dispose();
  }

  private areaLengthToVp(value: Length): number {
    let numeric: number = 0;
    if (typeof value === 'number') {
      numeric = value;
    } else {
      numeric = parseFloat(value.toString());
    }
    if (!Number.isFinite(numeric) || numeric < 0) {
      return 0;
    }
    return Math.round(numeric);
  }

  private handleRootAreaChange(oldArea: Area, newArea: Area): void {
    void oldArea;
    const width: number = this.areaLengthToVp(newArea.width);
    const height: number = this.areaLengthToVp(newArea.height);
    if (width <= 0 || height <= 0) {
      return;
    }
    const nextWide: boolean = width >= WIDE_LAYOUT_MIN_WIDTH_VP;
    if (nextWide !== this.isWideLayout) {
      this.isWideLayout = nextWide;
    }
    this.reportViewport(width, height);
  }

  private reportViewport(width: number, height: number): void {
    const roundedWidth: number = Math.round(width);
    const roundedHeight: number = Math.round(height);
    if (roundedWidth <= 0 || roundedHeight <= 0) {
      return;
    }
    if (roundedWidth === this.lastViewportWidth && roundedHeight === this.lastViewportHeight) {
      return;
    }
    try {
      const action: BridgeAction = {
        action: 'resize_viewport',
        width: roundedWidth,
        height: roundedHeight
      };
      bridge.dispatch(JSON.stringify(action));
      this.lastViewportWidth = roundedWidth;
      this.lastViewportHeight = roundedHeight;
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'resize_viewport dispatch failed: %{public}s', e.message);
    }
  }

  private getString(res: Resource, fallback: string): string {
    try {
      const context = this.getUIContext().getHostContext();
      if (context !== undefined) {
        return context.resourceManager.getStringSync(res.id);
      }
      return fallback;
    } catch (err) {
      return fallback;
    }
  }

  private getAbilityContext(): common.UIAbilityContext | undefined {
    const context = this.getUIContext().getHostContext();
    if (context === undefined) {
      return undefined;
    }
    return context as common.UIAbilityContext;
  }

  private effectiveLanguage(): string {
    if (this.language === 'zh_cn') {
      return 'zh_cn';
    }
    if (this.language === 'en') {
      return 'en';
    }
    const probe: string = this.getString($r('app.string.locale_probe'), 'en').toLowerCase();
    return probe.startsWith('zh') ? 'zh_cn' : 'en';
  }

  private l10n(keyId: string, fallback: string): string {
    return L10n.text(keyId, this.effectiveLanguage(), fallback);
  }

  private pageBackgroundColor(): ResourceColor {
    if (this.themeMode === 'dark') {
      return DARK_SURFACE.page;
    }
    if (this.themeMode === 'light') {
      return LIGHT_SURFACE.page;
    }
    return $r('app.color.page_background');
  }

  private cardBackgroundColor(): ResourceColor {
    if (this.themeMode === 'dark') {
      return DARK_SURFACE.card;
    }
    if (this.themeMode === 'light') {
      return LIGHT_SURFACE.card;
    }
    return $r('app.color.card_background');
  }

  private primaryTextColor(): ResourceColor {
    if (this.themeMode === 'dark') {
      return DARK_SURFACE.primaryText;
    }
    if (this.themeMode === 'light') {
      return LIGHT_SURFACE.primaryText;
    }
    return $r('app.color.primary_text');
  }

  private secondaryTextColor(): ResourceColor {
    if (this.themeMode === 'dark') {
      return DARK_SURFACE.secondaryText;
    }
    if (this.themeMode === 'light') {
      return LIGHT_SURFACE.secondaryText;
    }
    return $r('app.color.secondary_text');
  }

  private warningTextColor(): ResourceColor {
    if (this.themeMode === 'dark') {
      return DARK_SURFACE.warningText;
    }
    if (this.themeMode === 'light') {
      return LIGHT_SURFACE.warningText;
    }
    return $r('app.color.warning_text');
  }

  private accent(): AccentPalette {
    return accentPalette(this.accentColor);
  }

  private accentSolid(): string {
    return this.accent().solid;
  }

  private accentSoft(): string {
    return this.accent().softBg;
  }

  private accentBorder(): string {
    return this.accent().border;
  }

  private pad2(value: number): string {
    const clamped: number = Math.max(0, Math.min(255, Math.round(value)));
    const hex: string = clamped.toString(16).toUpperCase();
    return hex.length < 2 ? '0' + hex : hex;
  }

  private rgbToHex(rgb: number): string {
    const value: number = Number.isFinite(rgb) ? Math.floor(rgb) & 0xFFFFFF : 0xFFFFFF;
    return '#' + this.pad2((value >> 16) & 0xFF) + this.pad2((value >> 8) & 0xFF) + this.pad2(value & 0xFF);
  }

  private normalizeHex6(raw: string, fallback: string): string {
    let value: string = raw.trim();
    if (value.charAt(0) === '#') {
      value = value.substring(1);
    }
    if (value.length === 8) {
      value = value.substring(2);
    }
    if (value.length === 3) {
      const r: string = value.charAt(0);
      const g: string = value.charAt(1);
      const b: string = value.charAt(2);
      value = r + r + g + g + b + b;
    }
    if (value.length !== 6) {
      return fallback;
    }
    for (let i = 0; i < 6; i++) {
      const ch: string = value.charAt(i).toLowerCase();
      const isDigit: boolean = ch >= '0' && ch <= '9';
      const isHex: boolean = ch >= 'a' && ch <= 'f';
      if (!isDigit && !isHex) {
        return fallback;
      }
    }
    return ('#' + value).toUpperCase();
  }

  private hexToRgb(raw: string, fallback: number): number {
    const normalized: string = this.normalizeHex6(raw, '');
    if (normalized.length !== 7) {
      return fallback;
    }
    let value: number = 0;
    for (let i = 1; i < normalized.length; i++) {
      const code: number = normalized.charCodeAt(i);
      let digit: number = 0;
      if (code >= 48 && code <= 57) {
        digit = code - 48;
      } else if (code >= 65 && code <= 70) {
        digit = code - 55;
      } else {
        return fallback;
      }
      value = value * 16 + digit;
    }
    return value & 0xFFFFFF;
  }

  private subtitlePosFromStyle(style: BridgeSubtitleStyle): number {
    const alignment: string = style.alignment !== undefined ? style.alignment : 'bottom';
    const rawMargin: number = style.vertical_margin_percent !== undefined ? style.vertical_margin_percent : 5;
    const margin: number = Number.isFinite(rawMargin) ? Math.min(50, Math.max(0, rawMargin)) : 5;
    if (alignment === 'middle') {
      return 50;
    }
    if (alignment === 'top') {
      return Math.round(Math.min(100, Math.max(0, margin * 2)));
    }
    return Math.round(Math.min(100, Math.max(0, 100 - margin * 2)));
  }

  private styleFromUi(): BridgeSubtitleStyle {
    let alignment: string = 'bottom';
    let margin: number = 0;
    if (this.subtitlePos === 50) {
      alignment = 'middle';
      margin = 0;
    } else if (this.subtitlePos < 50) {
      alignment = 'top';
      margin = this.subtitlePos * 0.5;
    } else {
      alignment = 'bottom';
      margin = (100 - this.subtitlePos) * 0.5;
    }
    const style: BridgeSubtitleStyle = {
      font_family: 'Noto Sans CJK SC',
      font_scale_percent: this.subtitleScalePercent,
      text_color_rgb: this.hexToRgb(this.subtitleColorHex, 0xFFFFFF),
      background_color_rgb: 0,
      background_opacity_percent: this.subtitleBgOpacityPercent,
      outline_color_rgb: this.hexToRgb(this.subtitleOutlineColorHex, 0x000000),
      outline_enabled: this.subtitleOutlineEnabled,
      outline_size: this.subtitleOutlineSize,
      bold: this.subtitleBold,
      italic: false,
      alignment: alignment,
      vertical_margin_percent: margin
    };
    return style;
  }

  private applySubtitleStyleFromSnapshot(style: BridgeSubtitleStyle): void {
    if (style.font_scale_percent !== undefined && Number.isFinite(style.font_scale_percent)) {
      this.subtitleScalePercent = Math.min(250, Math.max(50, Math.round(style.font_scale_percent)));
    }
    if (style.text_color_rgb !== undefined && Number.isFinite(style.text_color_rgb)) {
      this.subtitleColorHex = this.rgbToHex(style.text_color_rgb);
    }
    if (style.background_opacity_percent !== undefined && Number.isFinite(style.background_opacity_percent)) {
      this.subtitleBgOpacityPercent = Math.min(100, Math.max(0, Math.round(style.background_opacity_percent)));
    }
    if (style.outline_color_rgb !== undefined && Number.isFinite(style.outline_color_rgb)) {
      this.subtitleOutlineColorHex = this.rgbToHex(style.outline_color_rgb);
    }
    if (style.outline_enabled !== undefined) {
      this.subtitleOutlineEnabled = style.outline_enabled;
    }
    if (style.outline_size !== undefined && Number.isFinite(style.outline_size)) {
      this.subtitleOutlineSize = Math.min(6, Math.max(0, style.outline_size));
    }
    if (style.bold !== undefined) {
      this.subtitleBold = style.bold;
    }
    this.subtitlePos = this.subtitlePosFromStyle(style);
  }

  private subtitleFontSize(): number {
    return Math.max(10, Math.round(18 * (this.subtitleScalePercent / 100)));
  }

  private subtitleBottomMargin(): number {
    return Math.round(8 + (100 - this.subtitlePos) * 1.4);
  }

  private subtitleBackgroundColor(): string {
    const opacity: number = Math.min(100, Math.max(0, this.subtitleBgOpacityPercent));
    const alpha: number = Math.round(opacity * 255 / 100);
    return '#' + this.pad2(alpha) + '000000';
  }

  private currentLocalMediaPath(): string {
    const source: BridgeMediaSource | null = this.currentSource;
    if (source === null || source === undefined) {
      return '';
    }
    if (source.local_path !== undefined && source.local_path.length > 0) {
      return source.local_path;
    }
    if (source.uri !== undefined && source.uri.length > 0 && source.uri.toLowerCase().startsWith('file://')) {
      return source.uri;
    }
    return '';
  }

  private dispatchShortcut(id: string): void {
    const action: BridgeAction = { action: 'shortcut', id: id };
    this.dispatchAction(action);
    this.saveSettings();
  }

  private moveFocus(step: number): void {
    if (FOCUS_IDS.length === 0) {
      return;
    }
    this.focusIndex = (this.focusIndex + step + FOCUS_IDS.length) % FOCUS_IDS.length;
    const target: string = FOCUS_IDS[this.focusIndex];
    try {
      this.getUIContext().getFocusController().requestFocus(target);
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'requestFocus failed: %{public}s', e.message);
    }
  }

  private shortcutIdForEvent(keyText: string, keyCode: number): string {
    const text: string = keyText.toLowerCase();
    if (text === 'backspace' || keyCode === 2055) {
      return 'speed_reset';
    }
    if (text === ' ' || text === 'space' || text === 'spacebar' || keyCode === 2050 || keyCode === 85 || keyCode === 10) {
      return 'play_pause';
    }
    if (text === 'arrowleft' || text === 'left' || keyCode === 2014 || keyCode === 21) {
      return 'seek_backward';
    }
    if (text === 'arrowright' || text === 'right' || keyCode === 2015 || keyCode === 22) {
      return 'seek_forward';
    }
    if (text === 'arrowup' || text === 'up' || keyCode === 2012 || keyCode === 19 || keyCode === 16 || keyCode === 175) {
      return 'volume_up';
    }
    if (text === 'arrowdown' || text === 'down' || keyCode === 2013 || keyCode === 20 || keyCode === 17 || keyCode === 174) {
      return 'volume_down';
    }
    if (text === 'm') {
      return 'mute';
    }
    if (text === 'f') {
      return 'toggle_fullscreen';
    }
    if (text === 'escape' || text === 'esc' || text === 'back' || keyCode === 2 || keyCode === 2070) {
      return 'exit_fullscreen';
    }
    if (text === 'r') {
      return 'rotate_orientation';
    }
    if (text === 'n' || keyCode === 12 || keyCode === 87) {
      return 'next_track';
    }
    if (text === 'p' || keyCode === 13 || keyCode === 88) {
      return 'previous_track';
    }
    if (text === 'v') {
      return 'cycle_subtitle';
    }
    if (text === 'u') {
      return 'toggle_subtitles';
    }
    if (text === 'a') {
      return 'cycle_audio';
    }
    if (text === '[') {
      return 'speed_down';
    }
    if (text === ']') {
      return 'speed_up';
    }
    if (text === 'tab' || keyCode === 2049) {
      return 'focus_next';
    }
    return '';
  }

  private handleKeyEvent(event: KeyEvent): void {
    if (event.type !== KeyType.Down || !this.shortcutsSupported) {
      return;
    }
    // Ignore shortcuts while a text input or the document picker owns focus so
    // typing a URL/subtitle hex color never triggers player actions.
    if (this.textInputFocused || this.pickerActive) {
      return;
    }
    const keyText: string = event.keyText !== undefined ? event.keyText : '';
    const keyCode: number = typeof event.keyCode === 'number' ? event.keyCode : 0;
    const id: string = this.shortcutIdForEvent(keyText, keyCode);
    if (id.length === 0) {
      return;
    }
    event.stopPropagation();
    this.handleShortcutId(id);
  }

  private handleShortcutId(id: string): void {
    if (id === 'toggle_fullscreen') {
      this.toggleFullscreen();
      return;
    }
    if (id === 'exit_fullscreen') {
      if (this.shortcutsHelpVisible) {
        this.shortcutsHelpVisible = false;
        return;
      }
      if (this.isFullscreen) {
        this.toggleFullscreen();
      }
      return;
    }
    if (id === 'rotate_orientation') {
      this.cycleOrientation();
      return;
    }
    if (id === 'focus_next') {
      this.moveFocus(1);
      return;
    }
    this.dispatchShortcut(id);
  }

  private errorMessage(err: BusinessError): string {
    if (err !== undefined && err !== null && err.message !== undefined && err.message.length > 0) {
      return err.message;
    }
    return 'unknown error';
  }

  private setMessage(text: string, toast: boolean): void {
    this.message = text;
    if (toast) {
      try {
        this.getUIContext().getPromptAction().showToast({ message: text, duration: 2000 });
      } catch (err) {
        const e = err as BusinessError;
        hilog.warn(DOMAIN, TAG, 'showToast failed: %{public}s', e.message);
      }
    }
  }

  private statusText(status: string): string {
    if (status === 'playing') {
      return this.l10n('StatusPlaying', 'Playing');
    }
    if (status === 'loading') {
      return this.l10n('StatusLoading', 'Loading');
    }
    if (status === 'paused') {
      return this.l10n('StatusPaused', 'Paused');
    }
    if (status === 'stopped') {
      return this.l10n('StatusStopped', 'Stopped');
    }
    if (status === 'idle') {
      return this.l10n('StatusIdle', 'Idle');
    }
    return status;
  }

  private repeatTextFor(mode: string): string {
    if (mode === 'repeat_one') {
      return this.l10n('ohos.p1.repeat_one', 'Repeat one');
    }
    if (mode === 'repeat_all') {
      return this.l10n('ohos.p1.repeat_all', 'Repeat all');
    }
    if (mode === 'shuffle') {
      return this.l10n('Shuffle', 'Shuffle');
    }
    return this.l10n('Off', 'Off');
  }

  private isValidRepeatMode(mode: string): boolean {
    return mode === 'off' || mode === 'repeat_one' || mode === 'repeat_all' || mode === 'shuffle';
  }

  private formatTime(seconds: number): string {
    let total: number = 0;
    if (Number.isFinite(seconds) && seconds > 0) {
      total = Math.floor(seconds);
    }
    const hours: number = Math.floor(total / 3600);
    const minutes: number = Math.floor((total % 3600) / 60);
    const secs: number = total % 60;
    const secPart: string = secs < 10 ? '0' + secs.toString() : secs.toString();
    const minPart: string = minutes < 10 ? '0' + minutes.toString() : minutes.toString();
    if (hours > 0) {
      const hourPart: string = hours < 10 ? '0' + hours.toString() : hours.toString();
      return hourPart + ':' + minPart + ':' + secPart;
    }
    return minPart + ':' + secPart;
  }

  private refreshBridgeInfo(): void {
    try {
      const version: string = bridge.bridgeVersion();
      let healthText = '';
      try {
        healthText = bridge.bridgeHealth();
      } catch (err) {
        const e = err as BusinessError;
        hilog.warn(DOMAIN, TAG, 'bridgeHealth failed: %{public}s', e.message);
      }
      if (healthText.length > 0) {
        this.bridgeInfo = version + ' ' + healthText;
      } else {
        this.bridgeInfo = version;
      }
    } catch (err) {
      const e = err as BusinessError;
      this.bridgeInfo = this.l10n('ohos.p1.msg_bridge_unavailable', 'Bridge unavailable') + ': ' + this.errorMessage(e);
      hilog.error(DOMAIN, TAG, 'bridgeVersion failed: %{public}s', e.message);
    }
  }

  private hasUiFeature(feature: string): boolean {
    return this.uiFeatures.indexOf(feature) >= 0;
  }

  private hasParityFeature(feature: string): boolean {
    return this.parityFeatures.indexOf(feature) >= 0;
  }

  private loadCapabilities(): void {
    try {
      const raw: string = bridge.capabilities();
      const caps = JSON.parse(raw) as BridgeCapabilities;
      const ui = caps.uiCapabilities;
      let features: string[] = [];
      if (ui !== undefined && ui !== null && ui.features !== undefined && ui.features !== null) {
        features = ui.features;
      }
      this.unknownFeatures = ui !== undefined && ui !== null && ui.unknown_features !== undefined && ui.unknown_features !== null
        ? ui.unknown_features : [];
      if (features.length === 0) {
        // Legacy payload fallback: derive the equivalent T2 feature set from
        // the old boolean fields so old bridge responses still work safely.
        features.push('local_path_source');
        features.push('file_descriptor_source');
        if (caps.supports_network === true) {
          features.push('network_uri_source');
        }
        if (caps.supports_track_select === true) {
          features.push('audio_track_selection');
          features.push('subtitle_track_selection');
        }
        if (caps.supports_external_subtitle === true) {
          features.push('external_subtitles');
          features.push('subtitle_style');
          features.push('subtitle_visibility');
          features.push('subtitle_delay');
          features.push('subtitle_codepage');
        }
      }
      this.uiFeatures = features;
      this.networkSupported = this.hasUiFeature('network_uri_source') || caps.supports_network === true;
      this.trackSelectSupported = (this.hasUiFeature('audio_track_selection')
        && this.hasUiFeature('subtitle_track_selection')) || caps.supports_track_select === true;

      let parity: string[] = [];
      if (caps.parityCapabilities !== undefined && caps.parityCapabilities !== null
        && caps.parityCapabilities.features !== undefined && caps.parityCapabilities.features !== null) {
        parity = caps.parityCapabilities.features;
      }
      const p2 = caps.p2Capabilities;
      const legacyThemesLocale: boolean = p2 !== undefined && p2 !== null && p2.themesLocale === true;
      const legacyShortcuts: boolean = p2 !== undefined && p2 !== null && p2.keyboardPointerShortcuts === true;
      const legacyMediaLibrary: boolean = p2 !== undefined && p2 !== null && p2.mediaLibrary === true;
      const legacyHistoryContent: boolean = p2 !== undefined && p2 !== null
        && p2.historyPlaylistsFavoritesSearch === true;
      if (parity.length === 0) {
        if (legacyMediaLibrary) {
          parity.push('library_scan');
          parity.push('library_resume');
        }
        if (legacyHistoryContent) {
          parity.push('history');
          parity.push('playlists');
          parity.push('favorites');
          parity.push('search');
        }
        if (legacyThemesLocale) {
          parity.push('themes');
          parity.push('locale');
        }
        if (legacyShortcuts) {
          parity.push('shortcuts');
        }
      }
      this.parityFeatures = parity;
      // Canonical parity features take precedence over legacy aliases; legacy
      // booleans were converted only when the canonical list was empty.
      this.p2ThemesLocale = this.hasParityFeature('themes') && this.hasParityFeature('locale');
      this.p2Shortcuts = this.hasParityFeature('shortcuts');
      this.themesLocaleSupported = this.p2ThemesLocale;
      this.shortcutsSupported = this.p2Shortcuts;
      this.librarySupported = this.hasParityFeature('library_scan') && this.hasParityFeature('library_resume');
      this.historySupported = this.hasParityFeature('history');
      this.playlistsSupported = this.hasParityFeature('playlists');
      this.favoriteSupported = this.hasParityFeature('favorites');
      this.searchSupported = this.hasParityFeature('search');
      hilog.info(DOMAIN, TAG, 'ui features=%{public}d unknown=%{public}d parity=%{public}d',
        this.uiFeatures.length, this.unknownFeatures.length, this.parityFeatures.length);
      this.subtitleDiscoverySupported = this.hasParityFeature('subtitle_discovery')
        && this.hasUiFeature('external_subtitles');
      this.subtitleStyleSupported = this.hasParityFeature('subtitle_basic_styling')
        && this.hasUiFeature('subtitle_style');
      const platform = caps.platformCapabilities;
      this.platformExternalFfmpeg = platform !== undefined && platform !== null && platform.externalFfmpeg === true;
      this.platformExternalYtdlp = platform !== undefined && platform !== null && platform.externalYtdlp === true;
      const exemptions = caps.exemptions;
      if (exemptions !== undefined && exemptions !== null) {
        const shadersEnabled: boolean = exemptions.glslShadersMpvFilters !== undefined
          && exemptions.glslShadersMpvFilters.supported === true;
        const ytdlpEnabled: boolean = exemptions.ytdlpStreamResolution !== undefined
          && exemptions.ytdlpStreamResolution.supported === true;
        const ffmpegEnabled: boolean = exemptions.ffmpegCliDependentFeatures !== undefined
          && exemptions.ffmpegCliDependentFeatures.supported === true;
        if (shadersEnabled || ytdlpEnabled || ffmpegEnabled) {
          hilog.warn(DOMAIN, TAG, 'bridge payload claimed an owner-approved exemption as supported; keeping it denied');
        }
      }
      this.exemptionNote = this.l10n('ExemptExplanationHint',
        'This feature requires desktop-only tooling and is disabled on this platform; other playback features still work.');
      this.capabilitiesLoaded = true;
      if (!this.networkSupported) {
        this.networkNoticeText = this.l10n('ohos.p1.msg_network_notice', 'Network URL playback is currently unavailable');
      } else {
        this.networkNoticeText = '';
      }
      if (!this.trackSelectSupported) {
        this.trackNoticeText = this.l10n('ohos.p1.msg_tracks_unsupported', 'Audio/subtitle track selection is not supported by this backend');
      } else {
        this.trackNoticeText = '';
      }
      hilog.info(DOMAIN, TAG, 'capabilities: %{public}s', raw);
    } catch (err) {
      const e = err as BusinessError;
      this.capabilitiesLoaded = false;
      this.uiFeatures = [];
      this.parityFeatures = [];
      this.unknownFeatures = [];
      this.networkSupported = false;
      this.trackSelectSupported = false;
      this.subtitleDiscoverySupported = false;
      this.subtitleStyleSupported = false;
      this.themesLocaleSupported = false;
      this.shortcutsSupported = false;
      this.librarySupported = false;
      this.historySupported = false;
      this.playlistsSupported = false;
      this.favoriteSupported = false;
      this.searchSupported = false;
      this.networkNoticeText = this.l10n('ohos.p1.msg_network_notice', 'Network URL playback is currently unavailable');
      this.trackNoticeText = this.l10n('ohos.p1.msg_tracks_unsupported', 'Audio/subtitle track selection is not supported by this backend');
      hilog.warn(DOMAIN, TAG, 'capabilities failed: %{public}s', e.message);
    }
  }

  private restoreSettings(): void {
    try {
      const context = this.getAbilityContext();
      if (context === undefined) {
        return;
      }
      const saved = this.settingsStore.load(context);
      this.urlInput = saved.lastUrl;
      let volume: number = saved.volume;
      if (!Number.isFinite(volume)) {
        volume = 100;
      }
      volume = Math.min(100, Math.max(0, volume));
      let speed: number = saved.speed;
      if (!Number.isFinite(speed) || speed <= 0) {
        speed = 1.0;
      }
      this.dispatchQuiet({ action: 'set_volume', volume: volume });
      this.dispatchQuiet({ action: 'set_muted', muted: saved.muted === true });
      this.dispatchQuiet({ action: 'set_speed', speed: speed });
      if (this.isValidRepeatMode(saved.repeat)) {
        this.dispatchQuiet({ action: 'set_repeat_mode', mode: saved.repeat });
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'restoreSettings failed: %{public}s', e.message);
      this.setMessage(this.l10n('ohos.p1.msg_restore_failed', 'Failed to restore saved settings'), false);
    }
  }

  private dispatchAction(action: BridgeAction): void {
    this.dispatchActionOutcome(action);
  }

  private dispatchActionOutcome(action: BridgeAction): BridgeDispatchOutcome {
    try {
      const raw: string = bridge.dispatch(JSON.stringify(action));
      const events: BridgeEventPayload[] = this.handleEventsEnvelope(raw);
      this.host.pumpNow();
      this.refreshSnapshot();
      return { ok: true, events: events };
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.l10n('ohos.p1.msg_action_failed', 'Action failed') + ' (' + action.action + '): ' + this.errorMessage(e), true);
      return { ok: false, events: [] };
    }
  }

  private eventsContainError(events: BridgeEventPayload[]): boolean {
    for (let i = 0; i < events.length; i++) {
      if (events[i].event !== 'osd') {
        continue;
      }
      if (events[i].kind === 'error') {
        return true;
      }
      const key: string | null | undefined = events[i].message_key;
      if (key !== undefined && key !== null && key.length > 0) {
        if (key.indexOf('Failed') >= 0 || key.indexOf('AlreadyExists') >= 0
          || key.indexOf('Invalid') >= 0 || key.indexOf('NotFound') >= 0
          || key.indexOf('NameEmpty') >= 0 || key.indexOf('NameUnavailable') >= 0
          || key === 'OsdPlaylistEmpty' || key === 'OsdSmartPlaylistEmpty') {
          return true;
        }
      }
    }
    return false;
  }

  private dispatchQuiet(action: BridgeAction): void {
    try {
      bridge.dispatch(JSON.stringify(action));
      this.host.pumpNow();
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'quiet action %{public}s failed: %{public}s', action.action, e.message);
    }
  }

  private pollBridgeEvents(): void {
    if (!this.active) {
      return;
    }
    try {
      const raw: string = bridge.pollEvents();
      this.handleEventsEnvelope(raw);
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.l10n('ohos.p1.msg_poll_failed', 'Event poll failed') + ': ' + this.errorMessage(e), false);
    }
  }

  private handleEventsEnvelope(raw: string): BridgeEventPayload[] {
    const processed: BridgeEventPayload[] = [];
    if (raw === undefined || raw === null || raw.length === 0) {
      return processed;
    }
    try {
      const envelope = JSON.parse(raw) as BridgeEventsEnvelope;
      if (envelope === undefined || envelope === null || envelope.events === undefined) {
        return processed;
      }
      const events: BridgeEventPayload[] = envelope.events;
      for (let i = 0; i < events.length; i++) {
        processed.push(events[i]);
        this.handleBridgeEvent(events[i]);
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.error(DOMAIN, TAG, 'parse bridge events failed: %{public}s', e.message);
    }
    return processed;
  }

  private queueSortOsdLabel(label: string): string {
    if (label === 'A–Z') {
      return this.l10n('OsdQueueSortTitleAsc', 'A–Z');
    }
    if (label === 'Z–A') {
      return this.l10n('OsdQueueSortTitleDesc', 'Z–A');
    }
    if (label === 'duration ascending') {
      return this.l10n('OsdQueueSortDurationAsc', 'duration ascending');
    }
    if (label === 'duration descending') {
      return this.l10n('OsdQueueSortDurationDesc', 'duration descending');
    }
    return label;
  }

  private localizedOsdText(event: BridgeEventPayload): string {
    const text: string = event.text !== undefined && event.text !== null ? event.text : '';
    const key: string | null | undefined = event.message_key;
    if (key !== undefined && key !== null && key.length > 0) {
      let args: string[] = event.message_args !== undefined && event.message_args !== null
        ? event.message_args : [];
      if (key === 'OsdError' && args.length > 0) {
        const exportMarker: string = 'failed to export playlist:';
        const markerIndex: number = args[0].indexOf(exportMarker);
        if (markerIndex >= 0) {
          const detail: string = args[0].substring(markerIndex + exportMarker.length).trim();
          return this.formatTemplate('ExportFailed', 'Export failed: {0}', [detail.length > 0 ? detail : args[0]]);
        }
      }
      if (key === 'OsdQueueSorted' && args.length > 0) {
        args = [this.queueSortOsdLabel(args[0])];
      }
      return this.formatTemplate(key, text, args);
    }
    return text;
  }

  private orientationLabelForStep(): string {
    if (this.orientationStep === 1) {
      return this.l10n('ohos.p1.orientation_landscape', 'Landscape');
    }
    if (this.orientationStep === 2) {
      return this.l10n('ohos.p1.orientation_portrait', 'Portrait');
    }
    return this.l10n('AutoLabel', 'Auto');
  }

  private handleBridgeEvent(event: BridgeEventPayload): void {
    const name: string = event.event;
    if (name === 'state_changed') {
      this.refreshSnapshot();
    } else if (name === 'subtitles_discovered') {
      const candidates: BridgeSubtitleCandidate[] = event.candidates !== undefined && event.candidates !== null
        ? event.candidates : [];
      this.subtitleCandidates = candidates;
      if (candidates.length === 0) {
        this.subtitleNoticeText = this.l10n('P2SubtitlesNotFound', 'No subtitles found for this media');
      } else {
        this.subtitleNoticeText = '';
      }
    } else if (name === 'subtitle_cue_changed') {
      const cueText: string = event.text !== undefined && event.text !== null ? event.text : '';
      this.activeSubtitleCueText = cueText;
    } else if (name === 'osd') {
      const text: string = event.text !== undefined && event.text !== null ? event.text : '';
      const localized: string = this.localizedOsdText(event);
      if (localized.length > 0) {
        this.message = localized;
      }
      hilog.info(DOMAIN, TAG, 'osd kind=%{public}s text=%{public}s', event.kind !== undefined ? event.kind : '', text);
    } else if (name === 'notice') {
      const text: string = event.text !== undefined && event.text !== null ? event.text : '';
      if (text.length > 0) {
        this.setMessage(text, true);
      }
    } else if (name === 'playlist_changed' || name === 'history_changed' || name === 'saved_playlists_changed' ||
      name === 'library_changed' || name === 'favorites_changed') {
      this.refreshSnapshot();
    } else if (name === 'sleep_quit') {
      this.setMessage(this.l10n('ohos.p1.msg_sleep_quit', 'Sleep timer: quit'), false);
    } else if (name === 'sleep_suspend') {
      this.setMessage(this.l10n('ohos.p1.msg_sleep_suspend', 'Sleep timer: suspend'), false);
    } else if (name === 'sleep_lock') {
      this.setMessage(this.l10n('ohos.p1.msg_sleep_lock', 'Sleep timer: lock'), false);
    } else {
      hilog.debug(DOMAIN, TAG, 'unhandled bridge event: %{public}s', name);
    }
  }

  private trackLabel(track: BridgeTrack): string {
    const parts: string[] = [];
    if (track.title !== undefined && track.title !== null && track.title.length > 0) {
      parts.push(track.title);
    }
    if (track.lang !== undefined && track.lang !== null && track.lang.length > 0) {
      parts.push(track.lang);
    }
    if (track.codec !== undefined && track.codec !== null && track.codec.length > 0) {
      parts.push(track.codec);
    }
    if (parts.length === 0) {
      const fallback: string = this.l10n('ohos.p1.track_fallback', 'Track') + ' #' + track.id.toString();
      return fallback;
    }
    return parts.join(' · ');
  }

  private findTrackLabel(tracks: BridgeTrack[], id: number | null | undefined, fallbackKey: string, fallback: string): string {
    if (id === undefined || id === null) {
      return this.l10n(fallbackKey, fallback);
    }
    for (let i = 0; i < tracks.length; i++) {
      if (tracks[i].id === id) {
        return this.trackLabel(tracks[i]);
      }
    }
    return this.l10n('ohos.p1.track_fallback', 'Track') + ' #' + id.toString();
  }

  private refreshSnapshot(): void {
    if (!this.active) {
      return;
    }
    try {
      const raw: string = bridge.snapshot();
      const snap = JSON.parse(raw) as BridgeSnapshot;
      if (snap === undefined || snap === null) {
        return;
      }
      const status: string = snap.status !== undefined ? snap.status : 'idle';
      this.status = status;
      this.statusLabel = this.statusText(status);

      const title: string = snap.title !== undefined ? snap.title : '';
      this.title = title.length > 0 ? title : this.l10n('ohos.p1.no_media', 'No media');

      let position: number = snap.position !== undefined ? snap.position : 0;
      let duration: number = snap.duration !== undefined ? snap.duration : 0;
      if (!Number.isFinite(position) || position < 0) {
        position = 0;
      }
      if (!Number.isFinite(duration) || duration < 0) {
        duration = 0;
      }
      this.positionSecs = position;
      this.durationSecs = duration;
      this.positionText = this.formatTime(position) + ' / ' + this.formatTime(duration);
      if (!this.isSeeking) {
        this.seekValue = Math.min(position, duration > 0 ? duration : position);
      }

      let volume: number = snap.volume !== undefined ? snap.volume : 100;
      if (!Number.isFinite(volume)) {
        volume = 100;
      }
      this.volume = volume;
      this.muted = snap.muted === true;
      let speed: number = snap.speed !== undefined ? snap.speed : 1.0;
      if (!Number.isFinite(speed) || speed <= 0) {
        speed = 1.0;
      }
      this.speed = speed;
      this.speedText = speed.toString() + 'x';
      let volText: string = Math.round(volume).toString() + '%';
      if (this.muted) {
        volText += this.l10n('ohos.p1.muted_suffix', ' (muted)');
      }
      this.volumeText = volText;

      this.buffering = snap.buffering === true;
      if (this.buffering) {
        const percent = snap.buffering_percent;
        if (percent !== undefined && percent !== null) {
          this.bufferingText = this.l10n('ohos.p1.buffering', 'Buffering') + ' ' + Math.round(percent).toString() + '%';
        } else {
          this.bufferingText = this.l10n('ohos.p1.buffering', 'Buffering');
        }
      } else {
        this.bufferingText = '';
      }

      const audioTracks: BridgeTrack[] = snap.audio_tracks !== undefined && snap.audio_tracks !== null ? snap.audio_tracks : [];
      const subtitleTracks: BridgeTrack[] = snap.subtitle_tracks !== undefined && snap.subtitle_tracks !== null ? snap.subtitle_tracks : [];
      this.audioTrackCount = audioTracks.length;
      this.subtitleTrackCount = subtitleTracks.length;
      const activeAudio = snap.active_audio_track !== undefined ? snap.active_audio_track : null;
      const activeSubtitle = snap.active_subtitle_track !== undefined ? snap.active_subtitle_track : null;
      if (this.trackSelectSupported) {
        this.audioTrackText = this.findTrackLabel(audioTracks, activeAudio, 'Default', 'Default');
        this.subtitleTrackText = this.findTrackLabel(subtitleTracks, activeSubtitle, 'Off', 'Off');
        if (audioTracks.length === 0 && subtitleTracks.length === 0) {
          this.trackNoticeText = this.l10n('ohos.p1.msg_no_tracks', 'No selectable tracks are available');
        } else {
          this.trackNoticeText = '';
        }
      } else {
        this.audioTrackText = this.l10n('ohos.p1.track_unsupported', 'Unsupported');
        this.subtitleTrackText = this.l10n('ohos.p1.track_unsupported', 'Unsupported');
      }

      this.currentSource = snap.source !== undefined ? snap.source : null;
      this.activeSubtitlePath = '';
      for (let i = 0; i < subtitleTracks.length; i++) {
        const track = subtitleTracks[i];
        if (track.external === true && track.selected === true) {
          const externalPath = track.external_filename;
          if (externalPath !== undefined && externalPath !== null) {
            this.activeSubtitlePath = externalPath;
          }
        }
      }
      this.subtitleVisible = snap.subtitle_visible !== false;
      this.subtitleAutoLoad = snap.subtitle_auto_load !== false;
      const delay = snap.subtitle_delay;
      if (delay !== undefined && Number.isFinite(delay)) {
        this.subtitleDelaySecs = delay;
      }
      const candidates = snap.subtitle_candidates;
      if (candidates !== undefined && candidates !== null) {
        this.subtitleCandidates = candidates;
      }
      const activeCue = snap.active_subtitle_cue;
      if (activeCue !== undefined && activeCue !== null && activeCue.text !== undefined) {
        this.activeSubtitleCueText = activeCue.text;
      } else {
        this.activeSubtitleCueText = '';
      }
      const shortcuts = snap.shortcuts;
      if (shortcuts !== undefined && shortcuts !== null && shortcuts.length > 0) {
        this.shortcutHelp = shortcuts;
      } else {
        this.shortcutHelp = FALLBACK_SHORTCUTS;
      }
      const appearance = snap.appearance;
      if (appearance !== undefined && appearance !== null) {
        if (appearance.language !== undefined && (appearance.language === 'system' || appearance.language === 'en' || appearance.language === 'zh_cn')) {
          this.language = appearance.language;
        }
        // Recompute localized P1 status/meta labels after appearance updates
        // so in-app language switching updates them on the same snapshot.
        this.statusLabel = this.statusText(status);
        this.title = title.length > 0 ? title : this.l10n('ohos.p1.no_media', 'No media');
        this.orientationLabel = this.orientationLabelForStep();
        this.repeatText = this.repeatTextFor(this.repeatMode);
        this.exemptionNote = this.l10n('ExemptExplanationHint',
          'This feature requires desktop-only tooling and is disabled on this platform; other playback features still work.');
        if (!this.networkSupported) {
          this.networkNoticeText = this.l10n('ohos.p1.msg_network_notice', 'Network URL playback is currently unavailable');
        }
        if (!this.trackSelectSupported) {
          this.trackNoticeText = this.l10n('ohos.p1.msg_tracks_unsupported', 'Audio/subtitle track selection is not supported by this backend');
        }
        if (appearance.theme_mode !== undefined && (appearance.theme_mode === 'system' || appearance.theme_mode === 'dark' || appearance.theme_mode === 'light')) {
          this.themeMode = appearance.theme_mode;
        }
        if (appearance.accent_color !== undefined) {
          const accent = appearance.accent_color;
          if (ACCENT_NAMES.indexOf(accent) >= 0) {
            this.accentColor = accent;
          }
        }
      }
      const subtitleStyle = snap.subtitle_style;
      if (subtitleStyle !== undefined && subtitleStyle !== null && !this.subtitleStyleDirty) {
        this.applySubtitleStyleFromSnapshot(subtitleStyle);
      }

      const playlist = snap.playlist;
      if (playlist !== undefined && playlist !== null && playlist.items !== undefined) {
        const count: number = playlist.items.length;
        let itemWord = this.l10n('ohos.p1.label_items', 'items');
        if (count === 1) {
          itemWord = this.l10n('ohos.p1.label_item', 'item');
        }
        this.playlistText = count.toString() + ' ' + itemWord;
        const cursor = playlist.cursor;
        const nextItems: UiPlaylistItem[] = [];
        for (let i = 0; i < playlist.items.length; i++) {
          const item = playlist.items[i];
          const itemTitle: string = item.title !== undefined && item.title.length > 0 ? item.title : this.l10n('ohos.p1.no_media', 'No media');
          let detail: string = '';
          if (item.duration !== undefined && item.duration !== null && Number.isFinite(item.duration) && item.duration > 0) {
            detail = this.formatTime(item.duration);
          }
          const isCurrent: boolean = cursor !== undefined && cursor !== null && cursor === i;
          const key: string = i.toString() + '|' + itemTitle + '|' + (isCurrent ? '1' : '0');
          nextItems.push({
            key: key,
            index: i,
            title: itemTitle,
            detail: detail,
            isCurrent: isCurrent
          });
        }
        this.playlistItems = nextItems;
        const repeat: string = playlist.repeat !== undefined && this.isValidRepeatMode(playlist.repeat) ? playlist.repeat : 'off';
        this.repeatMode = repeat;
        this.repeatText = this.repeatTextFor(repeat);
      } else {
        this.playlistItems = [];
        this.playlistText = this.l10n('ohos.p1.empty_playlist', '0 items');
      }

      this.isFavorite = snap.is_favorite === true;
      const source = snap.source;
      let currentUri: string = '';
      if (source !== undefined && source !== null) {
        if (source.local_path !== undefined && source.local_path.length > 0) {
          currentUri = source.local_path;
        } else if (source.uri !== undefined && source.uri.length > 0) {
          currentUri = source.uri;
        }
      }
      this.currentUri = currentUri;
      this.libraryFolders = snap.library_folders !== undefined && snap.library_folders !== null
        ? snap.library_folders : [];
      this.libraryItems = snap.library_items !== undefined && snap.library_items !== null
        ? snap.library_items : [];
      this.libraryMatchCount = snap.library_item_match_count !== undefined && snap.library_item_match_count !== null
        ? snap.library_item_match_count : this.libraryItems.length;
      this.libraryScan = snap.library_scan !== undefined && snap.library_scan !== null
        ? snap.library_scan : DEFAULT_LIBRARY_SCAN;
      this.historyEntries = snap.history !== undefined && snap.history !== null ? snap.history : [];
      this.continueWatching = snap.continue_watching !== undefined && snap.continue_watching !== null
        ? snap.continue_watching : [];
      if (this.historyEntries.length === 0) {
        this.historyClearArmed = false;
      }
      this.savedPlaylists = snap.saved_playlists !== undefined && snap.saved_playlists !== null
        ? snap.saved_playlists : [];
      this.smartPlaylists = snap.smart_playlists !== undefined && snap.smart_playlists !== null
        ? snap.smart_playlists : [];
      this.customSmartPlaylists = snap.custom_smart_playlists !== undefined && snap.custom_smart_playlists !== null
        ? snap.custom_smart_playlists : [];
      if (this.renamePlaylistId >= 0) {
        const stillExists: boolean = this.savedPlaylists.some((playlist: BridgeSavedPlaylist) => playlist.id === this.renamePlaylistId);
        if (!stillExists) {
          this.renamePlaylistId = -1;
        }
      }
      this.favoritesList = snap.favorites !== undefined && snap.favorites !== null ? snap.favorites : [];
      this.allTags = snap.all_tags !== undefined && snap.all_tags !== null ? snap.all_tags : [];
      this.mediaTags = snap.media_tags !== undefined && snap.media_tags !== null ? snap.media_tags : [];
      this.globalSearchHits = snap.global_search !== undefined && snap.global_search !== null
        ? snap.global_search : [];
      this.globalSearchQuery = snap.global_search_query !== undefined && snap.global_search_query !== null
        ? snap.global_search_query : '';

      const lastError = snap.last_error;
      if (lastError !== undefined && lastError !== null && lastError.length > 0 && this.message.length === 0) {
        this.message = lastError;
      }
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.l10n('ohos.p1.msg_snapshot_failed', 'Snapshot failed') + ': ' + this.errorMessage(e), false);
    }
  }

  private saveSettings(): void {
    try {
      const context = this.getAbilityContext();
      const data: PlayerSettingsData = {
        volume: this.volume,
        muted: this.muted,
        speed: this.speed,
        repeat: this.repeatMode,
        lastUrl: this.urlInput
      };
      this.settingsStore.save(context, data);
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'saveSettings failed: %{public}s', e.message);
    }
  }

  private actionName(action: string): BridgeAction {
    return { action: action };
  }

  private handlePlay(): void {
    this.dispatchAction(this.actionName('play'));
  }

  private handlePause(): void {
    this.dispatchAction(this.actionName('pause'));
  }

  private handleTogglePlay(): void {
    this.dispatchAction(this.actionName('toggle_pause'));
  }

  private handleStop(): void {
    this.dispatchAction(this.actionName('stop'));
  }

  private handleSeek(deltaSecs: number): void {
    const action: BridgeAction = { action: 'seek_relative', delta_secs: deltaSecs };
    this.dispatchAction(action);
  }

  private handleSeekBarChange(value: number, mode: SliderChangeMode): void {
    if (!Number.isFinite(value) || value < 0) {
      return;
    }
    this.seekValue = value;
    if (mode === SliderChangeMode.Begin) {
      this.isSeeking = true;
    } else if (mode === SliderChangeMode.End || mode === SliderChangeMode.Click) {
      this.isSeeking = false;
      const action: BridgeAction = { action: 'seek_absolute', seconds: value };
      this.dispatchAction(action);
    }
  }

  private handleVolumeStep(deltaPercent: number): void {
    let next: number = this.volume + deltaPercent;
    if (next < 0) {
      next = 0;
    }
    if (next > 100) {
      next = 100;
    }
    const action: BridgeAction = { action: 'set_volume', volume: next };
    this.dispatchAction(action);
    this.saveSettings();
  }

  private handleMute(): void {
    const action: BridgeAction = { action: 'set_muted', muted: !this.muted };
    this.dispatchAction(action);
    this.saveSettings();
  }

  private handleSpeedCycle(): void {
    let next: number = SUPPORTED_SPEEDS[0];
    let found: boolean = false;
    for (let i = 0; i < SUPPORTED_SPEEDS.length; i++) {
      if (!found && Math.abs(this.speed - SUPPORTED_SPEEDS[i]) < 0.01) {
        next = SUPPORTED_SPEEDS[(i + 1) % SUPPORTED_SPEEDS.length];
        found = true;
      }
    }
    if (!found) {
      next = 1.0;
    }
    const action: BridgeAction = { action: 'set_speed', speed: next };
    this.dispatchAction(action);
    this.saveSettings();
  }

  private handleRepeatCycle(): void {
    this.dispatchAction(this.actionName('cycle_repeat_mode'));
    this.saveSettings();
  }

  private handlePreviousTrack(): void {
    this.dispatchAction(this.actionName('previous_track'));
  }

  private handleNextTrack(): void {
    this.dispatchAction(this.actionName('next_track'));
  }

  private handleClearPlaylist(): void {
    this.dispatchAction(this.actionName('clear_playlist'));
  }

  private handlePlayIndex(index: number): void {
    const action: BridgeAction = { action: 'play_index', index: index };
    this.dispatchAction(action);
  }

  private handleRemovePlaylistItem(index: number): void {
    const action: BridgeAction = { action: 'remove_playlist_item', index: index };
    this.dispatchAction(action);
  }

  private handleQueueSort(sortBy: string): void {
    this.dispatchAction({ action: 'sort_queue', sort_by: sortBy });
  }

  private handleQueueReverse(): void {
    this.dispatchAction({ action: 'reverse_queue' });
  }

  private handleQueueDeduplicate(): void {
    this.dispatchAction({ action: 'deduplicate_queue' });
  }

  private handleQueueMove(from: number, to: number): void {
    if (from < 0 || to < 0 || from === to) {
      return;
    }
    this.dispatchAction({ action: 'move_playlist_item', from: from, to: to });
  }

  private handleAudioTrackCycle(): void {
    if (!this.trackSelectSupported) {
      this.setMessage(this.l10n('ohos.p1.msg_tracks_unsupported', 'Audio/subtitle track selection is not supported by this backend'), true);
      return;
    }
    if (this.audioTrackCount === 0) {
      this.setMessage(this.l10n('ohos.p1.msg_no_tracks', 'No selectable tracks are available'), false);
      return;
    }
    this.dispatchAction(this.actionName('cycle_audio_track'));
  }

  private handleSubtitleTrackCycle(): void {
    if (!this.trackSelectSupported) {
      this.setMessage(this.l10n('ohos.p1.msg_tracks_unsupported', 'Audio/subtitle track selection is not supported by this backend'), true);
      return;
    }
    if (this.subtitleTrackCount === 0) {
      this.setMessage(this.l10n('ohos.p1.msg_no_tracks', 'No selectable tracks are available'), false);
      return;
    }
    this.dispatchAction(this.actionName('cycle_subtitle_track'));
  }

  private handleSurfaceBound(surfaceId: string): void {
    if (surfaceId.length === 0) {
      return;
    }
    this.host.setSurface(surfaceId);
    if (this.lastReportedSurfaceId === surfaceId) {
      return;
    }
    this.lastReportedSurfaceId = surfaceId;
    this.dispatchQuiet({ action: 'set_surface', surface_id: surfaceId });
    hilog.info(DOMAIN, TAG, 'surface bound and reported: %{public}s', surfaceId);
  }

  private handleSurfaceCleared(surfaceId: string): void {
    this.host.clearSurface(surfaceId);
    if (this.lastReportedSurfaceId === surfaceId) {
      this.lastReportedSurfaceId = '';
      this.dispatchQuiet({ action: 'set_surface', surface_id: null });
    }
  }

  private validateUrlInput(raw: string): UriValidationResult {
    const trimmed: string = raw.trim();
    if (trimmed.length === 0) {
      return { ok: false, errorKey: 'empty' };
    }
    if (trimmed.indexOf(' ') >= 0 || trimmed.indexOf('\t') >= 0 || trimmed.indexOf('\n') >= 0) {
      return { ok: false, errorKey: 'invalid' };
    }
    const schemeIndex: number = trimmed.indexOf('://');
    if (schemeIndex <= 0 || schemeIndex + 3 >= trimmed.length) {
      return { ok: false, errorKey: 'invalid' };
    }
    const scheme: string = trimmed.substring(0, schemeIndex).toLowerCase();
    if (scheme === 'file') {
      return { ok: true, errorKey: '' };
    }
    if (scheme === 'http' || scheme === 'https') {
      if (!this.networkSupported) {
        return { ok: false, errorKey: 'network_disabled' };
      }
      return { ok: true, errorKey: '' };
    }
    return { ok: false, errorKey: 'unsupported_scheme' };
  }

  private handleOpenUrl(enqueue: boolean): void {
    const validation = this.validateUrlInput(this.urlInput);
    if (!validation.ok) {
      let message: string = this.l10n('ohos.p1.msg_url_invalid', 'Invalid media URL');
      if (validation.errorKey === 'empty') {
        message = this.l10n('ohos.p1.msg_url_empty', 'Enter a media URL');
      } else if (validation.errorKey === 'network_disabled') {
        message = this.l10n('ohos.p1.msg_url_network_disabled', 'Network playback is unavailable (INTERNET permission or capability is disabled)');
      } else if (validation.errorKey === 'unsupported_scheme') {
        message = this.l10n('ohos.p1.msg_url_unsupported_scheme', 'Only file://, http:// and https:// URLs are supported');
      }
      this.setMessage(message, true);
      return;
    }
    const url: string = this.urlInput.trim();
    const action: BridgeAction = { action: 'open_url', url: url, enqueue: enqueue };
    this.dispatchAction(action);
    this.saveSettings();
    if (!enqueue) {
      this.autoDiscoverSubtitles();
    }
  }

  private autoDiscoverSubtitles(): void {
    if (!this.subtitleDiscoverySupported) {
      this.subtitleCandidates = [];
      return;
    }
    const path: string = this.currentLocalMediaPath();
    if (path.length === 0) {
      this.subtitleCandidates = [];
      this.subtitleNoticeText = '';
      return;
    }
    const discover: BridgeAction = { action: 'discover_external_subtitles', media_path: path };
    this.dispatchAction(discover);
    if (this.subtitleAutoLoad && this.subtitleCandidates.length > 0) {
      const first = this.subtitleCandidates[0];
      if (first.uri !== undefined && first.uri.length > 0) {
        this.handleLoadSubtitle(first.uri);
      }
    }
  }

  private handleDiscoverSubtitles(): void {
    if (!this.subtitleDiscoverySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const path: string = this.currentLocalMediaPath();
    if (path.length === 0) {
      this.subtitleNoticeText = this.l10n('P2SubtitlesNotFound', 'No subtitles found for this media');
      return;
    }
    const action: BridgeAction = { action: 'discover_external_subtitles', media_path: path };
    this.dispatchAction(action);
  }

  private handleLoadSubtitle(path: string): void {
    if (!this.subtitleDiscoverySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (path.length === 0) {
      return;
    }
    const action: BridgeAction = { action: 'add_external_subtitle', path: path };
    this.dispatchAction(action);
  }

  private async pickAndImportSubtitle(): Promise<void> {
    this.pickerActive = true;
    try {
      const context = this.getAbilityContext();
      if (context === undefined) {
        this.setMessage(this.l10n('ohos.p1.msg_import_failed', 'Failed to copy selected file into the app sandbox'), true);
        return;
      }
      const documentPicker = new picker.DocumentViewPicker(context);
      const selectOptions = new picker.DocumentSelectOptions();
      const uris: string[] = await documentPicker.select(selectOptions);
      if (uris === undefined || uris === null || uris.length === 0) {
        this.setMessage(this.l10n('ohos.p1.msg_no_file_selected', 'No file selected'), false);
        return;
      }
      const uri: string = uris[0];
      const fileName: string = this.safeFileName(uri).toLowerCase();
      if (!(fileName.endsWith('.srt') || fileName.endsWith('.vtt') || fileName.endsWith('.ass') || fileName.endsWith('.ssa'))) {
        this.setMessage(this.l10n('ohos.subtitle.unsupportedFormat',
          'Unsupported subtitle format (use .srt, .vtt, .ass or .ssa)'), true);
        return;
      }
      const subtitleDir: string = context.filesDir + '/subtitles';
      if (!fileIo.accessSync(subtitleDir)) {
        fileIo.mkdirSync(subtitleDir, true);
      }
      const destPath: string = subtitleDir + '/' + Date.now().toString() + '_' + this.safeFileName(uri);
      let srcFd: number = -1;
      try {
        try {
          srcFd = fileIo.openSync(uri, fileIo.OpenMode.READ_ONLY).fd;
        } catch (openUriErr) {
          const parsed = new fileUri.FileUri(uri);
          srcFd = fileIo.openSync(parsed.path, fileIo.OpenMode.READ_ONLY).fd;
        }
        fileIo.copyFileSync(srcFd, destPath);
      } finally {
        if (srcFd >= 0) {
          try {
            fileIo.closeSync(srcFd);
          } catch (closeErr) {
            const ce = closeErr as BusinessError;
            hilog.warn(DOMAIN, TAG, 'close picked subtitle fd failed: %{public}s', ce.message);
          }
        }
      }
      this.handleLoadSubtitle(destPath);
    } catch (err) {
      const e = err as BusinessError;
      const prefix: string = this.l10n('ohos.p1.msg_import_failed', 'Failed to copy selected file into the app sandbox');
      this.setMessage(prefix + ': ' + this.errorMessage(e), true);
    } finally {
      this.pickerActive = false;
    }
  }

  private handleApplySubtitleStyle(): void {
    if (!this.subtitleStyleSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const action: BridgeAction = { action: 'set_subtitle_style', style: this.styleFromUi() };
    this.subtitleStyleDirty = false;
    this.dispatchAction(action);
  }

  private handleSubtitleVisibilityToggle(): void {
    const next: boolean = !this.subtitleVisible;
    const action: BridgeAction = { action: 'set_subtitle_visibility', visible: next };
    this.dispatchAction(action);
  }

  private handleSubtitleAutoLoadToggle(): void {
    if (!this.subtitleDiscoverySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const next: boolean = !this.subtitleAutoLoad;
    const action: BridgeAction = { action: 'set_subtitle_auto_load', auto_load: next };
    this.dispatchAction(action);
  }

  private handleLanguageChange(value: string): void {
    if (!this.themesLocaleSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.language = value;
    const action: BridgeAction = { action: 'update_appearance', language: value };
    this.dispatchAction(action);
  }

  private handleThemeModeChange(value: string): void {
    if (!this.themesLocaleSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const action: BridgeAction = { action: 'update_appearance', theme_mode: value };
    this.dispatchAction(action);
  }

  private handleAccentChange(value: string): void {
    if (!this.themesLocaleSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const action: BridgeAction = { action: 'update_appearance', accent_color: value };
    this.dispatchAction(action);
  }


  private formatTemplate(keyId: string, fallback: string, args: string[]): string {
    let template: string = this.l10n(keyId, fallback);
    for (let i = 0; i < args.length; i++) {
      template = template.replace('{' + i.toString() + '}', args[i]);
    }
    return template;
  }

  private mediaKindLabel(kind?: string | null): string {
    if (kind === 'video') {
      return this.l10n('Video', 'Video');
    }
    if (kind === 'audio') {
      return this.l10n('Audio', 'Audio');
    }
    return this.l10n('Unknown', 'Unknown');
  }

  private itemCountText(count: number): string {
    if (count === 1) {
      return this.formatTemplate('ItemCountOne', '{0} item', ['1']);
    }
    return this.formatTemplate('ItemCountMany', '{0} items', [count.toString()]);
  }

  private historyDetailText(entry: BridgeHistoryEntry): string {
    const plays: string = entry.play_count === 1
      ? this.formatTemplate('PlayCountOne', '{0} play', ['1'])
      : this.formatTemplate('PlayCountMany', '{0} plays', [entry.play_count.toString()]);
    if (entry.duration_secs > 0) {
      const percent: number = Math.round(Math.min(100, Math.max(0, (entry.position_secs / entry.duration_secs) * 100)));
      return this.formatTemplate('HistoryDetailWithDuration', '{0}% · {1} / {2} · {3}',
        [percent.toString(), this.formatTime(entry.position_secs), this.formatTime(entry.duration_secs), plays]);
    }
    return this.formatTemplate('HistoryDetailNoDuration', '{0} · {1}', [this.formatTime(entry.position_secs), plays]);
  }

  private libraryItemDetail(item: BridgeLibraryItem): string {
    const parts: string[] = [];
    if (item.artist !== undefined && item.artist !== null && item.artist.length > 0) {
      parts.push(item.artist);
    }
    if (item.album !== undefined && item.album !== null && item.album.length > 0) {
      parts.push(item.album);
    }
    parts.push(this.mediaKindLabel(item.media_kind));
    if (item.duration_secs !== undefined && item.duration_secs !== null && item.duration_secs > 0) {
      parts.push(this.formatTime(item.duration_secs));
    }
    return parts.join(' · ');
  }

  private libraryResumeDetail(item: BridgeLibraryItem): string {
    const resume = item.resume;
    if (resume.position_secs <= 0) {
      return '';
    }
    if (resume.resumable) {
      return this.formatTemplate('P2ResumePrompt', 'Resume from {0}?', [this.formatTime(resume.position_secs)]);
    }
    const duration: number = resume.duration_secs > 0 ? resume.duration_secs : 0;
    return this.formatTime(resume.position_secs) + ' / ' + this.formatTime(duration);
  }

  private libraryItemAspectRatio(item: BridgeLibraryItem): number {
    const width: number = item.thumbnail !== undefined && item.thumbnail !== null ? item.thumbnail.width : 0;
    const height: number = item.thumbnail !== undefined && item.thumbnail !== null ? item.thumbnail.height : 0;
    if (width > 0 && height > 0) {
      const ratio: number = width / height;
      return Math.min(2.4, Math.max(1.1, ratio));
    }
    return 16 / 9;
  }

  private progressWidth(percent: number | null | undefined): string {
    if (percent === undefined || percent === null || !Number.isFinite(percent)) {
      return '0%';
    }
    const clamped: number = Math.min(100, Math.max(0, percent));
    return Math.round(clamped).toString() + '%';
  }

  private numberText(value: number | null | undefined): string {
    return value !== undefined && value !== null ? value.toString() : '0';
  }

  // ArkUI ForEach reuses nodes when the key is unchanged; include every
  // displayed mutable field so count/favorite/tag/resume/probe/update changes
  // force the item builder to re-run.
  private libraryFolderKey(folder: BridgeLibraryFolder): string {
    return folder.id.toString() + '|' + folder.path + '|' + folder.item_count.toString()
      + '|' + this.numberText(folder.last_scanned_at) + '|' + folder.added_at.toString();
  }

  private libraryItemKey(item: BridgeLibraryItem): string {
    const tags: string = item.tags !== undefined && item.tags !== null ? item.tags.join(',') : '';
    const resume: BridgeLibraryResume | undefined = item.resume;
    const resumeKey: string = resume !== undefined && resume !== null
      ? resume.position_secs.toString() + ':' + resume.duration_secs.toString()
        + ':' + (resume.resumable ? '1' : '0') + ':' + (resume.watched ? '1' : '0')
        + ':' + this.numberText(resume.progress_percent)
      : '';
    const thumb: BridgeLibraryThumbnail | undefined = item.thumbnail;
    const thumbKey: string = thumb !== undefined && thumb !== null
      ? thumb.width.toString() + 'x' + thumb.height.toString() + ':' + thumb.bucket_width_secs.toString()
      : '';
    const probe: BridgeLibraryProbe | undefined = item.probe;
    const probeKey: string = probe !== undefined && probe !== null
      ? (probe.metadata_empty ? '1' : '0') + ':' + this.numberText(probe.duration_secs)
        + ':' + this.numberText(probe.video_width) + 'x' + this.numberText(probe.video_height)
      : '';
    return item.id.toString() + '|' + item.uri + '|' + item.title + '|' + item.media_kind
      + '|' + (item.favorite ? '1' : '0') + '|' + tags + '|' + resumeKey + '|' + thumbKey
      + '|' + probeKey + '|' + this.numberText(item.duration_secs)
      + '|' + this.numberText(item.video_width) + 'x' + this.numberText(item.video_height)
      + '|' + this.numberText(item.scanned_at);
  }

  private historyEntryKey(prefix: string, entry: BridgeHistoryEntry): string {
    return prefix + '|' + entry.uri + '|' + entry.title + '|' + entry.updated_at.toString()
      + '|' + entry.position_secs.toString() + '|' + entry.duration_secs.toString()
      + '|' + (entry.resumable ? '1' : '0') + '|' + (entry.watched ? '1' : '0')
      + '|' + entry.play_count.toString() + '|' + this.numberText(entry.progress_percent);
  }

  private smartPlaylistKey(playlist: BridgeSmartPlaylist): string {
    return playlist.kind + '|' + playlist.name_key + '|' + playlist.item_count.toString();
  }

  private customSmartPlaylistKey(playlist: BridgeCustomSmartPlaylist): string {
    return playlist.id.toString() + '|' + playlist.name + '|' + this.numberText(playlist.item_count)
      + '|' + (playlist.query !== undefined && playlist.query !== null ? playlist.query : '')
      + '|' + (playlist.tag !== undefined && playlist.tag !== null ? playlist.tag : '')
      + '|' + (playlist.media_kind !== undefined && playlist.media_kind !== null ? playlist.media_kind : '')
      + '|' + (playlist.watched !== undefined && playlist.watched !== null ? playlist.watched : '')
      + '|' + (playlist.resume !== undefined && playlist.resume !== null ? playlist.resume : '')
      + '|' + (playlist.sort !== undefined && playlist.sort !== null ? playlist.sort : '')
      + '|' + this.numberText(playlist.limit);
  }

  private savedPlaylistItemKey(playlistId: number, item: BridgeSavedPlaylistItem, index: number): string {
    return playlistId.toString() + '|' + index.toString() + '|' + item.uri + '|' + item.title
      + '|' + this.numberText(item.duration_secs) + '|' + this.numberText(item.start_secs)
      + '|' + this.numberText(item.end_secs);
  }

  private savedPlaylistKey(playlist: BridgeSavedPlaylist): string {
    let itemsKey: string = '';
    if (playlist.items !== undefined && playlist.items !== null) {
      for (let i = 0; i < playlist.items.length; i++) {
        itemsKey += ';' + this.savedPlaylistItemKey(playlist.id, playlist.items[i], i);
      }
    }
    return playlist.id.toString() + '|' + playlist.name + '|' + playlist.item_count.toString()
      + '|' + playlist.updated_at.toString() + itemsKey;
  }

  private favoriteKey(favorite: BridgeFavorite): string {
    return favorite.uri + '|' + favorite.title + '|' + favorite.media_kind + '|' + favorite.added_at.toString();
  }

  private globalSearchHitKey(hit: BridgeGlobalSearchHit): string {
    return hit.kind + '|' + hit.uri + '|' + hit.title + '|'
      + (hit.playlist_id !== undefined && hit.playlist_id !== null ? hit.playlist_id.toString() : '')
      + '|' + (hit.media_kind !== undefined && hit.media_kind !== null ? hit.media_kind : '')
      + '|' + hit.subtitle + '|' + this.numberText(hit.duration_secs);
  }

  private currentMediaTags(): string[] {
    const tags: string[] = [];
    for (let i = 0; i < this.mediaTags.length; i++) {
      if (this.mediaTags[i].uri === this.currentUri && this.mediaTags[i].tags !== undefined && this.mediaTags[i].tags !== null) {
        for (let j = 0; j < this.mediaTags[i].tags.length; j++) {
          tags.push(this.mediaTags[i].tags[j]);
        }
      }
    }
    return tags;
  }

  private libraryScanText(): string {
    const scan = this.libraryScan;
    if (scan.status === 'running') {
      if (scan.total_files > 0) {
        return this.l10n('Scanning', 'Scanning…') + ' ' + scan.scanned_files.toString() + '/' + scan.total_files.toString();
      }
      return this.l10n('Scanning', 'Scanning…');
    }
    if (scan.status === 'completed') {
      return this.formatTemplate('FolderScanFinished', 'Library scan finished: {0} items', [scan.imported_entries.toString()]);
    }
    if (scan.status === 'failed') {
      return this.l10n('ScanFailed', 'Library scan failed');
    }
    return '';
  }

  private currentLibraryFilter(): BridgeLibraryFilter {
    return {
      kind: this.libraryKindFilter === 'all' ? null : this.libraryKindFilter,
      query: this.libraryQueryInput,
      sort: this.librarySort,
      watched: this.libraryWatchedFilter === 'all' ? null : (this.libraryWatchedFilter === 'watched'),
      tag: this.libraryTagFilter.length > 0 ? this.libraryTagFilter : null,
      limit: CONTENT_LIBRARY_ITEM_LIMIT
    };
  }

  private dispatchLibraryFilter(): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'set_library_filter', filter: this.currentLibraryFilter() });
  }

  private handleLibraryKindChange(kind: string): void {
    this.libraryKindFilter = kind;
    this.dispatchLibraryFilter();
  }

  private handleLibraryWatchedChange(value: string): void {
    this.libraryWatchedFilter = value;
    this.dispatchLibraryFilter();
  }

  private handleLibrarySortChange(value: string): void {
    this.librarySort = value;
    this.dispatchLibraryFilter();
  }

  private handleLibraryTagFilter(tag: string): void {
    this.libraryTagFilter = tag;
    this.dispatchLibraryFilter();
  }

  private handleLibrarySearch(): void {
    this.dispatchLibraryFilter();
  }

  private handleLibrarySearchClear(): void {
    this.libraryQueryInput = '';
    this.libraryTagFilter = '';
    this.dispatchLibraryFilter();
  }

  private handleRescanLibraryFolders(): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (this.libraryFolders.length === 0) {
      this.setMessage(this.l10n('LibraryNoFolders', 'No library folders yet'), false);
      return;
    }
    const ids: number[] = [];
    for (let i = 0; i < this.libraryFolders.length; i++) {
      ids.push(this.libraryFolders[i].id);
    }
    for (let i = 0; i < ids.length; i++) {
      this.dispatchAction({ action: 'scan_library_folder', folder_id: ids[i], path: null });
    }
  }

  private handleRescanLibraryFolder(folderId: number): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'scan_library_folder', folder_id: folderId, path: null });
  }

  private handleRemoveLibraryFolder(folderId: number): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'remove_library_folder', id: folderId });
  }

  private async pickAndImportLibraryMedia(): Promise<void> {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.pickerActive = true;
    try {
      const context = this.getAbilityContext();
      if (context === undefined) {
        this.setMessage(this.l10n('ImportFailed', 'Failed to import media into the library folder'), true);
        return;
      }
      const documentPicker = new picker.DocumentViewPicker(context);
      const selectOptions = new picker.DocumentSelectOptions();
      const uris: string[] = await documentPicker.select(selectOptions);
      if (uris === undefined || uris === null || uris.length === 0) {
        this.setMessage(this.l10n('ohos.p1.msg_no_file_selected', 'No file selected'), false);
        return;
      }
      const libraryDir: string = context.filesDir + '/library';
      if (!fileIo.accessSync(libraryDir)) {
        fileIo.mkdirSync(libraryDir, true);
      }
      let copied: number = 0;
      for (let i = 0; i < uris.length; i++) {
        const uri: string = uris[i];
        const safeName: string = this.safeFileName(uri);
        let destPath: string = libraryDir + '/' + safeName;
        if (fileIo.accessSync(destPath)) {
          destPath = libraryDir + '/' + Date.now().toString() + '_' + i.toString() + '_' + safeName;
        }
        let srcFd: number = -1;
        try {
          try {
            srcFd = fileIo.openSync(uri, fileIo.OpenMode.READ_ONLY).fd;
          } catch (openUriErr) {
            const parsed = new fileUri.FileUri(uri);
            srcFd = fileIo.openSync(parsed.path, fileIo.OpenMode.READ_ONLY).fd;
          }
          fileIo.copyFileSync(srcFd, destPath);
          copied++;
        } finally {
          if (srcFd >= 0) {
            try {
              fileIo.closeSync(srcFd);
            } catch (closeErr) {
              const ce = closeErr as BusinessError;
              hilog.warn(DOMAIN, TAG, 'close picked library fd failed: %{public}s', ce.message);
            }
          }
        }
      }
      if (copied > 0) {
        this.message = '';
        const outcome: BridgeDispatchOutcome = this.dispatchActionOutcome({
          action: 'scan_library_folder',
          folder_id: null,
          path: libraryDir
        });
        if (outcome.ok && !this.eventsContainError(outcome.events) && this.libraryScan.status !== 'failed') {
          this.setMessage(this.l10n('ImportComplete', 'Imported media into the library folder'), false);
        } else if (this.message.length === 0) {
          this.setMessage(this.l10n('ScanFailed', 'Library scan failed'), true);
        }
      }
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.l10n('ImportFailed', 'Failed to import media into the library folder') + ': ' + this.errorMessage(e), true);
    } finally {
      this.pickerActive = false;
    }
  }

  private handlePlayLibraryItem(uri: string): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'play_library_item', uri: uri });
    this.autoDiscoverSubtitles();
  }

  private handleEnqueueLibraryItem(uri: string): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'enqueue_library_item', uri: uri });
  }

  private handlePlayLibraryAll(): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'play_library' });
    this.autoDiscoverSubtitles();
  }

  private handleEnqueueLibraryAll(): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'enqueue_library' });
  }

  private handleToggleFavoriteItem(item: BridgeLibraryItem): void {
    if (!this.favoriteSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({
      action: 'toggle_favorite',
      uri: item.uri,
      title: item.title,
      media_kind: item.media_kind
    });
  }

  private handleToggleCurrentFavorite(): void {
    if (!this.favoriteSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (this.currentUri.length === 0) {
      this.setMessage(this.l10n('NoCurrentMedia', 'Open media first'), true);
      return;
    }
    this.dispatchAction({ action: 'toggle_current_favorite' });
  }

  private handleAddTagToCurrent(): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (this.currentUri.length === 0) {
      this.setMessage(this.l10n('NoCurrentMedia', 'Open media first'), true);
      return;
    }
    const tag: string = this.libraryTagInput.trim();
    if (tag.length === 0) {
      return;
    }
    this.dispatchAction({ action: 'add_media_tag', uri: this.currentUri, tag: tag });
    this.libraryTagInput = '';
  }

  private handleRemoveTagFromCurrent(tag: string): void {
    if (!this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (this.currentUri.length === 0) {
      this.setMessage(this.l10n('NoCurrentMedia', 'Open media first'), true);
      return;
    }
    this.dispatchAction({ action: 'remove_media_tag', uri: this.currentUri, tag: tag });
  }

  private resetSmartPlaylistEditor(): void {
    this.smartEditId = -1;
    this.smartNameInput = '';
    this.smartQueryInput = '';
    this.smartTagInput = '';
    this.smartLimitInput = '50';
    this.smartMediaKind = 'any';
    this.smartWatched = 'any';
    this.smartResume = 'any';
    this.smartSort = 'recently_added';
  }

  private handleOpenNewSmartPlaylist(): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.resetSmartPlaylistEditor();
    this.smartEditorVisible = true;
  }

  private handleEditSmartPlaylist(playlist: BridgeCustomSmartPlaylist): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.smartEditId = playlist.id;
    this.smartNameInput = playlist.name;
    this.smartQueryInput = playlist.query !== undefined && playlist.query !== null ? playlist.query : '';
    this.smartTagInput = playlist.tag !== undefined && playlist.tag !== null ? playlist.tag : '';
    this.smartLimitInput = (playlist.limit !== undefined && playlist.limit !== null ? playlist.limit : 50).toString();
    this.smartMediaKind = playlist.media_kind !== undefined && playlist.media_kind !== null ? playlist.media_kind : 'any';
    this.smartWatched = playlist.watched !== undefined && playlist.watched !== null ? playlist.watched : 'any';
    this.smartResume = playlist.resume !== undefined && playlist.resume !== null ? playlist.resume : 'any';
    this.smartSort = playlist.sort !== undefined && playlist.sort !== null ? playlist.sort : 'recently_added';
    this.smartEditorVisible = true;
  }

  private smartLimitValue(): number {
    const parsed: number = Number(this.smartLimitInput.trim());
    if (!Number.isFinite(parsed) || parsed < 1) {
      return 50;
    }
    return Math.min(500, Math.floor(parsed));
  }

  private handleSaveSmartPlaylist(): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const name: string = this.smartNameInput.trim();
    if (name.length === 0) {
      this.setMessage(this.l10n('SmartPlaylistNameEmpty', 'Smart playlist name cannot be empty'), true);
      return;
    }
    const draft: BridgeCustomSmartPlaylistDraft = {
      name: name,
      media_kind: this.smartMediaKind,
      query: this.smartQueryInput.trim(),
      tag: this.smartTagInput.trim(),
      excluded_tags: '',
      require_all_tags: true,
      watched: this.smartWatched,
      resume: this.smartResume,
      min_play_count: null,
      min_duration_secs: null,
      max_duration_secs: null,
      added_within_days: null,
      sort: this.smartSort,
      limit: this.smartLimitValue(),
      folder_ids: [],
      folder_scope: 'any'
    };
    let outcome: BridgeDispatchOutcome;
    if (this.smartEditId >= 0) {
      const action: BridgeAction = {
        action: 'update_custom_smart_playlist',
        id: this.smartEditId,
        draft: draft
      };
      outcome = this.dispatchActionOutcome(action);
    } else {
      const action: BridgeAction = { action: 'create_custom_smart_playlist', draft: draft };
      outcome = this.dispatchActionOutcome(action);
    }
    if (outcome.ok && !this.eventsContainError(outcome.events)) {
      this.smartEditorVisible = false;
      this.smartEditId = -1;
    }
  }

  private handleDeleteCustomSmartPlaylist(id: number): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (this.smartEditId === id) {
      this.smartEditorVisible = false;
      this.smartEditId = -1;
    }
    this.dispatchAction({ action: 'delete_custom_smart_playlist', id: id });
  }

  private handlePlayHistoryEntry(entry: BridgeHistoryEntry): void {
    if (!this.historySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'play_history', uri: entry.uri });
    this.autoDiscoverSubtitles();
  }

  private handleEnqueueHistoryEntry(entry: BridgeHistoryEntry): void {
    if (!this.historySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'enqueue_history', uri: entry.uri });
  }

  private handleDeleteHistoryEntry(entry: BridgeHistoryEntry): void {
    if (!this.historySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'delete_history', uri: entry.uri });
  }

  private handleClearHistory(): void {
    if (!this.historySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (!this.historyClearArmed) {
      this.historyClearArmed = true;
      return;
    }
    this.historyClearArmed = false;
    this.dispatchAction({ action: 'clear_history' });
  }

  private handleCreateOrRenamePlaylist(): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const name: string = this.playlistNameInput.trim();
    if (name.length === 0) {
      this.setMessage(this.l10n('PlaylistNameEmpty', 'Playlist name cannot be empty'), true);
      return;
    }
    if (this.renamePlaylistId >= 0) {
      const id: number = this.renamePlaylistId;
      this.renamePlaylistId = -1;
      this.dispatchAction({ action: 'rename_saved_playlist', id: id, name: name });
    } else {
      this.dispatchAction({ action: 'create_saved_playlist', name: name });
    }
    this.playlistNameInput = '';
  }

  private handleCancelPlaylistRename(): void {
    this.renamePlaylistId = -1;
    this.playlistNameInput = '';
  }

  private handleStartRenamePlaylist(playlist: BridgeSavedPlaylist): void {
    this.renamePlaylistId = playlist.id;
    this.playlistNameInput = playlist.name;
  }

  private handleSaveQueueAsPlaylist(): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const name: string = this.playlistNameInput.trim();
    if (name.length === 0) {
      this.setMessage(this.l10n('PlaylistNameEmpty', 'Playlist name cannot be empty'), true);
      return;
    }
    this.dispatchAction({
      action: 'save_queue_as_playlist',
      name: name,
      overwrite: this.overwritePlaylistOnSave
    });
  }

  private handlePlaySavedPlaylist(playlistId: number): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'play_saved_playlist', playlist_id: playlistId, position: 0 });
    this.autoDiscoverSubtitles();
  }

  private handleEnqueueSavedPlaylist(playlistId: number): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'enqueue_saved_playlist', playlist_id: playlistId });
  }

  private handleAddCurrentToPlaylist(playlistId: number): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'add_current_to_saved_playlist', playlist_id: playlistId });
  }

  private handleDeleteSavedPlaylist(playlistId: number): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (this.renamePlaylistId === playlistId) {
      this.renamePlaylistId = -1;
    }
    this.dispatchAction({ action: 'delete_saved_playlist', id: playlistId });
  }

  private handleRemoveSavedPlaylistItem(playlistId: number, position: number): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({
      action: 'remove_saved_playlist_item',
      playlist_id: playlistId,
      position: position
    });
  }

  private handlePlaySavedPlaylistItem(playlistId: number, position: number): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'play_saved_playlist', playlist_id: playlistId, position: position });
    this.autoDiscoverSubtitles();
  }

  private handlePlaySmartPlaylist(kind: string): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'play_smart_playlist', kind: kind });
  }

  private handleEnqueueSmartPlaylist(kind: string): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'enqueue_smart_playlist', kind: kind });
  }

  private async pickAndImportM3u(): Promise<void> {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.pickerActive = true;
    try {
      const context = this.getAbilityContext();
      if (context === undefined) {
        this.setMessage(this.l10n('PlaylistImportFailed', 'Failed to import playlist'), true);
        return;
      }
      const documentPicker = new picker.DocumentViewPicker(context);
      const selectOptions = new picker.DocumentSelectOptions();
      const uris: string[] = await documentPicker.select(selectOptions);
      if (uris === undefined || uris === null || uris.length === 0) {
        this.setMessage(this.l10n('ohos.p1.msg_no_file_selected', 'No file selected'), false);
        return;
      }
      const uri: string = uris[0];
      const fileName: string = this.safeFileName(uri).toLowerCase();
      if (!(fileName.endsWith('.m3u') || fileName.endsWith('.m3u8'))) {
        this.setMessage(this.l10n('UnsupportedM3u', 'Choose an .m3u or .m3u8 playlist'), true);
        return;
      }
      const playlistDir: string = context.filesDir + '/playlists';
      if (!fileIo.accessSync(playlistDir)) {
        fileIo.mkdirSync(playlistDir, true);
      }
      const destPath: string = playlistDir + '/' + Date.now().toString() + '_' + this.safeFileName(uri);
      const sourceBaseDir: string = this.sourceDirectoryForUri(uri);
      let srcFd: number = -1;
      try {
        try {
          srcFd = fileIo.openSync(uri, fileIo.OpenMode.READ_ONLY).fd;
        } catch (openUriErr) {
          const parsed = new fileUri.FileUri(uri);
          srcFd = fileIo.openSync(parsed.path, fileIo.OpenMode.READ_ONLY).fd;
        }
        fileIo.copyFileSync(srcFd, destPath);
      } finally {
        if (srcFd >= 0) {
          try {
            fileIo.closeSync(srcFd);
          } catch (closeErr) {
            const ce = closeErr as BusinessError;
            hilog.warn(DOMAIN, TAG, 'close picked playlist fd failed: %{public}s', ce.message);
          }
        }
      }
      const importAction: BridgeAction = { action: 'import_m3u', path: destPath, enqueue: false };
      if (sourceBaseDir.length > 0) {
        importAction.base_dir = sourceBaseDir;
      }
      this.dispatchAction(importAction);
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.l10n('PlaylistImportFailed', 'Failed to import playlist') + ': ' + this.errorMessage(e), true);
    } finally {
      this.pickerActive = false;
    }
  }

  private handleExportM3u(): void {
    if (!this.playlistsSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const context = this.getAbilityContext();
    if (context === undefined) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    const exportDir: string = context.filesDir + '/exports';
    try {
      if (!fileIo.accessSync(exportDir)) {
        fileIo.mkdirSync(exportDir, true);
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'ensure export dir failed: %{public}s', e.message);
    }
    const path: string = exportDir + '/lumina_queue_' + Date.now().toString() + '.m3u';
    this.message = '';
    const outcome: BridgeDispatchOutcome = this.dispatchActionOutcome({ action: 'export_m3u', path: path });
    if (outcome.ok && !this.eventsContainError(outcome.events)) {
      this.setMessage(this.l10n('PlaylistExported', 'Playlist exported') + ': ' + path, false);
    } else if (this.message.length === 0) {
      this.setMessage(this.formatTemplate('ExportFailed', 'Export failed: {0}', [path]), true);
    }
  }

  private handleFavoritesSearch(): void {
    if (!this.favoriteSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'query_favorites', query: this.favoritesQueryInput });
  }

  private handleFavoritesSearchClear(): void {
    this.favoritesQueryInput = '';
    if (this.favoriteSupported) {
      this.dispatchAction({ action: 'query_favorites', query: '' });
    }
  }

  private handlePlayFavoritesAll(): void {
    if (!this.favoriteSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'play_favorites', query: this.favoritesQueryInput });
    this.autoDiscoverSubtitles();
  }

  private handleEnqueueFavoritesAll(): void {
    if (!this.favoriteSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'enqueue_favorites', query: this.favoritesQueryInput });
  }

  private handleRemoveFavoriteItem(uri: string): void {
    if (!this.favoriteSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'remove_favorite', uri: uri });
  }

  private handleGlobalSearch(): void {
    if (!this.searchSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'global_search', query: this.searchQueryInput });
  }

  private handleClearGlobalSearch(): void {
    this.searchQueryInput = '';
    if (this.searchSupported) {
      this.dispatchAction({ action: 'global_search', query: '' });
    }
  }

  private handlePlayFavoriteItem(favorite: BridgeFavorite): void {
    if (!this.favoriteSupported || !this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'play_library_item', uri: favorite.uri });
    this.autoDiscoverSubtitles();
  }

  private handleEnqueueFavoriteItem(favorite: BridgeFavorite): void {
    if (!this.favoriteSupported || !this.librarySupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    this.dispatchAction({ action: 'enqueue_library_item', uri: favorite.uri });
  }

  private handlePlaySearchHit(hit: BridgeGlobalSearchHit): void {
    if (!this.searchSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (hit.playlist_id !== undefined && hit.playlist_id !== null && hit.uri.length === 0) {
      if (!this.playlistsSupported) {
        this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
        return;
      }
      this.dispatchAction({ action: 'play_saved_playlist', playlist_id: hit.playlist_id, position: 0 });
    } else if (hit.uri.length > 0) {
      if (!this.librarySupported) {
        this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
        return;
      }
      this.dispatchAction({ action: 'play_library_item', uri: hit.uri });
      this.autoDiscoverSubtitles();
    }
  }

  private handleEnqueueSearchHit(hit: BridgeGlobalSearchHit): void {
    if (!this.searchSupported) {
      this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
      return;
    }
    if (hit.playlist_id !== undefined && hit.playlist_id !== null && hit.uri.length === 0) {
      if (!this.playlistsSupported) {
        this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
        return;
      }
      this.dispatchAction({ action: 'enqueue_saved_playlist', playlist_id: hit.playlist_id });
    } else if (hit.uri.length > 0) {
      if (!this.librarySupported) {
        this.setMessage(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'), true);
        return;
      }
      this.dispatchAction({ action: 'enqueue_library_item', uri: hit.uri });
    }
  }

  private handleOpen(): void {
    this.pickAndImportMedia(false);
  }

  private handleAddLocal(): void {
    this.pickAndImportMedia(true);
  }

  private async pickAndImportMedia(enqueue: boolean): Promise<void> {
    this.pickerActive = true;
    try {
      const context = this.getAbilityContext();
      if (context === undefined) {
        this.setMessage(this.l10n('ohos.p1.msg_import_failed', 'Failed to copy selected file into the app sandbox'), true);
        return;
      }
      const documentPicker = new picker.DocumentViewPicker(context);
      const selectOptions = new picker.DocumentSelectOptions();
      const uris: string[] = await documentPicker.select(selectOptions);
      if (uris === undefined || uris === null || uris.length === 0) {
        this.setMessage(this.l10n('ohos.p1.msg_no_file_selected', 'No file selected'), false);
        return;
      }
      const uri: string = uris[0];
      const mediaDir: string = context.filesDir + '/media';
      if (!fileIo.accessSync(mediaDir)) {
        fileIo.mkdirSync(mediaDir, true);
      }
      const destPath: string = mediaDir + '/' + Date.now().toString() + '_' + this.safeFileName(uri);
      let srcFd: number = -1;
      try {
        try {
          srcFd = fileIo.openSync(uri, fileIo.OpenMode.READ_ONLY).fd;
        } catch (openUriErr) {
          const parsed = new fileUri.FileUri(uri);
          srcFd = fileIo.openSync(parsed.path, fileIo.OpenMode.READ_ONLY).fd;
        }
        fileIo.copyFileSync(srcFd, destPath);
      } finally {
        if (srcFd >= 0) {
          try {
            fileIo.closeSync(srcFd);
          } catch (closeErr) {
            const ce = closeErr as BusinessError;
            hilog.warn(DOMAIN, TAG, 'close picked fd failed: %{public}s', ce.message);
          }
        }
      }
      const imported: string = this.l10n('ohos.p1.msg_imported', 'Imported file into app sandbox');
      this.setMessage(imported + ': ' + destPath, false);
      if (enqueue) {
        const action: BridgeAction = {
          action: 'enqueue_sources',
          sources: [{ local_path: destPath }]
        };
        this.dispatchAction(action);
      } else {
        const action: BridgeAction = { action: 'open_source', source: { local_path: destPath } };
        this.dispatchAction(action);
        this.autoDiscoverSubtitles();
      }
    } catch (err) {
      const e = err as BusinessError;
      const prefix: string = this.l10n('ohos.p1.msg_import_failed', 'Failed to copy selected file into the app sandbox');
      this.setMessage(prefix + ': ' + this.errorMessage(e), true);
    } finally {
      this.pickerActive = false;
    }
  }

  private sourceDirectoryForUri(uri: string): string {
    try {
      const parsed = new fileUri.FileUri(uri);
      const path: string = parsed.path;
      if (path.length === 0 || path.charAt(0) !== '/') {
        return '';
      }
      const slashIndex: number = path.lastIndexOf('/');
      if (slashIndex <= 0) {
        return '';
      }
      return path.substring(0, slashIndex);
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'sourceDirectoryForUri failed: %{public}s', e.message);
      return '';
    }
  }

  private safeFileName(uri: string): string {
    let name: string = uri;
    const queryIndex: number = name.indexOf('?');
    if (queryIndex >= 0) {
      name = name.substring(0, queryIndex);
    }
    const slashIndex: number = name.lastIndexOf('/');
    if (slashIndex >= 0) {
      name = name.substring(slashIndex + 1);
    }
    if (name.length === 0) {
      name = 'media.bin';
    }
    let sanitized: string = '';
    for (let i = 0; i < name.length; i++) {
      const ch: string = name.charAt(i);
      const code: number = name.charCodeAt(i);
      const isAlphaNum: boolean = (code >= 48 && code <= 57) || (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
      const isSafePunct: boolean = ch === '.' || ch === '_' || ch === '-';
      if (isAlphaNum || isSafePunct || code > 127) {
        sanitized += ch;
      } else {
        sanitized += '_';
      }
    }
    if (sanitized.length === 0) {
      sanitized = 'media.bin';
    }
    if (sanitized.length > 80) {
      sanitized = sanitized.substring(sanitized.length - 80);
    }
    return sanitized;
  }

  private async toggleFullscreen(): Promise<void> {
    const context = this.getAbilityContext();
    if (context === undefined) {
      this.setMessage(this.l10n('ohos.p1.msg_window_unavailable', 'Window is unavailable'), true);
      return;
    }
    try {
      const win = await window.getLastWindow(context);
      const next: boolean = !this.isFullscreen;
      await win.setWindowLayoutFullScreen(next);
      const bars: Array<'status' | 'navigation'> = next ? [] : ['status', 'navigation'];
      await win.setWindowSystemBarEnable(bars);
      this.isFullscreen = next;
      if (next) {
        this.setMessage(this.l10n('ohos.p1.msg_fullscreen_on', 'Fullscreen enabled'), false);
      } else {
        this.setMessage(this.l10n('ohos.p1.msg_fullscreen_off', 'Fullscreen disabled'), false);
      }
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.l10n('ohos.p1.msg_window_failed', 'Window operation failed') + ': ' + this.errorMessage(e), true);
    }
  }

  private async cycleOrientation(): Promise<void> {
    const context = this.getAbilityContext();
    if (context === undefined) {
      this.setMessage(this.l10n('ohos.p1.msg_window_unavailable', 'Window is unavailable'), true);
      return;
    }
    try {
      const win = await window.getLastWindow(context);
      this.orientationStep = (this.orientationStep + 1) % 3;
      let orientation: window.Orientation = window.Orientation.AUTO_ROTATION;
      if (this.orientationStep === 1) {
        orientation = window.Orientation.LANDSCAPE;
      } else if (this.orientationStep === 2) {
        orientation = window.Orientation.PORTRAIT;
      } else {
        orientation = window.Orientation.AUTO_ROTATION;
      }
      this.orientationLabel = this.orientationLabelForStep();
      await win.setPreferredOrientation(orientation);
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.l10n('ohos.p1.msg_orientation_failed', 'Orientation change failed') + ': ' + this.errorMessage(e), true);
    }
  }

  @Builder
  primaryPane() {
    Column({ space: 8 }) {
      Text(this.l10n('ohos.p1.heading', 'Lumina Player - HarmonyOS shell'))
        .fontSize(20)
        .fontWeight(FontWeight.Bold)
        .fontColor(this.primaryTextColor())
        .maxLines(2)
        .width('100%')

      Stack({ alignContent: Alignment.Bottom }) {
        XComponent({
          id: 'luminaVideoSurface',
          type: XComponentType.SURFACE,
          controller: this.surfaceController
        })
          .width('100%')
          .height('100%')
          .backgroundColor($r('app.color.video_background'))
          .onLoad(() => {
            const surfaceId: string = this.surfaceController.getXComponentSurfaceId();
            if (surfaceId.length > 0) {
              this.handleSurfaceBound(surfaceId);
            }
          })

        if (this.subtitleVisible && this.activeSubtitleCueText.length > 0) {
          Text(this.activeSubtitleCueText)
            .fontSize(this.subtitleFontSize())
            .fontColor(this.normalizeHex6(this.subtitleColorHex, '#FFFFFF'))
            .fontWeight(this.subtitleBold ? FontWeight.Bold : FontWeight.Normal)
            .backgroundColor(this.subtitleBackgroundColor())
            .borderColor(this.normalizeHex6(this.subtitleOutlineColorHex, '#000000'))
            .borderWidth(this.subtitleOutlineEnabled ? Math.min(4, Math.max(0, this.subtitleOutlineSize)) : 0)
            .borderRadius(4)
            .padding({ left: 8, right: 8, top: 2, bottom: 2 })
            .margin({ bottom: this.subtitleBottomMargin(), left: 12, right: 12 })
            .maxLines(4)
            .textAlign(TextAlign.Center)
        }
      }
      .width('100%')
      .aspectRatio(VIDEO_ASPECT_RATIO)

      Row({ space: 8 }) {
        if (this.isFullscreen) {
          Button(this.l10n('ohos.p1.btn_exit_fullscreen', 'Exit fullscreen'))
            .id('lumina_focus_fullscreen')
            .fontSize(14)
            .layoutWeight(1)
            .onClick(() => {
              this.toggleFullscreen();
            })
        } else {
          Button(this.l10n('CtxFullscreen', 'Fullscreen'))
            .id('lumina_focus_fullscreen')
            .fontSize(14)
            .layoutWeight(1)
            .onClick(() => {
              this.toggleFullscreen();
            })
        }
        Button(this.l10n('Rotate', 'Rotate')).fontSize(14).layoutWeight(1).onClick(() => {
          this.cycleOrientation();
        })
      }.width('100%')

      Row({ space: 8 }) {
        Text(this.l10n('ohos.p1.label_orientation', 'Orientation'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.orientationLabel)
          .fontSize(13)
          .fontColor(this.primaryTextColor())
      }.width('100%')
    }
    .width('100%')
  }

  @Builder
  transportSection() {
    Column({ space: 8 }) {
      Row({ space: 8 }) {
        Button(this.l10n('CtxOpen', 'Open'))
          .id('lumina_focus_open')
          .fontSize(14)
          .layoutWeight(1)
          .onClick(() => {
            this.handleOpen();
          })
        Button(this.l10n('ohos.p1.btn_add_local', 'Add to queue')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleAddLocal();
        })
      }.width('100%')

      Row({ space: 8 }) {
        Button(this.l10n('Play', 'Play'))
          .id('lumina_focus_play')
          .fontSize(14)
          .layoutWeight(1)
          .onClick(() => {
            this.handlePlay();
          })
        Button(this.l10n('Pause', 'Pause')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handlePause();
        })
        Button(this.l10n('ohos.p1.btn_toggle_play', 'Play/Pause')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleTogglePlay();
        })
        Button(this.l10n('ohos.p1.btn_stop', 'Stop')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleStop();
        })
      }.width('100%')

      Row({ space: 8 }) {
        Button(this.l10n('ohos.p1.btn_seek_back', 'Seek -10s'))
          .id('lumina_focus_seek_back')
          .fontSize(14)
          .layoutWeight(1)
          .onClick(() => {
            this.handleSeek(-10);
          })
        Button(this.l10n('ohos.p1.btn_seek_forward', 'Seek +10s'))
          .id('lumina_focus_seek_forward')
          .fontSize(14)
          .layoutWeight(1)
          .onClick(() => {
            this.handleSeek(10);
          })
      }.width('100%')

      Row({ space: 8 }) {
        Button(this.l10n('ohos.p1.btn_volume_down', 'Volume -')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleVolumeStep(-10);
        })
        Button(this.l10n('ohos.p1.btn_volume_up', 'Volume +')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleVolumeStep(10);
        })
        Button(this.l10n('ohos.p1.btn_mute', 'Mute')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleMute();
        })
        Button(this.l10n('StatsSpeed', 'Speed')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleSpeedCycle();
        })
      }.width('100%')
    }
    .width('100%')
  }

  @Builder
  urlSection() {
    Column({ space: 6 }) {
      Row({ space: 8 }) {
        Text(this.l10n('ohos.p1.label_url', 'Media URL'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.l10n('ohos.p1.url_placeholder', 'http(s):// or file:// URL'))
          .fontSize(12)
          .fontColor(this.secondaryTextColor())
          .maxLines(1)
          .layoutWeight(1)
      }.width('100%')

      TextInput({
        placeholder: this.l10n('ohos.p1.url_placeholder', 'http(s):// or file:// URL'),
        text: this.urlInput
      })
        .fontSize(14)
        .fontColor(this.primaryTextColor())
        .backgroundColor(this.cardBackgroundColor())
        .onFocus(() => {
          this.textInputFocused = true;
        })
        .onBlur(() => {
          this.textInputFocused = false;
        })
        .onChange((value: string) => {
          this.urlInput = value;
        })
        .width('100%')

      Row({ space: 8 }) {
        Button(this.l10n('ohos.p1.btn_open_url', 'Open URL')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleOpenUrl(false);
        })
        Button(this.l10n('ohos.p1.btn_enqueue_url', 'Add URL')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleOpenUrl(true);
        })
      }.width('100%')

      if (this.networkNoticeText.length > 0) {
        Text(this.networkNoticeText)
          .fontSize(13)
          .fontColor(this.warningTextColor())
          .maxLines(2)
          .width('100%')
      }
    }
    .width('100%')
  }

  @Builder
  trackSection() {
    Column({ space: 6 }) {
      Row({ space: 8 }) {
        Button(this.l10n('ohos.p1.btn_audio_track', 'Audio track'))
          .fontSize(14)
          .layoutWeight(1)
          .enabled(this.trackSelectSupported && this.audioTrackCount > 0)
          .onClick(() => {
            this.handleAudioTrackCycle();
          })
        Button(this.l10n('ohos.p1.btn_subtitle_track', 'Subtitle track'))
          .fontSize(14)
          .layoutWeight(1)
          .enabled(this.trackSelectSupported && this.subtitleTrackCount > 0)
          .onClick(() => {
            this.handleSubtitleTrackCycle();
          })
      }.width('100%')

      Row({ space: 8 }) {
        Text(this.l10n('Audio', 'Audio'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.audioTrackText)
          .fontSize(13)
          .fontColor(this.primaryTextColor())
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .layoutWeight(1)
      }.width('100%')

      Row({ space: 8 }) {
        Text(this.l10n('ohos.p1.label_subtitle', 'Subtitle'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.subtitleTrackText)
          .fontSize(13)
          .fontColor(this.primaryTextColor())
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .layoutWeight(1)
      }.width('100%')

      if (this.trackNoticeText.length > 0) {
        Text(this.trackNoticeText)
          .fontSize(13)
          .fontColor(this.warningTextColor())
          .maxLines(2)
          .width('100%')
      }
    }
    .width('100%')
  }

  @Builder
  playlistSection() {
    Column({ space: 6 }) {
      Row({ space: 8 }) {
        Text(this.l10n('Queue', 'Queue'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.playlistText)
          .fontSize(14)
          .fontColor(this.primaryTextColor())
          .layoutWeight(1)
        Text(this.l10n('ohos.p1.label_repeat', 'Repeat') + ': ' + this.repeatText)
          .fontSize(13)
          .fontColor(this.secondaryTextColor())
          .maxLines(1)
      }.width('100%')

      Row({ space: 8 }) {
        Button(this.l10n('ohos.p1.btn_prev', 'Previous')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handlePreviousTrack();
        })
        Button(this.l10n('ohos.p1.btn_next', 'Next')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleNextTrack();
        })
        Button(this.l10n('ohos.p1.btn_repeat', 'Repeat')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleRepeatCycle();
        })
        Button(this.l10n('ohos.p1.btn_clear_queue', 'Clear queue')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleClearPlaylist();
        })
      }.width('100%')

      Row({ space: 4 }) {
        Button(this.l10n('LibrarySortName', 'Name'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.playlistItems.length > 0)
          .onClick(() => {
            this.handleQueueSort('title_asc');
          })
        Button(this.l10n('OsdQueueSortTitleDesc', 'Z–A'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.playlistItems.length > 0)
          .onClick(() => {
            this.handleQueueSort('title_desc');
          })
        Button(this.l10n('LibrarySortDuration', 'Duration'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.playlistItems.length > 0)
          .onClick(() => {
            this.handleQueueSort('duration_desc');
          })
      }.width('100%')
      Row({ space: 4 }) {
        Button(this.l10n('QueueReverse', 'Reverse'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.playlistItems.length > 0)
          .onClick(() => {
            this.handleQueueReverse();
          })
        Button(this.l10n('QueueDeduplicate', 'Deduplicate'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.playlistItems.length > 0)
          .onClick(() => {
            this.handleQueueDeduplicate();
          })
      }.width('100%')

      if (this.playlistItems.length === 0) {
        Text(this.l10n('ohos.p1.empty_playlist', '0 items'))
          .fontSize(13)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      } else {
        Column({ space: 4 }) {
          ForEach(this.playlistItems, (item: UiPlaylistItem) => {
            Row({ space: 6 }) {
              Column({ space: 2 }) {
                Text(item.title)
                  .fontSize(13)
                  .fontColor(this.primaryTextColor())
                  .maxLines(1)
                  .textOverflow({ overflow: TextOverflow.Ellipsis })
                  .width('100%')
                if (item.detail.length > 0 || item.isCurrent) {
                  Text((item.isCurrent ? this.l10n('NotificationNowPlaying', 'Now playing') + ' ' : '') + item.detail)
                    .fontSize(11)
                    .fontColor(this.secondaryTextColor())
                    .maxLines(1)
                    .width('100%')
                }
              }
              .layoutWeight(1)
              .alignItems(HorizontalAlign.Start)

              Button(this.l10n('ohos.queue.moveUp', 'Move Up'))
                .fontSize(9)
                .enabled(item.index > 0)
                .onClick(() => {
                  this.handleQueueMove(item.index, item.index - 1);
                })
              Button(this.l10n('ohos.queue.moveDown', 'Move Down'))
                .fontSize(9)
                .enabled(item.index < this.playlistItems.length - 1)
                .onClick(() => {
                  this.handleQueueMove(item.index, item.index + 1);
                })
              Button(this.l10n('Play', 'Play')).fontSize(12).onClick(() => {
                this.handlePlayIndex(item.index);
              })
              Button(this.l10n('Remove', 'Remove')).fontSize(12).onClick(() => {
                this.handleRemovePlaylistItem(item.index);
              })
            }
            .width('100%')
            .padding(6)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(6)
          }, (item: UiPlaylistItem) => item.key)
        }
        .width('100%')
      }
    }
    .width('100%')
  }

  @Builder
  contentSection() {
    Column({ space: 8 }) {
      Row({ space: 4 }) {
        Button(this.l10n('Library', 'Library'))
          .fontSize(11)
          .layoutWeight(1)
          .backgroundColor(this.contentTab === 'library' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.contentTab === 'library' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.contentTab = 'library';
          })
        Button(this.l10n('History', 'History'))
          .fontSize(11)
          .layoutWeight(1)
          .backgroundColor(this.contentTab === 'history' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.contentTab === 'history' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.contentTab = 'history';
          })
        Button(this.l10n('Saved', 'Saved'))
          .fontSize(11)
          .layoutWeight(1)
          .backgroundColor(this.contentTab === 'saved' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.contentTab === 'saved' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.contentTab = 'saved';
          })
        Button(this.l10n('Favorites', 'Favorites'))
          .fontSize(11)
          .layoutWeight(1)
          .backgroundColor(this.contentTab === 'favorites' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.contentTab === 'favorites' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.contentTab = 'favorites';
          })
        Button(this.l10n('Search', 'Search'))
          .fontSize(11)
          .layoutWeight(1)
          .backgroundColor(this.contentTab === 'search' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.contentTab === 'search' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.contentTab = 'search';
          })
      }.width('100%')

      if (this.contentTab === 'library') {
        this.libraryContent()
      } else if (this.contentTab === 'history') {
        this.historyContent()
      } else if (this.contentTab === 'saved') {
        this.savedContent()
      } else if (this.contentTab === 'favorites') {
        this.favoritesContent()
      } else {
        this.searchContent()
      }
    }
    .width('100%')
    .padding(10)
    .backgroundColor(this.cardBackgroundColor())
    .borderRadius(8)
    .borderColor(this.accentBorder())
    .borderWidth(1)
  }

  @Builder
  libraryContent() {
    Column({ space: 6 }) {
      Text(this.l10n('P2LibraryScanHint', 'Scan library folders for local media'))
        .fontSize(12)
        .fontColor(this.secondaryTextColor())
        .width('100%')
      if (!this.librarySupported) {
        Text(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }
      Row({ space: 6 }) {
        Button(this.l10n('ImportMedia', 'Import Media…'))
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .onClick(() => {
            this.pickAndImportLibraryMedia();
          })
        Button(this.l10n('Rescan', 'Rescan'))
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .onClick(() => {
            this.handleRescanLibraryFolders();
          })
      }.width('100%')

      if (this.libraryScanText().length > 0) {
        Text(this.libraryScanText())
          .fontSize(11)
          .fontColor(this.warningTextColor())
          .width('100%')
      }

      if (this.libraryFolders.length === 0) {
        Text(this.l10n('LibraryNoFolders', 'No library folders yet'))
          .fontSize(12)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Text(this.l10n('LibraryNoFoldersHint', 'Add a folder to index your local media.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      } else {
        Column({ space: 4 }) {
          ForEach(this.libraryFolders, (folder: BridgeLibraryFolder) => {
            Row({ space: 6 }) {
              Column({ space: 2 }) {
                Text(folder.path)
                  .fontSize(11)
                  .fontColor(this.primaryTextColor())
                  .maxLines(1)
                  .textOverflow({ overflow: TextOverflow.Ellipsis })
                  .width('100%')
                Text(this.itemCountText(folder.item_count))
                  .fontSize(10)
                  .fontColor(this.secondaryTextColor())
                  .width('100%')
              }
              .layoutWeight(1)
              .alignItems(HorizontalAlign.Start)

              Button(this.l10n('Rescan', 'Rescan'))
                .fontSize(10)
                .enabled(this.librarySupported)
                .onClick(() => {
                  this.handleRescanLibraryFolder(folder.id);
                })
              Button(this.l10n('Remove', 'Remove'))
                .fontSize(10)
                .enabled(this.librarySupported)
                .onClick(() => {
                  this.handleRemoveLibraryFolder(folder.id);
                })
            }
            .width('100%')
            .padding(5)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(5)
            .borderColor(this.accentBorder())
            .borderWidth(1)
          }, (folder: BridgeLibraryFolder) => this.libraryFolderKey(folder))
        }.width('100%')
      }

      Text(this.l10n('P2LibraryViewMode', 'View mode'))
        .fontSize(12)
        .fontWeight(FontWeight.Medium)
        .fontColor(this.primaryTextColor())
        .width('100%')
      Row({ space: 4 }) {
        Button(this.l10n('LibraryViewGrid', 'Grid'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryViewMode === 'grid' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryViewMode === 'grid' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.libraryViewMode = 'grid';
          })
        Button(this.l10n('LibraryViewList', 'List'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryViewMode === 'list' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryViewMode === 'list' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.libraryViewMode = 'list';
          })
      }.width('100%')

      Row({ space: 4 }) {
        TextInput({
          placeholder: this.l10n('SearchLibraryPlaceholder', 'Search library…'),
          text: this.libraryQueryInput
        })
          .fontSize(12)
          .fontColor(this.primaryTextColor())
          .backgroundColor(this.cardBackgroundColor())
          .layoutWeight(1)
          .onFocus(() => {
            this.textInputFocused = true;
          })
          .onBlur(() => {
            this.textInputFocused = false;
          })
          .onChange((value: string) => {
            this.libraryQueryInput = value;
          })
        Button(this.l10n('Search', 'Search'))
          .fontSize(11)
          .enabled(this.librarySupported)
          .onClick(() => {
            this.handleLibrarySearch();
          })
        Button(this.l10n('Clear', 'Clear'))
          .fontSize(11)
          .enabled(this.librarySupported)
          .onClick(() => {
            this.handleLibrarySearchClear();
          })
      }.width('100%')

      Row({ space: 4 }) {
        Button(this.l10n('All', 'All'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryKindFilter === 'all' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryKindFilter === 'all' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibraryKindChange('all');
          })
        Button(this.l10n('Video', 'Video'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryKindFilter === 'video' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryKindFilter === 'video' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibraryKindChange('video');
          })
        Button(this.l10n('Audio', 'Audio'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryKindFilter === 'audio' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryKindFilter === 'audio' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibraryKindChange('audio');
          })
      }.width('100%')

      Row({ space: 4 }) {
        Button(this.l10n('LibraryWatchedAll', 'All'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryWatchedFilter === 'all' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryWatchedFilter === 'all' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibraryWatchedChange('all');
          })
        Button(this.l10n('LibraryUnwatched', 'Unwatched'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryWatchedFilter === 'unwatched' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryWatchedFilter === 'unwatched' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibraryWatchedChange('unwatched');
          })
        Button(this.l10n('LibraryWatched', 'Watched'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryWatchedFilter === 'watched' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryWatchedFilter === 'watched' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibraryWatchedChange('watched');
          })
      }.width('100%')

      Row({ space: 4 }) {
        Button(this.l10n('LibrarySortName', 'Name'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.librarySort === 'title_asc' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.librarySort === 'title_asc' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibrarySortChange('title_asc');
          })
        Button(this.l10n('LibrarySortRecent', 'Recent'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.librarySort === 'recently_added' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.librarySort === 'recently_added' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibrarySortChange('recently_added');
          })
        Button(this.l10n('LibrarySortDuration', 'Duration'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.librarySort === 'duration_desc' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.librarySort === 'duration_desc' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibrarySortChange('duration_desc');
          })
      }.width('100%')

      Row({ space: 4 }) {
        Button(this.l10n('AllTags', 'All Tags'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .backgroundColor(this.libraryTagFilter.length === 0 ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.libraryTagFilter.length === 0 ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLibraryTagFilter('');
          })
      }.width('100%')
      if (this.allTags.length > 0) {
        GridRow({ columns: 12, gutter: 4 }) {
          ForEach(this.allTags, (tag: string) => {
            GridCol({ span: 4 }) {
              Button(tag)
                .fontSize(10)
                .width('100%')
                .enabled(this.librarySupported)
                .backgroundColor(this.libraryTagFilter === tag ? this.accentSolid() : this.cardBackgroundColor())
                .fontColor(this.libraryTagFilter === tag ? '#FFFFFF' : this.primaryTextColor())
                .onClick(() => {
                  this.handleLibraryTagFilter(tag);
                })
            }
          }, (tag: string) => tag)
        }.width('100%')
      }

      Row({ space: 4 }) {
        Button(this.isFavorite
          ? this.l10n('Unfavorite', 'Unfavorite')
          : this.l10n('Favorite', 'Favorite'))
          .fontSize(11)
          .enabled(this.favoriteSupported && this.currentUri.length > 0)
          .onClick(() => {
            this.handleToggleCurrentFavorite();
          })
        TextInput({
          placeholder: this.l10n('LibraryTagPlaceholder', 'Add tag…'),
          text: this.libraryTagInput
        })
          .fontSize(11)
          .fontColor(this.primaryTextColor())
          .backgroundColor(this.cardBackgroundColor())
          .layoutWeight(1)
          .onFocus(() => {
            this.textInputFocused = true;
          })
          .onBlur(() => {
            this.textInputFocused = false;
          })
          .onChange((value: string) => {
            this.libraryTagInput = value;
          })
        Button(this.l10n('Add', 'Add'))
          .fontSize(11)
          .enabled(this.librarySupported)
          .onClick(() => {
            this.handleAddTagToCurrent();
          })
      }.width('100%')

      if (this.currentMediaTags().length > 0) {
        Column({ space: 3 }) {
          Text(this.l10n('InfoTags', 'Tags'))
            .fontSize(11)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.primaryTextColor())
            .width('100%')
          ForEach(this.currentMediaTags(), (tag: string) => {
            Row({ space: 4 }) {
              Text(tag)
                .fontSize(11)
                .fontColor(this.accentSolid())
                .layoutWeight(1)
              Button(this.l10n('Remove', 'Remove'))
                .fontSize(10)
                .enabled(this.librarySupported)
                .onClick(() => {
                  this.handleRemoveTagFromCurrent(tag);
                })
            }
            .width('100%')
          }, (tag: string) => this.currentUri + '|' + tag)
        }.width('100%')
      }

      Row({ space: 4 }) {
        if (this.libraryMatchCount > 0) {
          Text(this.formatTemplate('LibraryMatchedCount', '{0} matched', [this.libraryMatchCount.toString()]))
            .fontSize(11)
            .fontColor(this.secondaryTextColor())
            .layoutWeight(1)
        }
      }.width('100%')
      Row({ space: 4 }) {
        Button(this.l10n('PlayAll', 'Play All'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.librarySupported && this.libraryItems.length > 0)
          .onClick(() => {
            this.handlePlayLibraryAll();
          })
        Button(this.l10n('EnqueueAll', 'Enqueue All'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.librarySupported && this.libraryItems.length > 0)
          .onClick(() => {
            this.handleEnqueueLibraryAll();
          })
      }.width('100%')

      if (this.libraryItems.length === 0) {
        Text(this.l10n('LibraryNoItems', 'No library items'))
          .fontSize(12)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Text(this.l10n('LibraryNoItemsHint', 'Add a folder or adjust your search and filters.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      } else if (this.libraryViewMode === 'grid') {
        GridRow({ columns: 12, gutter: 6 }) {
          ForEach(this.libraryItems, (item: BridgeLibraryItem) => {
            GridCol({ span: this.isWideLayout ? 4 : 6 }) {
              this.libraryItemCard(item)
            }
          }, (item: BridgeLibraryItem) => this.libraryItemKey(item))
        }.width('100%')
      } else {
        Column({ space: 4 }) {
          ForEach(this.libraryItems, (item: BridgeLibraryItem) => {
            this.libraryItemCard(item)
          }, (item: BridgeLibraryItem) => this.libraryItemKey(item))
        }.width('100%')
      }
    }.width('100%')
  }

  @Builder
  libraryItemCard(item: BridgeLibraryItem) {
    Column({ space: 4 }) {
      Stack({ alignContent: Alignment.Center }) {
        Column({ space: 2 }) {
          Text(this.mediaKindLabel(item.media_kind))
            .fontSize(12)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.primaryTextColor())
          if (item.duration_secs !== undefined && item.duration_secs !== null && item.duration_secs > 0) {
            Text(this.formatTime(item.duration_secs))
              .fontSize(10)
              .fontColor(this.secondaryTextColor())
          }
        }
      }
      .width('100%')
      .aspectRatio(this.libraryItemAspectRatio(item))
      .backgroundColor(this.accentSoft())
      .borderRadius(6)
      .borderColor(this.accentBorder())
      .borderWidth(1)

      Text(item.title.length > 0 ? item.title : item.uri)
        .fontSize(12)
        .fontWeight(FontWeight.Medium)
        .fontColor(this.primaryTextColor())
        .maxLines(2)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
        .width('100%')
      Text(this.libraryItemDetail(item))
        .fontSize(10)
        .fontColor(this.secondaryTextColor())
        .maxLines(2)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
        .width('100%')
      if (item.resume.position_secs > 0) {
        Stack({ alignContent: Alignment.Start }) {
          Row().width('100%').height(3).backgroundColor(this.cardBackgroundColor())
          if (item.resume.progress_percent !== undefined && item.resume.progress_percent !== null && item.resume.progress_percent > 0) {
            Row()
              .width(this.progressWidth(item.resume.progress_percent))
              .height(3)
              .backgroundColor(this.accentSolid())
          }
        }
        .width('100%')
        .height(3)
        .borderRadius(2)
        Text(this.libraryResumeDetail(item))
          .fontSize(10)
          .fontColor(this.secondaryTextColor())
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .width('100%')
      }
      if (item.tags.length > 0) {
        Text(item.tags.join(' · '))
          .fontSize(10)
          .fontColor(this.accentSolid())
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .width('100%')
      }
      Row({ space: 2 }) {
        Button(this.l10n('Play', 'Play'))
          .fontSize(9)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .onClick(() => {
            this.handlePlayLibraryItem(item.uri);
          })
        Button(this.l10n('Enqueue', 'Enqueue'))
          .fontSize(9)
          .layoutWeight(1)
          .enabled(this.librarySupported)
          .onClick(() => {
            this.handleEnqueueLibraryItem(item.uri);
          })
        Button(item.favorite
          ? this.l10n('Unfavorite', 'Unfavorite')
          : this.l10n('Favorite', 'Favorite'))
          .fontSize(9)
          .layoutWeight(1)
          .enabled(this.favoriteSupported)
          .onClick(() => {
            this.handleToggleFavoriteItem(item);
          })
      }.width('100%')
    }
    .width('100%')
    .padding(6)
    .backgroundColor(this.cardBackgroundColor())
    .borderRadius(6)
    .borderColor(this.accentBorder())
    .borderWidth(1)
  }

  @Builder
  historyEntryRow(entry: BridgeHistoryEntry, allowRemove: boolean) {
    Column({ space: 4 }) {
      Text(entry.title.length > 0 ? entry.title : entry.uri)
        .fontSize(12)
        .fontWeight(FontWeight.Medium)
        .fontColor(this.primaryTextColor())
        .maxLines(2)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
        .width('100%')
      Text(this.historyDetailText(entry))
        .fontSize(10)
        .fontColor(this.secondaryTextColor())
        .maxLines(2)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
        .width('100%')
      if (entry.progress_percent !== undefined && entry.progress_percent !== null && entry.progress_percent > 0) {
        Stack({ alignContent: Alignment.Start }) {
          Row().width('100%').height(3).backgroundColor(this.cardBackgroundColor())
          Row()
            .width(this.progressWidth(entry.progress_percent))
            .height(3)
            .backgroundColor(this.accentSolid())
        }
        .width('100%')
        .height(3)
        .borderRadius(2)
      }
      Row({ space: 3 }) {
        Button(this.l10n('Play', 'Play'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.historySupported)
          .onClick(() => {
            this.handlePlayHistoryEntry(entry);
          })
        Button(this.l10n('Enqueue', 'Enqueue'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.historySupported)
          .onClick(() => {
            this.handleEnqueueHistoryEntry(entry);
          })
        if (allowRemove) {
          Button(this.l10n('P2RemoveFromHistory', 'Remove from History'))
            .fontSize(9)
            .layoutWeight(1)
            .enabled(this.historySupported)
            .onClick(() => {
              this.handleDeleteHistoryEntry(entry);
            })
        }
      }.width('100%')
    }
    .width('100%')
    .padding(6)
    .backgroundColor(this.cardBackgroundColor())
    .borderRadius(6)
    .borderColor(this.accentBorder())
    .borderWidth(1)
  }

  @Builder
  historyContent() {
    Column({ space: 6 }) {
      Row({ space: 6 }) {
        Text(this.l10n('History', 'History'))
          .fontSize(14)
          .fontWeight(FontWeight.Bold)
          .fontColor(this.primaryTextColor())
          .layoutWeight(1)
        Button(this.historyClearArmed
          ? this.l10n('P2ClearHistoryConfirm', 'Clear all playback history?')
          : this.l10n('P2ClearHistory', 'Clear History'))
          .fontSize(10)
          .enabled(this.historySupported && this.historyEntries.length > 0)
          .backgroundColor(this.historyClearArmed ? this.warningTextColor() : this.cardBackgroundColor())
          .fontColor(this.historyClearArmed ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleClearHistory();
          })
      }.width('100%')
      if (!this.historySupported) {
        Text(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }
      if (this.continueWatching.length > 0) {
        Text(this.l10n('WelcomeContinueWatching', 'Continue Watching'))
          .fontSize(12)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Column({ space: 4 }) {
          ForEach(this.continueWatching, (entry: BridgeHistoryEntry) => {
            this.historyEntryRow(entry, false)
          }, (entry: BridgeHistoryEntry) => this.historyEntryKey('cw', entry))
        }.width('100%')
      }
      if (this.historyEntries.length === 0) {
        Text(this.l10n('HistoryEmpty', 'No playback history yet'))
          .fontSize(12)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Text(this.l10n('HistoryEmptyHint', 'Media you play shows up here with its resume position.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      } else {
        Column({ space: 4 }) {
          ForEach(this.historyEntries, (entry: BridgeHistoryEntry) => {
            this.historyEntryRow(entry, true)
          }, (entry: BridgeHistoryEntry) => this.historyEntryKey('history', entry))
        }.width('100%')
      }
    }.width('100%')
  }

  @Builder
  savedContent() {
    Column({ space: 6 }) {
      if (!this.playlistsSupported) {
        Text(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }
      TextInput({
        placeholder: this.l10n('PlaylistNamePlaceholder', 'Playlist name'),
        text: this.playlistNameInput
      })
        .fontSize(12)
        .fontColor(this.primaryTextColor())
        .backgroundColor(this.cardBackgroundColor())
        .width('100%')
        .onFocus(() => {
          this.textInputFocused = true;
        })
        .onBlur(() => {
          this.textInputFocused = false;
        })
        .onChange((value: string) => {
          this.playlistNameInput = value;
        })
      Row({ space: 4 }) {
        Button(this.renamePlaylistId >= 0
          ? this.l10n('Rename', 'Rename')
          : this.l10n('Create', 'Create'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.playlistsSupported)
          .onClick(() => {
            this.handleCreateOrRenamePlaylist();
          })
        if (this.renamePlaylistId >= 0) {
          Button(this.l10n('Cancel', 'Cancel'))
            .fontSize(11)
            .layoutWeight(1)
            .enabled(this.playlistsSupported)
            .onClick(() => {
              this.handleCancelPlaylistRename();
            })
        }
      }.width('100%')
      Text(this.renamePlaylistId >= 0
        ? this.l10n('PlaylistRenameHint', 'Enter a new name for this playlist.')
        : this.l10n('PlaylistCreateHint', 'Create an empty named playlist.'))
        .fontSize(10)
        .fontColor(this.secondaryTextColor())
        .width('100%')
      Row({ space: 4 }) {
        Button(this.l10n('SavedSaveQueue', 'Save Queue'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.playlistsSupported)
          .onClick(() => {
            this.handleSaveQueueAsPlaylist();
          })
        Button(this.l10n('PlaylistOverwriteTitle', 'Replace Playlist'))
          .fontSize(10)
          .layoutWeight(1)
          .enabled(this.playlistsSupported)
          .backgroundColor(this.overwritePlaylistOnSave ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.overwritePlaylistOnSave ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.overwritePlaylistOnSave = !this.overwritePlaylistOnSave;
          })
      }.width('100%')
      if (this.overwritePlaylistOnSave) {
        Text(this.l10n('PlaylistOverwriteHint', 'A playlist with this name already exists. Saving will replace its items.'))
          .fontSize(10)
          .fontColor(this.warningTextColor())
          .width('100%')
      }
      Row({ space: 4 }) {
        Button(this.l10n('PlaylistImport', 'Import M3U'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.playlistsSupported)
          .onClick(() => {
            this.pickAndImportM3u();
          })
        Button(this.l10n('PlaylistExport', 'Export M3U'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.playlistsSupported)
          .onClick(() => {
            this.handleExportM3u();
          })
      }.width('100%')

      Row({ space: 4 }) {
        Button(this.l10n('SmartPlaylistNew', 'New Smart Playlist'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.playlistsSupported)
          .onClick(() => {
            this.handleOpenNewSmartPlaylist();
          })
      }.width('100%')
      if (this.smartEditorVisible) {
        Column({ space: 4 }) {
          Text(this.smartEditId >= 0
            ? this.l10n('SmartPlaylistEditTitle', 'Edit Smart Playlist')
            : this.l10n('SmartPlaylistNew', 'New Smart Playlist'))
            .fontSize(12)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.primaryTextColor())
            .width('100%')
          Text(this.smartEditId >= 0
            ? this.l10n('SmartPlaylistEditHint', 'Update the rules for this smart playlist.')
            : this.l10n('SmartPlaylistCreateHint', 'Filter the library with dynamic rules.'))
            .fontSize(10)
            .fontColor(this.secondaryTextColor())
            .width('100%')
          TextInput({
            placeholder: this.l10n('SmartPlaylistNamePlaceholder', 'Smart playlist name'),
            text: this.smartNameInput
          })
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .backgroundColor(this.cardBackgroundColor())
            .width('100%')
            .onFocus(() => {
              this.textInputFocused = true;
            })
            .onBlur(() => {
              this.textInputFocused = false;
            })
            .onChange((value: string) => {
              this.smartNameInput = value;
            })
          TextInput({
            placeholder: this.l10n('SmartPlaylistQueryPlaceholder', 'Search title, artist, album or URI'),
            text: this.smartQueryInput
          })
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .backgroundColor(this.cardBackgroundColor())
            .width('100%')
            .onFocus(() => {
              this.textInputFocused = true;
            })
            .onBlur(() => {
              this.textInputFocused = false;
            })
            .onChange((value: string) => {
              this.smartQueryInput = value;
            })
          TextInput({
            placeholder: this.l10n('SmartPlaylistTagPlaceholder', 'Comma-separated tags (optional)'),
            text: this.smartTagInput
          })
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .backgroundColor(this.cardBackgroundColor())
            .width('100%')
            .onFocus(() => {
              this.textInputFocused = true;
            })
            .onBlur(() => {
              this.textInputFocused = false;
            })
            .onChange((value: string) => {
              this.smartTagInput = value;
            })
          Row({ space: 4 }) {
            Text(this.l10n('SmartPlaylistLimitLabel', 'Item limit (1–500)'))
              .fontSize(11)
              .fontColor(this.primaryTextColor())
              .layoutWeight(1)
            TextInput({
              placeholder: this.l10n('SmartPlaylistLimitLabel', 'Item limit (1–500)'),
              text: this.smartLimitInput
            })
              .fontSize(11)
              .fontColor(this.primaryTextColor())
              .backgroundColor(this.cardBackgroundColor())
              .width(72)
              .onFocus(() => {
                this.textInputFocused = true;
              })
              .onBlur(() => {
                this.textInputFocused = false;
              })
              .onChange((value: string) => {
                this.smartLimitInput = value;
              })
          }.width('100%')
          Text(this.l10n('SmartPlaylistMediaKindLabel', 'Media kind'))
            .fontSize(11)
            .fontColor(this.primaryTextColor())
            .width('100%')
          Row({ space: 3 }) {
            Button(this.l10n('SmartPlaylistMediaAny', 'Any'))
              .fontSize(10)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartMediaKind === 'any' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartMediaKind === 'any' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartMediaKind = 'any';
              })
            Button(this.l10n('SmartPlaylistMediaVideo', 'Video'))
              .fontSize(10)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartMediaKind === 'video' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartMediaKind === 'video' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartMediaKind = 'video';
              })
            Button(this.l10n('SmartPlaylistMediaAudio', 'Audio'))
              .fontSize(10)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartMediaKind === 'audio' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartMediaKind === 'audio' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartMediaKind = 'audio';
              })
          }.width('100%')
          Text(this.l10n('SmartPlaylistWatchedLabel', 'Watched state'))
            .fontSize(11)
            .fontColor(this.primaryTextColor())
            .width('100%')
          Row({ space: 3 }) {
            Button(this.l10n('SmartPlaylistWatchedAny', 'Any'))
              .fontSize(10)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartWatched === 'any' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartWatched === 'any' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartWatched = 'any';
              })
            Button(this.l10n('SmartPlaylistWatchedWatched', 'Watched'))
              .fontSize(10)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartWatched === 'watched' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartWatched === 'watched' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartWatched = 'watched';
              })
            Button(this.l10n('SmartPlaylistWatchedUnwatched', 'Unwatched'))
              .fontSize(10)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartWatched === 'unwatched' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartWatched === 'unwatched' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartWatched = 'unwatched';
              })
          }.width('100%')
          Text(this.l10n('SmartPlaylistResumeLabel', 'Resume state'))
            .fontSize(11)
            .fontColor(this.primaryTextColor())
            .width('100%')
          Row({ space: 3 }) {
            Button(this.l10n('SmartPlaylistResumeAny', 'Any'))
              .fontSize(10)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartResume === 'any' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartResume === 'any' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartResume = 'any';
              })
            Button(this.l10n('SmartPlaylistResumeInProgress', 'In progress'))
              .fontSize(9)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartResume === 'in_progress' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartResume === 'in_progress' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartResume = 'in_progress';
              })
            Button(this.l10n('SmartPlaylistResumeNotInProgress', 'Not in progress'))
              .fontSize(9)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartResume === 'not_in_progress' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartResume === 'not_in_progress' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartResume = 'not_in_progress';
              })
          }.width('100%')
          Text(this.l10n('SmartPlaylistSortLabel', 'Sort'))
            .fontSize(11)
            .fontColor(this.primaryTextColor())
            .width('100%')
          Row({ space: 3 }) {
            Button(this.l10n('SmartPlaylistSortRecentlyAdded', 'Recently Added'))
              .fontSize(9)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartSort === 'recently_added' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartSort === 'recently_added' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartSort = 'recently_added';
              })
            Button(this.l10n('SmartPlaylistSortMostPlayed', 'Most Played'))
              .fontSize(9)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartSort === 'most_played' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartSort === 'most_played' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartSort = 'most_played';
              })
            Button(this.l10n('SmartPlaylistSortTitle', 'Title'))
              .fontSize(9)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartSort === 'title' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartSort === 'title' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartSort = 'title';
              })
            Button(this.l10n('SmartPlaylistSortDuration', 'Duration'))
              .fontSize(9)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .backgroundColor(this.smartSort === 'duration' ? this.accentSolid() : this.cardBackgroundColor())
              .fontColor(this.smartSort === 'duration' ? '#FFFFFF' : this.primaryTextColor())
              .onClick(() => {
                this.smartSort = 'duration';
              })
          }.width('100%')
          Row({ space: 4 }) {
            Button(this.l10n('Save', 'Save'))
              .fontSize(11)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .onClick(() => {
                this.handleSaveSmartPlaylist();
              })
            Button(this.l10n('Cancel', 'Cancel'))
              .fontSize(11)
              .layoutWeight(1)
              .enabled(this.playlistsSupported)
              .onClick(() => {
                this.smartEditorVisible = false;
                this.smartEditId = -1;
              })
          }.width('100%')
        }
        .width('100%')
        .padding(6)
        .backgroundColor(this.cardBackgroundColor())
        .borderRadius(6)
        .borderColor(this.accentBorder())
        .borderWidth(1)
      }

      if (this.smartPlaylists.length > 0) {
        Text(this.l10n('SmartPlaylists', 'Smart Playlists'))
          .fontSize(12)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Column({ space: 4 }) {
          ForEach(this.smartPlaylists, (playlist: BridgeSmartPlaylist) => {
            Column({ space: 3 }) {
              Row({ space: 4 }) {
                Text(this.l10n(playlist.name_key, playlist.kind))
                  .fontSize(11)
                  .fontColor(this.primaryTextColor())
                  .layoutWeight(1)
                Text(this.itemCountText(playlist.item_count))
                  .fontSize(10)
                  .fontColor(this.secondaryTextColor())
              }.width('100%')
              Row({ space: 3 }) {
                Button(this.l10n('Play', 'Play'))
                  .fontSize(10)
                  .layoutWeight(1)
                  .enabled(this.playlistsSupported)
                  .onClick(() => {
                    this.handlePlaySmartPlaylist(playlist.kind);
                  })
                Button(this.l10n('Enqueue', 'Enqueue'))
                  .fontSize(10)
                  .layoutWeight(1)
                  .enabled(this.playlistsSupported)
                  .onClick(() => {
                    this.handleEnqueueSmartPlaylist(playlist.kind);
                  })
              }.width('100%')
            }
            .width('100%')
            .padding(5)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(5)
            .borderColor(this.accentBorder())
            .borderWidth(1)
          }, (playlist: BridgeSmartPlaylist) => this.smartPlaylistKey(playlist))
        }.width('100%')
      }

      if (this.customSmartPlaylists.length > 0) {
        Column({ space: 4 }) {
          ForEach(this.customSmartPlaylists, (playlist: BridgeCustomSmartPlaylist) => {
            Row({ space: 4 }) {
              Text(playlist.name)
                .fontSize(11)
                .fontColor(this.primaryTextColor())
                .layoutWeight(1)
              Button(this.l10n('Play', 'Play'))
                .fontSize(10)
                .enabled(this.playlistsSupported)
                .onClick(() => {
                  this.dispatchAction({ action: 'play_custom_smart_playlist', id: playlist.id });
                })
              Button(this.l10n('Enqueue', 'Enqueue'))
                .fontSize(10)
                .enabled(this.playlistsSupported)
                .onClick(() => {
                  this.dispatchAction({ action: 'enqueue_custom_smart_playlist', id: playlist.id });
                })
              Button(this.l10n('SmartPlaylistEditTitle', 'Edit Smart Playlist'))
                .fontSize(9)
                .enabled(this.playlistsSupported)
                .onClick(() => {
                  this.handleEditSmartPlaylist(playlist);
                })
              Button(this.l10n('Delete', 'Delete'))
                .fontSize(9)
                .enabled(this.playlistsSupported)
                .onClick(() => {
                  this.handleDeleteCustomSmartPlaylist(playlist.id);
                })
            }
            .width('100%')
            .padding(5)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(5)
            .borderColor(this.accentBorder())
            .borderWidth(1)
          }, (playlist: BridgeCustomSmartPlaylist) => this.customSmartPlaylistKey(playlist))
        }.width('100%')
      }

      if (this.savedPlaylists.length === 0) {
        Text(this.l10n('SavedEmpty', 'No saved playlists'))
          .fontSize(12)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Text(this.l10n('SavedEmptyHint', 'Save the current queue as a named playlist or create a new one.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      } else {
        Column({ space: 4 }) {
          ForEach(this.savedPlaylists, (playlist: BridgeSavedPlaylist) => {
            Column({ space: 4 }) {
              Row({ space: 4 }) {
                Text(playlist.name)
                  .fontSize(12)
                  .fontWeight(FontWeight.Medium)
                  .fontColor(this.primaryTextColor())
                  .layoutWeight(1)
                Text(this.itemCountText(playlist.item_count))
                  .fontSize(10)
                  .fontColor(this.secondaryTextColor())
              }.width('100%')
              Row({ space: 3 }) {
                Button(this.l10n('Play', 'Play'))
                  .fontSize(9)
                  .layoutWeight(1)
                  .enabled(this.playlistsSupported)
                  .onClick(() => {
                    this.handlePlaySavedPlaylist(playlist.id);
                  })
                Button(this.l10n('Enqueue', 'Enqueue'))
                  .fontSize(9)
                  .layoutWeight(1)
                  .enabled(this.playlistsSupported)
                  .onClick(() => {
                    this.handleEnqueueSavedPlaylist(playlist.id);
                  })
                Button(this.l10n('AddCurrent', 'Add Current'))
                  .fontSize(9)
                  .layoutWeight(1)
                  .enabled(this.playlistsSupported)
                  .onClick(() => {
                    this.handleAddCurrentToPlaylist(playlist.id);
                  })
              }.width('100%')
              Row({ space: 3 }) {
                Button(this.l10n('Rename', 'Rename'))
                  .fontSize(9)
                  .layoutWeight(1)
                  .enabled(this.playlistsSupported)
                  .onClick(() => {
                    this.handleStartRenamePlaylist(playlist);
                  })
                Button(this.l10n('Delete', 'Delete'))
                  .fontSize(9)
                  .layoutWeight(1)
                  .enabled(this.playlistsSupported)
                  .onClick(() => {
                    this.handleDeleteSavedPlaylist(playlist.id);
                  })
              }.width('100%')
              if (playlist.items.length > 0) {
                Column({ space: 2 }) {
                  ForEach(playlist.items, (item: BridgeSavedPlaylistItem, index: number) => {
                    Row({ space: 4 }) {
                      Text(item.title.length > 0 ? item.title : item.uri)
                        .fontSize(10)
                        .fontColor(this.primaryTextColor())
                        .maxLines(1)
                        .textOverflow({ overflow: TextOverflow.Ellipsis })
                        .layoutWeight(1)
                      Button(this.l10n('Play', 'Play'))
                        .fontSize(9)
                        .enabled(this.playlistsSupported)
                        .onClick(() => {
                          this.handlePlaySavedPlaylistItem(playlist.id, index);
                        })
                      Button(this.l10n('Remove', 'Remove'))
                        .fontSize(9)
                        .enabled(this.playlistsSupported)
                        .onClick(() => {
                          this.handleRemoveSavedPlaylistItem(playlist.id, index);
                        })
                    }.width('100%')
                  }, (item: BridgeSavedPlaylistItem, index: number) => this.savedPlaylistItemKey(playlist.id, item, index))
                }.width('100%')
              }
            }
            .width('100%')
            .padding(6)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(6)
            .borderColor(this.accentBorder())
            .borderWidth(1)
          }, (playlist: BridgeSavedPlaylist) => this.savedPlaylistKey(playlist))
        }.width('100%')
      }
    }.width('100%')
  }

  @Builder
  favoritesContent() {
    Column({ space: 6 }) {
      if (!this.favoriteSupported) {
        Text(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }
      Row({ space: 4 }) {
        Button(this.isFavorite
          ? this.l10n('Unfavorite', 'Unfavorite')
          : this.l10n('Favorite', 'Favorite'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.favoriteSupported && this.currentUri.length > 0)
          .onClick(() => {
            this.handleToggleCurrentFavorite();
          })
      }.width('100%')
      Row({ space: 4 }) {
        TextInput({
          placeholder: this.l10n('SearchFavoritesPlaceholder', 'Search favorites…'),
          text: this.favoritesQueryInput
        })
          .fontSize(12)
          .fontColor(this.primaryTextColor())
          .backgroundColor(this.cardBackgroundColor())
          .layoutWeight(1)
          .onFocus(() => {
            this.textInputFocused = true;
          })
          .onBlur(() => {
            this.textInputFocused = false;
          })
          .onChange((value: string) => {
            this.favoritesQueryInput = value;
          })
        Button(this.l10n('Search', 'Search'))
          .fontSize(11)
          .enabled(this.favoriteSupported)
          .onClick(() => {
            this.handleFavoritesSearch();
          })
        Button(this.l10n('Clear', 'Clear'))
          .fontSize(11)
          .enabled(this.favoriteSupported)
          .onClick(() => {
            this.handleFavoritesSearchClear();
          })
      }.width('100%')
      Row({ space: 4 }) {
        Button(this.l10n('PlayAll', 'Play All'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.favoriteSupported && this.favoritesList.length > 0)
          .onClick(() => {
            this.handlePlayFavoritesAll();
          })
        Button(this.l10n('EnqueueAll', 'Enqueue All'))
          .fontSize(11)
          .layoutWeight(1)
          .enabled(this.favoriteSupported && this.favoritesList.length > 0)
          .onClick(() => {
            this.handleEnqueueFavoritesAll();
          })
      }.width('100%')
      if (this.favoritesList.length === 0) {
        if (this.favoritesQueryInput.trim().length > 0) {
          Text(this.l10n('FavoritesNoMatches', 'No matching favorites'))
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .width('100%')
          Text(this.l10n('FavoritesNoMatchesHint', 'Clear the search to see all favorites.'))
            .fontSize(11)
            .fontColor(this.secondaryTextColor())
            .width('100%')
        } else {
          Text(this.l10n('FavoritesEmpty', 'No favorites yet'))
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .width('100%')
          Text(this.l10n('FavoritesEmptyHint', 'Press H or use the favorite button while listening to star media.'))
            .fontSize(11)
            .fontColor(this.secondaryTextColor())
            .width('100%')
        }
      } else {
        Column({ space: 4 }) {
          ForEach(this.favoritesList, (favorite: BridgeFavorite) => {
            Row({ space: 4 }) {
              Column({ space: 2 }) {
                Text(favorite.title.length > 0 ? favorite.title : favorite.uri)
                  .fontSize(12)
                  .fontColor(this.primaryTextColor())
                  .maxLines(1)
                  .textOverflow({ overflow: TextOverflow.Ellipsis })
                  .width('100%')
                Text(this.mediaKindLabel(favorite.media_kind))
                  .fontSize(10)
                  .fontColor(this.secondaryTextColor())
                  .width('100%')
              }
              .layoutWeight(1)
              .alignItems(HorizontalAlign.Start)

              Button(this.l10n('Play', 'Play'))
                .fontSize(10)
                .enabled(this.favoriteSupported && this.librarySupported)
                .onClick(() => {
                  this.handlePlayFavoriteItem(favorite);
                })
              Button(this.l10n('Enqueue', 'Enqueue'))
                .fontSize(10)
                .enabled(this.favoriteSupported && this.librarySupported)
                .onClick(() => {
                  this.handleEnqueueFavoriteItem(favorite);
                })
              Button(this.l10n('RemoveFromFavorites', 'Remove Favorite'))
                .fontSize(9)
                .enabled(this.favoriteSupported)
                .onClick(() => {
                  this.handleRemoveFavoriteItem(favorite.uri);
                })
            }
            .width('100%')
            .padding(6)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(6)
            .borderColor(this.accentBorder())
            .borderWidth(1)
          }, (favorite: BridgeFavorite) => this.favoriteKey(favorite))
        }.width('100%')
      }
    }.width('100%')
  }

  @Builder
  searchContent() {
    Column({ space: 6 }) {
      Text(this.l10n('GlobalSearchTitle', 'Global Search'))
        .fontSize(14)
        .fontWeight(FontWeight.Bold)
        .fontColor(this.primaryTextColor())
        .width('100%')
      Text(this.l10n('GlobalSearchSubtitle', 'Search queue, library, favorites, history and playlists'))
        .fontSize(12)
        .fontColor(this.secondaryTextColor())
        .width('100%')
      if (!this.searchSupported) {
        Text(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }
      Row({ space: 4 }) {
        TextInput({
          placeholder: this.l10n('GlobalSearchPlaceholder', 'Search queue, library, favorites, history and playlists…'),
          text: this.searchQueryInput
        })
          .fontSize(12)
          .fontColor(this.primaryTextColor())
          .backgroundColor(this.cardBackgroundColor())
          .layoutWeight(1)
          .onFocus(() => {
            this.textInputFocused = true;
          })
          .onBlur(() => {
            this.textInputFocused = false;
          })
          .onChange((value: string) => {
            this.searchQueryInput = value;
          })
        Button(this.l10n('Search', 'Search'))
          .fontSize(11)
          .enabled(this.searchSupported)
          .onClick(() => {
            this.handleGlobalSearch();
          })
        Button(this.l10n('Clear', 'Clear'))
          .fontSize(11)
          .enabled(this.searchSupported)
          .onClick(() => {
            this.handleClearGlobalSearch();
          })
      }.width('100%')
      if (this.globalSearchQuery.length > 0) {
        Text(this.formatTemplate('GlobalSearchResults', '{0} results', [this.globalSearchHits.length.toString()]))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      }
      if (this.globalSearchHits.length === 0) {
        if (this.globalSearchQuery.length > 0) {
          Text(this.l10n('GlobalSearchNoResults', 'No matches'))
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .width('100%')
          Text(this.l10n('GlobalSearchNoResultsHint', 'Try a different search term or category.'))
            .fontSize(11)
            .fontColor(this.secondaryTextColor())
            .width('100%')
        }
      } else {
        Column({ space: 4 }) {
          ForEach(this.globalSearchHits, (hit: BridgeGlobalSearchHit) => {
            Column({ space: 3 }) {
              Row({ space: 4 }) {
                Text(this.l10n(hit.category_key, hit.kind))
                  .fontSize(10)
                  .fontColor(this.accentSolid())
                Text(hit.title.length > 0 ? hit.title : hit.uri)
                  .fontSize(12)
                  .fontColor(this.primaryTextColor())
                  .maxLines(1)
                  .textOverflow({ overflow: TextOverflow.Ellipsis })
                  .layoutWeight(1)
              }.width('100%')
              Text(hit.media_kind !== undefined && hit.media_kind !== null && hit.media_kind.length > 0
                ? this.mediaKindLabel(hit.media_kind)
                : hit.subtitle)
                .fontSize(10)
                .fontColor(this.secondaryTextColor())
                .maxLines(1)
                .width('100%')
              Row({ space: 4 }) {
                Button(this.l10n('Play', 'Play'))
                  .fontSize(10)
                  .layoutWeight(1)
                  .enabled(this.searchSupported)
                  .onClick(() => {
                    this.handlePlaySearchHit(hit);
                  })
                Button(this.l10n('GlobalSearchEnqueue', 'Enqueue'))
                  .fontSize(10)
                  .layoutWeight(1)
                  .enabled(this.searchSupported)
                  .onClick(() => {
                    this.handleEnqueueSearchHit(hit);
                  })
              }.width('100%')
            }
            .width('100%')
            .padding(6)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(6)
            .borderColor(this.accentBorder())
            .borderWidth(1)
          }, (hit: BridgeGlobalSearchHit) => this.globalSearchHitKey(hit))
        }.width('100%')
      }
    }.width('100%')
  }


  private candidateTitle(candidate: BridgeSubtitleCandidate): string {
    return candidate.display_name !== undefined && candidate.display_name.length > 0
      ? candidate.display_name : candidate.uri;
  }

  private candidateDetail(candidate: BridgeSubtitleCandidate): string {
    const parts: string[] = [];
    if (candidate.format !== undefined && candidate.format.length > 0) {
      parts.push(candidate.format);
    }
    if (candidate.language !== undefined && candidate.language.length > 0) {
      parts.push(candidate.language);
    }
    if (candidate.match_score !== undefined) {
      parts.push(candidate.match_score.toString() + '%');
    }
    return parts.join(' · ');
  }

  private shortcutLabel(item: BridgeShortcutDefinition): string {
    const keyId: string = item.label_key !== undefined && item.label_key.length > 0
      ? item.label_key : item.id;
    return this.l10n(keyId, keyId);
  }

  @Builder
  appearanceSection() {
    Column({ space: 6 }) {
      Text(this.l10n('P2ThemeLocale', 'Theme & Locale'))
        .fontSize(15)
        .fontWeight(FontWeight.Bold)
        .fontColor(this.primaryTextColor())
        .width('100%')
      Text(this.l10n('P2ThemeLocaleHint', 'Choose light, dark or system appearance and the display language'))
        .fontSize(12)
        .fontColor(this.secondaryTextColor())
        .width('100%')
      if (!this.themesLocaleSupported) {
        Text(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }

      Text(this.l10n('SettingsThemeMode', 'Theme Mode'))
        .fontSize(13)
        .fontWeight(FontWeight.Medium)
        .fontColor(this.primaryTextColor())
        .width('100%')
      Row({ space: 6 }) {
        Button(this.l10n('SettingsThemeSystem', 'Follow System'))
          .id('lumina_focus_theme_system')
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.themesLocaleSupported)
          .backgroundColor(this.themeMode === 'system' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.themeMode === 'system' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleThemeModeChange('system');
          })
        Button(this.l10n('SettingsThemeDark', 'Dark'))
          .id('lumina_focus_theme_dark')
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.themesLocaleSupported)
          .backgroundColor(this.themeMode === 'dark' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.themeMode === 'dark' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleThemeModeChange('dark');
          })
        Button(this.l10n('SettingsThemeLight', 'Light'))
          .id('lumina_focus_theme_light')
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.themesLocaleSupported)
          .backgroundColor(this.themeMode === 'light' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.themeMode === 'light' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleThemeModeChange('light');
          })
      }.width('100%')

      Text(this.l10n('SettingsAccent', 'Accent Color'))
        .fontSize(13)
        .fontWeight(FontWeight.Medium)
        .fontColor(this.primaryTextColor())
        .width('100%')
      Row({ space: 6 }) {
        ForEach(ACCENT_NAMES, (name: string) => {
          Button(this.l10n(accentKey(name), name))
            .fontSize(11)
            .layoutWeight(1)
            .enabled(this.themesLocaleSupported)
            .backgroundColor(accentPalette(name).solid)
            .fontColor('#FFFFFF')
            .borderColor(this.accentColor === name ? '#FFFFFF' : accentPalette(name).softBg)
            .borderWidth(this.accentColor === name ? 2 : 1)
            .onClick(() => {
              this.handleAccentChange(name);
            })
        }, (name: string) => name)
      }.width('100%')

      Text(this.l10n('SettingsLanguage', 'Language'))
        .fontSize(13)
        .fontWeight(FontWeight.Medium)
        .fontColor(this.primaryTextColor())
        .width('100%')
      Row({ space: 6 }) {
        Button(this.l10n('SettingsLanguageSystem', 'Follow System'))
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.themesLocaleSupported)
          .backgroundColor(this.language === 'system' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.language === 'system' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLanguageChange('system');
          })
        Button(this.l10n('SettingsLanguageEn', 'English'))
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.themesLocaleSupported)
          .backgroundColor(this.language === 'en' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.language === 'en' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLanguageChange('en');
          })
        Button(this.l10n('SettingsLanguageZhCn', '简体中文'))
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.themesLocaleSupported)
          .backgroundColor(this.language === 'zh_cn' ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.language === 'zh_cn' ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.handleLanguageChange('zh_cn');
          })
      }.width('100%')
    }
    .width('100%')
    .padding(10)
    .backgroundColor(this.cardBackgroundColor())
    .borderRadius(8)
    .borderColor(this.accentBorder())
    .borderWidth(1)
  }

  @Builder
  subtitleSection() {
    Column({ space: 6 }) {
      Text(this.l10n('TabSubtitles', 'Subtitles'))
        .fontSize(15)
        .fontWeight(FontWeight.Bold)
        .fontColor(this.primaryTextColor())
        .width('100%')
      Text(this.l10n('P2SubtitleDiscoveryHint', 'Find sidecar and online subtitles for the current media'))
        .fontSize(12)
        .fontColor(this.secondaryTextColor())
        .width('100%')
      if (!this.subtitleDiscoverySupported) {
        Text(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }

      Row({ space: 6 }) {
        Button(this.l10n('P2SubtitleDiscovery', 'Subtitle discovery'))
          .id('lumina_focus_discover')
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.subtitleDiscoverySupported)
          .onClick(() => {
            this.handleDiscoverSubtitles();
          })
        Button(this.l10n('LoadExternalSubtitle', 'Load External Subtitle…'))
          .id('lumina_focus_load_subtitle')
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.subtitleDiscoverySupported)
          .onClick(() => {
            this.pickAndImportSubtitle();
          })
      }.width('100%')

      Row({ space: 6 }) {
        Button(this.subtitleVisible
          ? this.l10n('HideSubtitles', 'Hide Subtitles')
          : this.l10n('ShowSubtitles', 'Show Subtitles'))
          .fontSize(12)
          .layoutWeight(1)
          .enabled(this.subtitleDiscoverySupported)
          .onClick(() => {
            this.handleSubtitleVisibilityToggle();
          })
      }.width('100%')

      Button(this.l10n('SettingsAutoLoadSubs', 'Auto-load sibling subtitles') + ': ' + (this.subtitleAutoLoad
        ? this.l10n('On', 'On')
        : this.l10n('Off', 'Off')))
        .fontSize(12)
        .width('100%')
        .enabled(this.subtitleDiscoverySupported)
        .backgroundColor(this.subtitleAutoLoad ? this.accentSolid() : this.cardBackgroundColor())
        .fontColor(this.subtitleAutoLoad ? '#FFFFFF' : this.primaryTextColor())
        .onClick(() => {
          this.handleSubtitleAutoLoadToggle();
        })

      if (this.activeSubtitlePath.length > 0) {
        Text(this.l10n('ohos.subtitle.active', 'Active subtitle') + ': ' + this.activeSubtitlePath)
          .fontSize(12)
          .fontColor(this.secondaryTextColor())
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .width('100%')
      }
      if (this.subtitleDelaySecs !== 0) {
        Text(this.l10n('SubtitleDelay', 'Subtitle Delay') + ': ' + this.subtitleDelaySecs.toString() + 's')
          .fontSize(12)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      }
      if (this.subtitleCandidates.length === 0 && this.subtitleNoticeText.length > 0) {
        Text(this.subtitleNoticeText)
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }
      if (this.subtitleCandidates.length > 0) {
        Column({ space: 4 }) {
          ForEach(this.subtitleCandidates, (candidate: BridgeSubtitleCandidate) => {
            Row({ space: 6 }) {
              Column({ space: 2 }) {
                Text(this.candidateTitle(candidate))
                  .fontSize(12)
                  .fontColor(this.primaryTextColor())
                  .maxLines(1)
                  .textOverflow({ overflow: TextOverflow.Ellipsis })
                  .width('100%')
                if (this.candidateDetail(candidate).length > 0) {
                  Text(this.candidateDetail(candidate))
                    .fontSize(11)
                    .fontColor(this.secondaryTextColor())
                    .maxLines(1)
                    .width('100%')
                }
              }
              .layoutWeight(1)
              .alignItems(HorizontalAlign.Start)
              Button(this.l10n('ohos.subtitle.use', 'Use'))
                .fontSize(11)
                .enabled(this.subtitleDiscoverySupported)
                .onClick(() => {
                  this.handleLoadSubtitle(candidate.uri);
                })
            }
            .width('100%')
            .padding(6)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(6)
          }, (candidate: BridgeSubtitleCandidate) => candidate.uri)
        }.width('100%')
      }

      if (this.subtitleStyleSupported) {
        Text(this.l10n('P2SubtitleStylingHint', 'Adjust font, size, outline and background'))
          .fontSize(12)
          .fontColor(this.secondaryTextColor())
          .width('100%')
        Row({ space: 6 }) {
          Text(this.l10n('SettingsSubtitleScale', 'Subtitle scale'))
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .layoutWeight(1)
          Text(this.subtitleScalePercent.toString() + '%')
            .fontSize(12)
            .fontColor(this.accentSolid())
        }.width('100%')
        Slider({ value: this.subtitleScalePercent, min: 50, max: 250, step: 5 })
          .width('100%')
          .onChange((value: number, mode: SliderChangeMode) => {
            void mode;
            if (Number.isFinite(value)) {
              this.subtitleScalePercent = Math.round(value);
              this.subtitleStyleDirty = true;
            }
          })
        Row({ space: 6 }) {
          Text(this.l10n('SettingsSubtitlePosition', 'Vertical position'))
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .layoutWeight(1)
          Text(this.subtitlePos.toString() + '%')
            .fontSize(12)
            .fontColor(this.accentSolid())
        }.width('100%')
        Slider({ value: this.subtitlePos, min: 0, max: 100, step: 1 })
          .width('100%')
          .onChange((value: number, mode: SliderChangeMode) => {
            void mode;
            if (Number.isFinite(value)) {
              this.subtitlePos = Math.round(value);
              this.subtitleStyleDirty = true;
            }
          })
        Row({ space: 6 }) {
          Text(this.l10n('SettingsSubtitleColor', 'Text color'))
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .width(90)
          TextInput({ placeholder: '#RRGGBB', text: this.subtitleColorHex })
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .backgroundColor(this.cardBackgroundColor())
            .layoutWeight(1)
            .onFocus(() => {
              this.textInputFocused = true;
            })
            .onBlur(() => {
              this.textInputFocused = false;
            })
            .onChange((value: string) => {
              this.subtitleColorHex = value;
              this.subtitleStyleDirty = true;
            })
        }.width('100%')
        Row({ space: 6 }) {
          Button(this.subtitleOutlineEnabled
            ? this.l10n('SettingsSubtitleBorderSize', 'Outline size') + ': ' + this.subtitleOutlineSize.toString()
            : this.l10n('SettingsSubtitleBorderSize', 'Outline size') + ': 0')
            .fontSize(11)
            .layoutWeight(1)
            .onClick(() => {
              this.subtitleOutlineEnabled = !this.subtitleOutlineEnabled;
              this.subtitleStyleDirty = true;
            })
          TextInput({ placeholder: '#RRGGBB', text: this.subtitleOutlineColorHex })
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .backgroundColor(this.cardBackgroundColor())
            .width(90)
            .onFocus(() => {
              this.textInputFocused = true;
            })
            .onBlur(() => {
              this.textInputFocused = false;
            })
            .onChange((value: string) => {
              this.subtitleOutlineColorHex = value;
              this.subtitleStyleDirty = true;
            })
        }.width('100%')
        Slider({ value: this.subtitleOutlineSize, min: 0, max: 6, step: 0.5 })
          .width('100%')
          .enabled(this.subtitleOutlineEnabled)
          .onChange((value: number, mode: SliderChangeMode) => {
            void mode;
            if (Number.isFinite(value)) {
              this.subtitleOutlineSize = value;
              this.subtitleStyleDirty = true;
            }
          })
        Row({ space: 6 }) {
          Text(this.l10n('SettingsSubtitleBgOpacity', 'Background box opacity'))
            .fontSize(12)
            .fontColor(this.primaryTextColor())
            .layoutWeight(1)
          Text(this.subtitleBgOpacityPercent.toString() + '%')
            .fontSize(12)
            .fontColor(this.accentSolid())
        }.width('100%')
        Slider({ value: this.subtitleBgOpacityPercent, min: 0, max: 85, step: 5 })
          .width('100%')
          .onChange((value: number, mode: SliderChangeMode) => {
            void mode;
            if (Number.isFinite(value)) {
              this.subtitleBgOpacityPercent = Math.round(value);
              this.subtitleStyleDirty = true;
            }
          })
        Button(this.l10n('SettingsSubtitleBold', 'Bold text') + ': ' + (this.subtitleBold
          ? this.l10n('On', 'On')
          : this.l10n('Off', 'Off')))
          .fontSize(11)
          .width('100%')
          .backgroundColor(this.subtitleBold ? this.accentSolid() : this.cardBackgroundColor())
          .fontColor(this.subtitleBold ? '#FFFFFF' : this.primaryTextColor())
          .onClick(() => {
            this.subtitleBold = !this.subtitleBold;
            this.subtitleStyleDirty = true;
          })
        Button(this.l10n('ohos.subtitle.applyStyle', 'Apply subtitle style'))
          .fontSize(12)
          .width('100%')
          .backgroundColor(this.accentSolid())
          .fontColor('#FFFFFF')
          .onClick(() => {
            this.handleApplySubtitleStyle();
          })
      }
      if (this.subtitleNoticeText.length > 0 && this.subtitleCandidates.length > 0) {
        Text(this.subtitleNoticeText)
          .fontSize(12)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      }
    }
    .width('100%')
    .padding(10)
    .backgroundColor(this.cardBackgroundColor())
    .borderRadius(8)
    .borderColor(this.accentBorder())
    .borderWidth(1)
  }

  @Builder
  shortcutsSection() {
    Column({ space: 6 }) {
      Row({ space: 6 }) {
        Text(this.l10n('P2KeyboardShortcuts', 'Keyboard Shortcuts'))
          .fontSize(15)
          .fontWeight(FontWeight.Bold)
          .fontColor(this.primaryTextColor())
          .layoutWeight(1)
        Button(this.shortcutsHelpVisible
          ? this.l10n('ohos.shortcuts.hide', 'Hide shortcuts')
          : this.l10n('ohos.shortcuts.show', 'Show shortcuts'))
          .fontSize(11)
          .enabled(this.shortcutsSupported)
          .onClick(() => {
            this.shortcutsHelpVisible = !this.shortcutsHelpVisible;
          })
      }.width('100%')
      Text(this.l10n('P2ShortcutsHint', 'Configure shortcuts available on this device'))
        .fontSize(12)
        .fontColor(this.secondaryTextColor())
        .width('100%')
      if (!this.shortcutsSupported) {
        Text(this.l10n('ExemptActionUnavailable', 'Unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
      }
      if (this.shortcutsHelpVisible) {
        Column({ space: 4 }) {
          ForEach(this.shortcutHelp, (item: BridgeShortcutDefinition) => {
            Row({ space: 8 }) {
              Text(item.chord)
                .fontSize(12)
                .fontWeight(FontWeight.Medium)
                .fontColor(this.accentSolid())
                .width(96)
              Text(this.shortcutLabel(item))
                .fontSize(12)
                .fontColor(this.primaryTextColor())
                .layoutWeight(1)
            }
            .width('100%')
            .padding(5)
            .backgroundColor(this.cardBackgroundColor())
            .borderRadius(5)
            .onClick(() => {
              if (this.shortcutsSupported) {
                this.handleShortcutId(item.id);
              }
            })
          }, (item: BridgeShortcutDefinition) => item.id)
        }.width('100%')
      }
    }
    .width('100%')
    .padding(10)
    .backgroundColor(this.cardBackgroundColor())
    .borderRadius(8)
    .borderColor(this.accentBorder())
    .borderWidth(1)
  }

  @Builder
  exemptionsSection() {
    Column({ space: 6 }) {
      Text(this.l10n('ohos.platform.limitations', 'Platform limitations'))
        .fontSize(15)
        .fontWeight(FontWeight.Bold)
        .fontColor(this.primaryTextColor())
        .width('100%')
      Text(this.exemptionNote.length > 0
        ? this.exemptionNote
        : this.l10n('ExemptExplanationHint', 'This feature requires desktop-only tooling and is disabled on this platform; other playback features still work.'))
        .fontSize(12)
        .fontColor(this.secondaryTextColor())
        .width('100%')

      Column({ space: 4 }) {
        Text(this.l10n('ExemptShadersTitle', 'GLSL Shaders & mpv Filters'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Text(this.l10n('ExemptShadersUnavailable', 'GLSL shaders and mpv-only filters are not available on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
        Text(this.l10n('ExemptShadersHint', 'Debanding, motion interpolation and custom mpv filter graphs require the desktop mpv renderer and are unavailable on mobile platforms.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
        Row({ space: 4 }) {
          Button(this.l10n('ExemptDebandUnavailable', 'Debanding is unavailable on this platform')).fontSize(10).layoutWeight(1).enabled(false)
          Button(this.l10n('ExemptInterpolationUnavailable', 'Motion interpolation is unavailable on this platform')).fontSize(10).layoutWeight(1).enabled(false)
          Button(this.l10n('ExemptMpvFiltersUnavailable', 'mpv-only filters are unavailable on this platform')).fontSize(10).layoutWeight(1).enabled(false)
        }.width('100%')
        Text(this.l10n('ExemptDisabledNote', 'Disabled on this platform to avoid unsupported behavior.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      }
      .width('100%')
      .padding(8)
      .backgroundColor(this.cardBackgroundColor())
      .borderRadius(6)

      Column({ space: 4 }) {
        Text(this.l10n('ExemptYtdlpTitle', 'yt-dlp Stream Resolution'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Text(this.l10n('ExemptYtdlpUnavailable', 'yt-dlp stream resolution is unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
        Text(this.l10n('ExemptYtdlpHint', 'Direct HTTP, HTTPS and HLS links still play; open the media URL directly.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
        if (!this.platformExternalYtdlp) {
          Button(this.l10n('ExemptYtdlpUnavailable', 'yt-dlp stream resolution is unavailable on this platform')).fontSize(10).width('100%').enabled(false)
        }
        Text(this.l10n('ExemptDisabledNote', 'Disabled on this platform to avoid unsupported behavior.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      }
      .width('100%')
      .padding(8)
      .backgroundColor(this.cardBackgroundColor())
      .borderRadius(6)

      Column({ space: 4 }) {
        Text(this.l10n('ExemptFfmpegTitle', 'ffmpeg Export & Extraction'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
          .width('100%')
        Text(this.l10n('ExemptFfmpegUnavailable', 'Clip export, contact sheets, subtitle burn-in and embedded transcript extraction are unavailable on this platform'))
          .fontSize(12)
          .fontColor(this.warningTextColor())
          .width('100%')
        Text(this.l10n('ExemptFfmpegHint', 'These tools rely on the external ffmpeg CLI, which is unavailable in the mobile sandbox.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
        if (!this.platformExternalFfmpeg) {
          Row({ space: 4 }) {
            Button(this.l10n('ExemptClipExportUnavailable', 'Clip and GIF export are unavailable on this platform')).fontSize(10).layoutWeight(1).enabled(false)
            Button(this.l10n('ExemptContactSheetUnavailable', 'Contact sheet generation is unavailable on this platform')).fontSize(10).layoutWeight(1).enabled(false)
          }.width('100%')
          Row({ space: 4 }) {
            Button(this.l10n('ExemptSubtitleBurnInUnavailable', 'Subtitle burn-in is unavailable on this platform')).fontSize(10).layoutWeight(1).enabled(false)
            Button(this.l10n('ExemptTranscriptExtractionUnavailable', 'Embedded transcript extraction is unavailable on this platform')).fontSize(10).layoutWeight(1).enabled(false)
          }.width('100%')
        }
        Text(this.l10n('ExemptDisabledNote', 'Disabled on this platform to avoid unsupported behavior.'))
          .fontSize(11)
          .fontColor(this.secondaryTextColor())
          .width('100%')
      }
      .width('100%')
      .padding(8)
      .backgroundColor(this.cardBackgroundColor())
      .borderRadius(6)
    }
    .width('100%')
    .padding(10)
    .backgroundColor(this.cardBackgroundColor())
    .borderRadius(8)
    .borderColor(this.accentBorder())
    .borderWidth(1)
  }

  @Builder
  secondaryPane() {
    Column({ space: 8 }) {
      Row({ space: 8 }) {
        Text(this.l10n('InfoTitle', 'Title'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.title)
          .fontSize(14)
          .fontColor(this.primaryTextColor())
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .layoutWeight(1)
      }.width('100%')

      Row({ space: 8 }) {
        Text(this.l10n('StatsStatus', 'Status'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.statusLabel)
          .fontSize(14)
          .fontColor(this.primaryTextColor())
        if (this.bufferingText.length > 0) {
          Text(this.bufferingText)
            .fontSize(14)
            .fontColor(this.warningTextColor())
        }
      }.width('100%')

      Row({ space: 8 }) {
        Text(this.l10n('ohos.p1.label_position', 'Position'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.positionText)
          .fontSize(14)
          .fontColor(this.primaryTextColor())
          .layoutWeight(1)
      }.width('100%')

      Slider({
        value: this.seekValue,
        min: 0,
        max: this.durationSecs > 0 ? this.durationSecs : 1,
        step: 1
      })
        .width('100%')
        .enabled(this.durationSecs > 0)
        .onChange((value: number, mode: SliderChangeMode) => {
          this.handleSeekBarChange(value, mode);
        })

      Row({ space: 12 }) {
        Row({ space: 4 }) {
          Text(this.l10n('Volume', 'Volume'))
            .fontSize(14)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.primaryTextColor())
          Text(this.volumeText)
            .fontSize(14)
            .fontColor(this.primaryTextColor())
        }
        Row({ space: 4 }) {
          Text(this.l10n('StatsSpeed', 'Speed'))
            .fontSize(14)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.primaryTextColor())
          Text(this.speedText)
            .fontSize(14)
            .fontColor(this.primaryTextColor())
        }
      }.width('100%')

      this.transportSection()
      this.urlSection()
      this.trackSection()
      this.playlistSection()
      this.contentSection()
      this.appearanceSection()
      this.subtitleSection()
      this.shortcutsSection()
      this.exemptionsSection()

      Row({ space: 8 }) {
        Text(this.l10n('ohos.p1.label_message', 'Message'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor(this.primaryTextColor())
        Text(this.message)
          .fontSize(13)
          .fontColor(this.primaryTextColor())
          .maxLines(3)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .layoutWeight(1)
      }.width('100%')

      Text(this.bridgeInfo)
        .fontSize(11)
        .fontColor(this.secondaryTextColor())
        .maxLines(2)
        .width('100%')
    }
    .width('100%')
  }

  build() {
    Scroll() {
      GridRow({
        columns: GRID_COLUMNS,
        gutter: 12
      }) {
        GridCol({ span: this.isWideLayout ? 7 : 12 }) {
          this.primaryPane()
        }

        GridCol({ span: this.isWideLayout ? 5 : 12 }) {
          this.secondaryPane()
        }
      }
      .width('100%')
    }
    .width('100%')
    .height('100%')
    .padding(12)
    .scrollBar(BarState.Auto)
    .backgroundColor(this.pageBackgroundColor())
    .expandSafeArea([SafeAreaType.SYSTEM], [SafeAreaEdge.TOP, SafeAreaEdge.BOTTOM])
    .focusable(true)
    .defaultFocus(true)
    .onKeyEvent((event: KeyEvent) => {
      this.handleKeyEvent(event);
    })
    .onAreaChange((oldValue: Area, newValue: Area) => {
      this.handleRootAreaChange(oldValue, newValue);
    })
  }
}
