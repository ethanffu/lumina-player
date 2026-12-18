/// <reference path="../types/lumina_ohos_bridge.d.ts" />
import { common } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { fileIo, fileUri, picker } from '@kit.CoreFileKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import bridge from 'liblumina_ohos_bridge.so';
import { AvPlayerHost } from '../avplayer/AvPlayerHost';

const DOMAIN: number = 0x0000;
const TAG: string = 'LuminaOhos';
const WIDE_LAYOUT_MIN_WIDTH_VP: number = 720;
const GRID_COLUMNS: number = 12;
const VIDEO_ASPECT_RATIO: number = 16 / 9;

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
  seconds?: number;
  delta_secs?: number;
  volume?: number;
  muted?: boolean;
  speed?: number;
  width?: number;
  height?: number;
}

interface BridgeEventPayload {
  event: string;
  kind?: string;
  text?: string;
}

interface BridgeEventsEnvelope {
  events?: BridgeEventPayload[];
}

interface SnapshotViewport {
  width: number;
  height: number;
}

interface SnapshotPlaylistItem {
  title: string;
  source: BridgeMediaSource;
  duration: number;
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
  audio_tracks?: Object[];
  subtitle_tracks?: Object[];
  active_audio_track?: number | null;
  active_subtitle_track?: number | null;
  chapters?: Object[];
  current_chapter?: number | null;
  viewport?: SnapshotViewport;
  playlist?: SnapshotPlaylist;
}

class LuminaSurfaceController extends XComponentController {
  private host: AvPlayerHost;

  constructor(host: AvPlayerHost) {
    super();
    this.host = host;
  }

  onSurfaceCreated(surfaceId: string): void {
    this.host.setSurface(surfaceId);
  }

  onSurfaceChanged(surfaceId: string, rect: SurfaceRect): void {
    this.host.setSurface(surfaceId);
  }

  onSurfaceDestroyed(surfaceId: string): void {
    this.host.clearSurface(surfaceId);
  }
}

@Entry
@Component
struct Index {
  private host: AvPlayerHost = new AvPlayerHost();
  private surfaceController: LuminaSurfaceController = new LuminaSurfaceController(this.host);
  private eventTimer: number = -1;
  private snapshotTimer: number = -1;
  private active: boolean = false;
  private lastViewportWidth: number = 0;
  private lastViewportHeight: number = 0;

  @State isWideLayout: boolean = false;
  @State status: string = 'idle';
  @State statusLabel: string = 'Idle';
  @State title: string = 'No media';
  @State positionText: string = '00:00 / 00:00';
  @State volume: number = 100;
  @State volumeText: string = '100%';
  @State muted: boolean = false;
  @State speed: number = 1.0;
  @State speedText: string = '1x';
  @State buffering: boolean = false;
  @State bufferingText: string = '';
  @State playlistText: string = '0 items';
  @State message: string = '';
  @State bridgeInfo: string = '';

  aboutToAppear(): void {
    this.active = true;
    this.title = this.getString($r('app.string.no_media'), 'No media');
    this.statusLabel = this.statusText('idle');
    this.refreshBridgeInfo();
    this.host.start();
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
      try {
        const caps: string = bridge.capabilities();
        hilog.info(DOMAIN, TAG, 'capabilities: %{public}s', caps);
      } catch (err) {
        const e = err as BusinessError;
        hilog.warn(DOMAIN, TAG, 'capabilities failed: %{public}s', e.message);
      }
    } catch (err) {
      const e = err as BusinessError;
      this.bridgeInfo = this.getString($r('app.string.msg_bridge_unavailable'), 'Bridge unavailable') + ': ' + this.errorMessage(e);
      hilog.error(DOMAIN, TAG, 'bridgeVersion failed: %{public}s', e.message);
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

      const position: number = snap.position !== undefined ? snap.position : 0;
      const duration: number = snap.duration !== undefined ? snap.duration : 0;
      this.positionText = this.formatTime(position) + ' / ' + this.formatTime(duration);

      let volume: number = snap.volume !== undefined ? snap.volume : 100;
      if (!Number.isFinite(volume)) {
        volume = 100;
      }
      this.volume = volume;
      this.muted = snap.muted === true;
      const speed: number = snap.speed !== undefined ? snap.speed : 1.0;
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

      const playlist = snap.playlist;
      if (playlist !== undefined && playlist !== null && playlist.items !== undefined) {
        const count: number = playlist.items.length;
        let itemWord = this.getString($r('app.string.label_items'), 'items');
        if (count === 1) {
          itemWord = this.getString($r('app.string.label_item'), 'item');
        }
        this.playlistText = count.toString() + ' ' + itemWord;
      } else {
        this.playlistText = this.getString($r('app.string.empty_playlist'), '0 items');
      }
    } catch (err) {
      const e = err as BusinessError;
      this.setMessage(this.getString($r('app.string.msg_snapshot_failed'), 'Snapshot failed') + ': ' + this.errorMessage(e), false);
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

  private actionName(action: string): BridgeAction {
    return { action: action };
  }

  private handlePlay(): void {
    this.dispatchAction(this.actionName('play'));
  }

  private handlePause(): void {
    this.dispatchAction(this.actionName('pause'));
  }

  private handleStop(): void {
    this.dispatchAction(this.actionName('stop'));
  }

  private handleSeek(deltaSecs: number): void {
    const action: BridgeAction = { action: 'seek_relative', delta_secs: deltaSecs };
    this.dispatchAction(action);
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
  }

  private handleMute(): void {
    const action: BridgeAction = { action: 'set_muted', muted: !this.muted };
    this.dispatchAction(action);
  }

  private handleSpeedCycle(): void {
    let next: number = 1.0;
    if (Math.abs(this.speed - 1.0) < 0.01) {
      next = 1.25;
    } else if (Math.abs(this.speed - 1.25) < 0.01) {
      next = 1.5;
    } else {
      next = 1.0;
    }
    const action: BridgeAction = { action: 'set_speed', speed: next };
    this.dispatchAction(action);
  }

  private handleOpen(): void {
    this.pickAndImportMedia();
  }

  private async pickAndImportMedia(): Promise<void> {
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
      const action: BridgeAction = { action: 'open_source', source: { local_path: destPath } };
      this.dispatchAction(action);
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
            this.host.setSurface(surfaceId);
          }
        })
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
      }.width('100%')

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
        Row({ space: 4 }) {
          Text($r('app.string.label_playlist'))
            .fontSize(14)
            .fontWeight(FontWeight.Medium)
            .fontColor($r('app.color.primary_text'))
          Text(this.playlistText)
            .fontSize(14)
            .fontColor($r('app.color.primary_text'))
        }
      }.width('100%')

      Row({ space: 8 }) {
        Button($r('app.string.btn_open')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleOpen();
        })
        Button($r('app.string.btn_play')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handlePlay();
        })
        Button($r('app.string.btn_pause')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handlePause();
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
        Button($r('app.string.btn_volume_down')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleVolumeStep(-10);
        })
        Button($r('app.string.btn_volume_up')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleVolumeStep(10);
        })
      }.width('100%')

      Row({ space: 8 }) {
        Button($r('app.string.btn_mute')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleMute();
        })
        Button($r('app.string.btn_speed')).fontSize(14).layoutWeight(1).onClick(() => {
          this.handleSpeedCycle();
        })
      }.width('100%')

      Row({ space: 8 }) {
        Text($r('app.string.label_message'))
          .fontSize(13)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.primary_text'))
        Text(this.message)
          .fontSize(13)
          .fontColor($r('app.color.primary_text'))
          .maxLines(2)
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
