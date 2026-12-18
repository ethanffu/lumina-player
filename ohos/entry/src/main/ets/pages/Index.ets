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

const DOMAIN: number = 0x0000;
const TAG: string = 'LuminaOhos';
const WIDE_LAYOUT_MIN_WIDTH_VP: number = 720;
const GRID_COLUMNS: number = 12;
const VIDEO_ASPECT_RATIO: number = 16 / 9;
const SUPPORTED_SPEEDS: number[] = [0.5, 1.0, 1.25, 1.5, 2.0];

interface BridgeFileDescriptor {
  fd: number;
  display_name?: string;
}

interface BridgeMediaSource {
  local_path?: string;
  uri?: string;
  file_descriptor?: BridgeFileDescriptor;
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
}

interface BridgeEventPayload {
  event: string;
  kind?: string;
  text?: string;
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
  chapters?: Object[];
  current_chapter?: number | null;
  hwdec_requested?: string;
  hwdec_in_use?: string | null;
  viewport?: SnapshotViewport;
  playlist?: SnapshotPlaylist;
  last_error?: string | null;
  surface_id?: string | null;
  surface_bound?: boolean;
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

  aboutToAppear(): void {
    this.active = true;
    this.title = this.getString($r('app.string.no_media'), 'No media');
    this.statusLabel = this.statusText('idle');
    this.repeatText = this.repeatTextFor('off');
    this.orientationLabel = this.getString($r('app.string.orientation_auto'), 'Auto');
    this.audioTrackText = this.getString($r('app.string.track_default'), 'Default');
    this.subtitleTrackText = this.getString($r('app.string.track_off'), 'Off');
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
      return this.getString($r('app.string.status_playing'), 'Playing');
    }
    if (status === 'loading') {
      return this.getString($r('app.string.status_loading'), 'Loading');
    }
    if (status === 'paused') {
      return this.getString($r('app.string.status_paused'), 'Paused');
    }
    if (status === 'stopped') {
      return this.getString($r('app.string.status_stopped'), 'Stopped');
    }
    if (status === 'idle') {
      return this.getString($r('app.string.status_idle'), 'Idle');
    }
    return status;
  }

  private repeatTextFor(mode: string): string {
    if (mode === 'repeat_one') {
      return this.getString($r('app.string.repeat_one'), 'Repeat one');
    }
    if (mode === 'repeat_all') {
      return this.getString($r('app.string.repeat_all'), 'Repeat all');
    }
    if (mode === 'shuffle') {
      return this.getString($r('app.string.repeat_shuffle'), 'Shuffle');
    }
    return this.getString($r('app.string.repeat_off'), 'Off');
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
      this.bridgeInfo = this.getString($r('app.string.msg_bridge_unavailable'), 'Bridge unavailable') + ': ' + this.errorMessage(e);
      hilog.error(DOMAIN, TAG, 'bridgeVersion failed: %{public}s', e.message);
    }
  }

  private loadCapabilities(): void {
    try {
      const raw: string = bridge.capabilities();
      const caps = JSON.parse(raw) as BridgeCapabilities;
      this.networkSupported = caps.supports_network === true;
      this.trackSelectSupported = caps.supports_track_select === true;
      this.capabilitiesLoaded = true;
      if (!this.networkSupported) {
        this.networkNoticeText = this.getString($r('app.string.msg_network_notice'), 'Network URL playback is currently unavailable');
      } else {
        this.networkNoticeText = '';
      }
      if (!this.trackSelectSupported) {
        this.trackNoticeText = this.getString($r('app.string.msg_tracks_unsupported'), 'Audio/subtitle track selection is not supported by this backend');
      }
      hilog.info(DOMAIN, TAG, 'capabilities: %{public}s', raw);
    } catch (err) {
      const e = err as BusinessError;
      this.capabilitiesLoaded = false;
      this.networkSupported = false;
      this.trackSelectSupported = false;
      this.networkNoticeText = this.getString($r('app.string.msg_network_notice'), 'Network URL playback is currently unavailable');
      this.trackNoticeText = this.getString($r('app.string.msg_tracks_unsupported'), 'Audio/subtitle track selection is not supported by this backend');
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
      this.setMessage(this.getString($r('app.string.msg_restore_failed'), 'Failed to restore saved settings'), false);
    }
  }

  private dispatchAction(action: BridgeAction): void {
    try {
      const raw: string = bridge.dispatch(JSON.stringify(action));
      this.handleEventsEnvelope(raw);
      this.host.pumpNow();
      this.refreshSnapshot();
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.getString($r('app.string.msg_action_failed'), 'Action failed') + ' (' + action.action + '): ' + this.errorMessage(e), true);
    }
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
      this.setMessage(this.getString($r('app.string.msg_poll_failed'), 'Event poll failed') + ': ' + this.errorMessage(e), false);
    }
  }

  private handleEventsEnvelope(raw: string): void {
    if (raw === undefined || raw === null || raw.length === 0) {
      return;
    }
    try {
      const envelope = JSON.parse(raw) as BridgeEventsEnvelope;
      if (envelope === undefined || envelope === null || envelope.events === undefined) {
        return;
      }
      const events: BridgeEventPayload[] = envelope.events;
      for (let i = 0; i < events.length; i++) {
        this.handleBridgeEvent(events[i]);
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.error(DOMAIN, TAG, 'parse bridge events failed: %{public}s', e.message);
    }
  }

  private handleBridgeEvent(event: BridgeEventPayload): void {
    const name: string = event.event;
    if (name === 'state_changed') {
      this.refreshSnapshot();
    } else if (name === 'osd') {
      const text: string = event.text !== undefined ? event.text : '';
      if (text.length > 0) {
        this.message = text;
      }
      hilog.info(DOMAIN, TAG, 'osd kind=%{public}s text=%{public}s', event.kind !== undefined ? event.kind : '', text);
    } else if (name === 'notice') {
      const text: string = event.text !== undefined ? event.text : '';
      if (text.length > 0) {
        this.setMessage(text, true);
      }
    } else if (name === 'playlist_changed' || name === 'history_changed' || name === 'saved_playlists_changed' ||
      name === 'library_changed' || name === 'favorites_changed') {
      this.refreshSnapshot();
    } else if (name === 'sleep_quit') {
      this.setMessage(this.getString($r('app.string.msg_sleep_quit'), 'Sleep timer: quit'), false);
    } else if (name === 'sleep_suspend') {
      this.setMessage(this.getString($r('app.string.msg_sleep_suspend'), 'Sleep timer: suspend'), false);
    } else if (name === 'sleep_lock') {
      this.setMessage(this.getString($r('app.string.msg_sleep_lock'), 'Sleep timer: lock'), false);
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
      const fallback: string = this.getString($r('app.string.track_fallback'), 'Track') + ' #' + track.id.toString();
      return fallback;
    }
    return parts.join(' · ');
  }

  private findTrackLabel(tracks: BridgeTrack[], id: number | null | undefined, fallbackKey: Resource, fallback: string): string {
    if (id === undefined || id === null) {
      return this.getString(fallbackKey, fallback);
    }
    for (let i = 0; i < tracks.length; i++) {
      if (tracks[i].id === id) {
        return this.trackLabel(tracks[i]);
      }
    }
    return this.getString($r('app.string.track_fallback'), 'Track') + ' #' + id.toString();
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
      this.title = title.length > 0 ? title : this.getString($r('app.string.no_media'), 'No media');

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
        volText += this.getString($r('app.string.muted_suffix'), ' (muted)');
      }
      this.volumeText = volText;

      this.buffering = snap.buffering === true;
      if (this.buffering) {
        const percent = snap.buffering_percent;
        if (percent !== undefined && percent !== null) {
          this.bufferingText = this.getString($r('app.string.buffering'), 'Buffering') + ' ' + Math.round(percent).toString() + '%';
        } else {
          this.bufferingText = this.getString($r('app.string.buffering'), 'Buffering');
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
        this.audioTrackText = this.findTrackLabel(audioTracks, activeAudio, $r('app.string.track_default'), 'Default');
        this.subtitleTrackText = this.findTrackLabel(subtitleTracks, activeSubtitle, $r('app.string.track_off'), 'Off');
        if (audioTracks.length === 0 && subtitleTracks.length === 0) {
          this.trackNoticeText = this.getString($r('app.string.msg_no_tracks'), 'No selectable tracks are available');
        } else {
          this.trackNoticeText = '';
        }
      } else {
        this.audioTrackText = this.getString($r('app.string.track_unsupported'), 'Unsupported');
        this.subtitleTrackText = this.getString($r('app.string.track_unsupported'), 'Unsupported');
      }

      const playlist = snap.playlist;
      if (playlist !== undefined && playlist !== null && playlist.items !== undefined) {
        const count: number = playlist.items.length;
        let itemWord = this.getString($r('app.string.label_items'), 'items');
        if (count === 1) {
          itemWord = this.getString($r('app.string.label_item'), 'item');
        }
        this.playlistText = count.toString() + ' ' + itemWord;
        const cursor = playlist.cursor;
        const nextItems: UiPlaylistItem[] = [];
        for (let i = 0; i < playlist.items.length; i++) {
          const item = playlist.items[i];
          const itemTitle: string = item.title !== undefined && item.title.length > 0 ? item.title : this.getString($r('app.string.no_media'), 'No media');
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
        this.playlistText = this.getString($r('app.string.empty_playlist'), '0 items');
      }

      const lastError = snap.last_error;
      if (lastError !== undefined && lastError !== null && lastError.length > 0 && this.message.length === 0) {
        this.message = lastError;
      }
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.getString($r('app.string.msg_snapshot_failed'), 'Snapshot failed') + ': ' + this.errorMessage(e), false);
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

  private handleAudioTrackCycle(): void {
    if (!this.trackSelectSupported) {
      this.setMessage(this.getString($r('app.string.msg_tracks_unsupported'), 'Audio/subtitle track selection is not supported by this backend'), true);
      return;
    }
    if (this.audioTrackCount === 0) {
      this.setMessage(this.getString($r('app.string.msg_no_tracks'), 'No selectable tracks are available'), false);
      return;
    }
    this.dispatchAction(this.actionName('cycle_audio_track'));
  }

  private handleSubtitleTrackCycle(): void {
    if (!this.trackSelectSupported) {
      this.setMessage(this.getString($r('app.string.msg_tracks_unsupported'), 'Audio/subtitle track selection is not supported by this backend'), true);
      return;
    }
    if (this.subtitleTrackCount === 0) {
      this.setMessage(this.getString($r('app.string.msg_no_tracks'), 'No selectable tracks are available'), false);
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
      let message: string = this.getString($r('app.string.msg_url_invalid'), 'Invalid media URL');
      if (validation.errorKey === 'empty') {
        message = this.getString($r('app.string.msg_url_empty'), 'Enter a media URL');
      } else if (validation.errorKey === 'network_disabled') {
        message = this.getString($r('app.string.msg_url_network_disabled'), 'Network playback is unavailable (INTERNET permission or capability is disabled)');
      } else if (validation.errorKey === 'unsupported_scheme') {
        message = this.getString($r('app.string.msg_url_unsupported_scheme'), 'Only file://, http:// and https:// URLs are supported');
      }
      this.setMessage(message, true);
      return;
    }
    const url: string = this.urlInput.trim();
    const action: BridgeAction = { action: 'open_url', url: url, enqueue: enqueue };
    this.dispatchAction(action);
    this.saveSettings();
  }

  private handleOpen(): void {
    this.pickAndImportMedia(false);
  }

  private handleAddLocal(): void {
    this.pickAndImportMedia(true);
  }

  private async pickAndImportMedia(enqueue: boolean): Promise<void> {
    try {
      const context = this.getAbilityContext();
      if (context === undefined) {
        this.setMessage(this.getString($r('app.string.msg_import_failed'), 'Failed to copy selected file into the app sandbox'), true);
        return;
      }
      const documentPicker = new picker.DocumentViewPicker(context);
      const selectOptions = new picker.DocumentSelectOptions();
      const uris: string[] = await documentPicker.select(selectOptions);
      if (uris === undefined || uris === null || uris.length === 0) {
        this.setMessage(this.getString($r('app.string.msg_no_file_selected'), 'No file selected'), false);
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
      const imported: string = this.getString($r('app.string.msg_imported'), 'Imported file into app sandbox');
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
      }
    } catch (err) {
      const e = err as BusinessError;
      const prefix: string = this.getString($r('app.string.msg_import_failed'), 'Failed to copy selected file into the app sandbox');
      this.setMessage(prefix + ': ' + this.errorMessage(e), true);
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
      this.setMessage(this.getString($r('app.string.msg_window_unavailable'), 'Window is unavailable'), true);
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
        this.setMessage(this.getString($r('app.string.msg_fullscreen_on'), 'Fullscreen enabled'), false);
      } else {
        this.setMessage(this.getString($r('app.string.msg_fullscreen_off'), 'Fullscreen disabled'), false);
      }
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.getString($r('app.string.msg_window_failed'), 'Window operation failed') + ': ' + this.errorMessage(e), true);
    }
  }

  private async cycleOrientation(): Promise<void> {
    const context = this.getAbilityContext();
    if (context === undefined) {
      this.setMessage(this.getString($r('app.string.msg_window_unavailable'), 'Window is unavailable'), true);
      return;
    }
    try {
      const win = await window.getLastWindow(context);
      this.orientationStep = (this.orientationStep + 1) % 3;
      let orientation: window.Orientation = window.Orientation.AUTO_ROTATION;
      if (this.orientationStep === 1) {
        orientation = window.Orientation.LANDSCAPE;
        this.orientationLabel = this.getString($r('app.string.orientation_landscape'), 'Landscape');
      } else if (this.orientationStep === 2) {
        orientation = window.Orientation.PORTRAIT;
        this.orientationLabel = this.getString($r('app.string.orientation_portrait'), 'Portrait');
      } else {
        orientation = window.Orientation.AUTO_ROTATION;
        this.orientationLabel = this.getString($r('app.string.orientation_auto'), 'Auto');
      }
      await win.setPreferredOrientation(orientation);
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.getString($r('app.string.msg_orientation_failed'), 'Orientation change failed') + ': ' + this.errorMessage(e), true);
    }
  }

  @Builder
  primaryPane() {
    Column({ space: 8 }) {
      Text($r('app.string.heading'))
        .fontSize(20)
        .fontWeight(FontWeight.Bold)
        .fontColor($r('app.color.primary_text'))
        .maxLines(2)
        .width('100%')

      XComponent({
        id: 'luminaVideoSurface',
        type: XComponentType.SURFACE,
        controller: this.surfaceController
      })
        .width('100%')
        .aspectRatio(VIDEO_ASPECT_RATIO)
        .backgroundColor($r('app.color.video_background'))
        .onLoad(() => {
          const surfaceId: string = this.surfaceController.getXComponentSurfaceId();
          if (surfaceId.length > 0) {
            this.handleSurfaceBound(surfaceId);
          }
        })

      Row({ space: 8 }) {
        if (this.isFullscreen) {
          Button($r('app.string.btn_exit_fullscreen')).fontSize(14).layoutWeight(1).onClick(() => {
            this.toggleFullscreen();
          })
        } else {
          Button($r('app.string.btn_fullscreen')).fontSize(14).layoutWeight(1).onClick(() => {
            this.toggleFullscreen();
          })
        }
        Button($r('app.string.btn_rotate')).fontSize(14).layoutWeight(1).onClick(() => {
          this.cycleOrientation();
        })
      }.width('100%')

      Row({ space: 8 }) {
        Text($r('app.string.label_orientation'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.orientationLabel)
          .fontSize(13)
          .fontColor($r('app.color.primary_text'))
      }.width('100%')
    }
    .width('100%')
  }

  @Builder
  transportSection() {
    Column({ space: 8 }) {
      Row({ space: 8 }) {
        Button($r('app.string.btn_open')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleOpen();
        })
        Button($r('app.string.btn_add_local')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleAddLocal();
        })
      }.width('100%')

      Row({ space: 8 }) {
        Button($r('app.string.btn_play')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handlePlay();
        })
        Button($r('app.string.btn_pause')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handlePause();
        })
        Button($r('app.string.btn_toggle_play')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleTogglePlay();
        })
        Button($r('app.string.btn_stop')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleStop();
        })
      }.width('100%')

      Row({ space: 8 }) {
        Button($r('app.string.btn_seek_back')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleSeek(-10);
        })
        Button($r('app.string.btn_seek_forward')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleSeek(10);
        })
      }.width('100%')

      Row({ space: 8 }) {
        Button($r('app.string.btn_volume_down')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleVolumeStep(-10);
        })
        Button($r('app.string.btn_volume_up')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleVolumeStep(10);
        })
        Button($r('app.string.btn_mute')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleMute();
        })
        Button($r('app.string.btn_speed')).fontSize(14).layoutWeight(1).onClick(() => {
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
        Text($r('app.string.label_url'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text($r('app.string.url_placeholder'))
          .fontSize(12)
          .fontColor($r('app.color.secondary_text'))
          .maxLines(1)
          .layoutWeight(1)
      }.width('100%')

      TextInput({
        placeholder: this.getString($r('app.string.url_placeholder'), 'http(s):// or file:// URL'),
        text: this.urlInput
      })
        .fontSize(14)
        .fontColor($r('app.color.primary_text'))
        .backgroundColor($r('app.color.card_background'))
        .onChange((value: string) => {
          this.urlInput = value;
        })
        .width('100%')

      Row({ space: 8 }) {
        Button($r('app.string.btn_open_url')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleOpenUrl(false);
        })
        Button($r('app.string.btn_enqueue_url')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleOpenUrl(true);
        })
      }.width('100%')

      if (this.networkNoticeText.length > 0) {
        Text(this.networkNoticeText)
          .fontSize(13)
          .fontColor($r('app.color.warning_text'))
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
        Button($r('app.string.btn_audio_track'))
          .fontSize(14)
          .layoutWeight(1)
          .enabled(this.trackSelectSupported && this.audioTrackCount > 0)
          .onClick(() => {
            this.handleAudioTrackCycle();
          })
        Button($r('app.string.btn_subtitle_track'))
          .fontSize(14)
          .layoutWeight(1)
          .enabled(this.trackSelectSupported && this.subtitleTrackCount > 0)
          .onClick(() => {
            this.handleSubtitleTrackCycle();
          })
      }.width('100%')

      Row({ space: 8 }) {
        Text($r('app.string.label_audio'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.audioTrackText)
          .fontSize(13)
          .fontColor($r('app.color.primary_text'))
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .layoutWeight(1)
      }.width('100%')

      Row({ space: 8 }) {
        Text($r('app.string.label_subtitle'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.subtitleTrackText)
          .fontSize(13)
          .fontColor($r('app.color.primary_text'))
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .layoutWeight(1)
      }.width('100%')

      if (this.trackNoticeText.length > 0) {
        Text(this.trackNoticeText)
          .fontSize(13)
          .fontColor($r('app.color.warning_text'))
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
        Text($r('app.string.label_queue'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.playlistText)
          .fontSize(14)
          .fontColor($r('app.color.primary_text'))
          .layoutWeight(1)
        Text(this.getString($r('app.string.label_repeat'), 'Repeat') + ': ' + this.repeatText)
          .fontSize(13)
          .fontColor($r('app.color.secondary_text'))
          .maxLines(1)
      }.width('100%')

      Row({ space: 8 }) {
        Button($r('app.string.btn_prev')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handlePreviousTrack();
        })
        Button($r('app.string.btn_next')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleNextTrack();
        })
        Button($r('app.string.btn_repeat')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleRepeatCycle();
        })
        Button($r('app.string.btn_clear_queue')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleClearPlaylist();
        })
      }.width('100%')

      if (this.playlistItems.length === 0) {
        Text($r('app.string.empty_playlist'))
          .fontSize(13)
          .fontColor($r('app.color.secondary_text'))
          .width('100%')
      } else {
        Column({ space: 4 }) {
          ForEach(this.playlistItems, (item: UiPlaylistItem) => {
            Row({ space: 6 }) {
              Column({ space: 2 }) {
                Text(item.title)
                  .fontSize(13)
                  .fontColor($r('app.color.primary_text'))
                  .maxLines(1)
                  .textOverflow({ overflow: TextOverflow.Ellipsis })
                  .width('100%')
                if (item.detail.length > 0 || item.isCurrent) {
                  Text((item.isCurrent ? this.getString($r('app.string.now_playing_badge'), 'Now playing') + ' ' : '') + item.detail)
                    .fontSize(11)
                    .fontColor($r('app.color.secondary_text'))
                    .maxLines(1)
                    .width('100%')
                }
              }
              .layoutWeight(1)
              .alignItems(HorizontalAlign.Start)

              Button($r('app.string.btn_play_item')).fontSize(12).onClick(() => {
                this.handlePlayIndex(item.index);
              })
              Button($r('app.string.btn_remove_item')).fontSize(12).onClick(() => {
                this.handleRemovePlaylistItem(item.index);
              })
            }
            .width('100%')
            .padding(6)
            .backgroundColor($r('app.color.card_background'))
            .borderRadius(6)
          }, (item: UiPlaylistItem) => item.key)
        }
        .width('100%')
      }
    }
    .width('100%')
  }

  @Builder
  secondaryPane() {
    Column({ space: 8 }) {
      Row({ space: 8 }) {
        Text($r('app.string.label_title'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.title)
          .fontSize(14)
          .fontColor($r('app.color.primary_text'))
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .layoutWeight(1)
      }.width('100%')

      Row({ space: 8 }) {
        Text($r('app.string.label_status'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.statusLabel)
          .fontSize(14)
          .fontColor($r('app.color.primary_text'))
        if (this.bufferingText.length > 0) {
          Text(this.bufferingText)
            .fontSize(14)
            .fontColor($r('app.color.warning_text'))
        }
      }.width('100%')

      Row({ space: 8 }) {
        Text($r('app.string.label_position'))
          .fontSize(14)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.positionText)
          .fontSize(14)
          .fontColor($r('app.color.primary_text'))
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
          Text($r('app.string.label_volume'))
            .fontSize(14)
            .fontWeight(FontWeight.Medium)
            .fontColor($r('app.color.primary_text'))
          Text(this.volumeText)
            .fontSize(14)
            .fontColor($r('app.color.primary_text'))
        }
        Row({ space: 4 }) {
          Text($r('app.string.label_speed'))
            .fontSize(14)
            .fontWeight(FontWeight.Medium)
            .fontColor($r('app.color.primary_text'))
          Text(this.speedText)
            .fontSize(14)
            .fontColor($r('app.color.primary_text'))
        }
      }.width('100%')

      this.transportSection()
      this.urlSection()
      this.trackSection()
      this.playlistSection()

      Row({ space: 8 }) {
        Text($r('app.string.label_message'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.message)
          .fontSize(13)
          .fontColor($r('app.color.primary_text'))
          .maxLines(3)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
          .layoutWeight(1)
      }.width('100%')

      Text(this.bridgeInfo)
        .fontSize(11)
        .fontColor($r('app.color.secondary_text'))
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
    .backgroundColor($r('app.color.page_background'))
    .expandSafeArea([SafeAreaType.SYSTEM], [SafeAreaEdge.TOP, SafeAreaEdge.BOTTOM])
    .onAreaChange((oldValue: Area, newValue: Area) => {
      this.handleRootAreaChange(oldValue, newValue);
    })
  }
}
