/// <reference path="../types/lumina_ohos_bridge.d.ts" />
import { media } from '@kit.MediaKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { fileIo } from '@kit.CoreFileKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import bridge from 'liblumina_ohos_bridge.so';

const DOMAIN: number = 0x0000;
const TAG: string = 'LuminaAvHost';

interface BridgeFileDescriptor {
  fd: number;
  display_name?: string;
}

interface BridgeMediaSource {
  local_path?: string;
  uri?: string;
  file_descriptor?: BridgeFileDescriptor;
}

interface AvCommandPayload {
  seq: number;
  generation: number;
  op: string;
  source?: BridgeMediaSource;
  start_position_secs?: number | null;
  position_secs?: number;
  volume_percent?: number;
  muted?: boolean;
  speed?: number;
}

interface AvPlayerEventPayload {
  type: string;
  generation: number;
  seq?: number;
  duration_secs?: number;
  width?: number;
  height?: number;
  has_video?: boolean;
  has_audio?: boolean;
  title?: string;
  state?: string;
  position_secs?: number;
  buffering?: boolean;
  percent?: number | null;
  message?: string;
  code?: number;
  ok?: boolean;
  error?: string;
}

interface OpResult {
  ok: boolean;
  error?: string;
}

/**
 * Owns the HarmonyOS AVPlayer instance, binds the XComponent surface and
 * executes `pollAvCommands()` ops sequentially, reporting `onAvPlayerEvent`.
 *
 * v1 notes:
 * - `local_path` is mapped to a sandbox `file://` URL; only `file://` URIs are
 *   accepted (no INTERNET permission, no network playback).
 * - `file_descriptor` is mapped to AVPlayer `fdSrc` (offset 0, length from
 *   fileIo.statSync when available); this mapping is unverified on device.
 * - on-device AVPlayer behavior and NAPI loading are unverified (no device or
 *   signing available in this environment).
 */
export class AvPlayerHost {
  private avPlayer: media.AVPlayer | undefined = undefined;
  private surfaceId: string = '';
  private disposed: boolean = false;
  private pollTimer: number = -1;
  private draining: boolean = false;
  private opQueue: AvCommandPayload[] = [];

  private generation: number = 0;
  private currentTitle: string = '';
  private pendingStartPositionSecs: number | null = null;

  private preparedEmitPromise: Promise<void> | undefined = undefined;
  private statePreparedEmitted: boolean = false;
  private errorReportedInCurrentOp: boolean = false;

  private durationMs: number = 0;
  private lastPositionMs: number = 0;
  private videoWidth: number = 0;
  private videoHeight: number = 0;
  private buffering: boolean = false;
  private bufferingPercent: number | null = null;

  /** Linear AVPlayer volume 0..1 and mute state, preserved across ops/loads. */
  private volume: number = 1.0;
  private muted: boolean = false;

  start(): void {
    if (this.disposed || this.pollTimer !== -1) {
      return;
    }
    this.pollTimer = setInterval(() => {
      this.pollAndExecute();
    }, 100);
    this.pollAndExecute();
  }

  /** Poll and enqueue immediately (call after dispatch so load is picked up without waiting for timer). */
  pumpNow(): void {
    this.pollAndExecute();
  }

  dispose(): void {
    if (this.disposed) {
      return;
    }
    this.disposed = true;
    if (this.pollTimer !== -1) {
      clearInterval(this.pollTimer);
      this.pollTimer = -1;
    }
    this.opQueue = [];
    const player = this.avPlayer;
    this.avPlayer = undefined;
    if (player !== undefined) {
      player.release().catch((err: BusinessError) => {
        hilog.warn(DOMAIN, TAG, 'AVPlayer release failed: %{public}s', err.message);
      });
    }
  }

  setSurface(surfaceId: string): void {
    if (surfaceId.length === 0) {
      return;
    }
    this.surfaceId = surfaceId;
    hilog.info(DOMAIN, TAG, 'surface bound: %{public}s', surfaceId);
    const player = this.avPlayer;
    if (player !== undefined && !this.disposed) {
      try {
        player.surfaceId = surfaceId;
      } catch (err) {
        const e = err as BusinessError;
        hilog.warn(DOMAIN, TAG, 'surfaceId bind failed: %{public}s', e.message);
      }
    }
  }

  clearSurface(surfaceId: string): void {
    if (this.surfaceId === surfaceId) {
      this.surfaceId = '';
    }
  }

  private finiteNonNegative(value: number): number {
    if (!Number.isFinite(value) || value < 0) {
      return 0;
    }
    return value;
  }

  private errorMessage(err: BusinessError): string {
    if (err !== undefined && err !== null && err.message !== undefined && err.message.length > 0) {
      return err.message;
    }
    return 'unknown error';
  }

  private async ensurePlayer(): Promise<media.AVPlayer> {
    if (this.avPlayer !== undefined) {
      return this.avPlayer;
    }
    const created: media.AVPlayer = await media.createAVPlayer();
    if (this.disposed) {
      try {
        await created.release();
      } catch (err) {
        const e = err as BusinessError;
        hilog.warn(DOMAIN, TAG, 'release unused player failed: %{public}s', e.message);
      }
      throw new Error('ohos: AVPlayerHost disposed');
    }
    this.avPlayer = created;
    this.registerCallbacks(created);
    if (this.surfaceId.length > 0) {
      try {
        created.surfaceId = this.surfaceId;
      } catch (err) {
        const e = err as BusinessError;
        hilog.warn(DOMAIN, TAG, 'AVPlayer surfaceId bind failed: %{public}s', e.message);
      }
    }
    return created;
  }

  private registerCallbacks(player: media.AVPlayer): void {
    player.on('stateChange', (state: media.AVPlayerState, reason: media.StateChangeReason): void => {
      this.handleStateChange(state, reason);
    });
    player.on('error', (err: BusinessError): void => {
      this.handlePlayerError(err);
    });
    player.on('timeUpdate', (timeMs: number): void => {
      this.handleTimeUpdate(timeMs);
    });
    player.on('seekDone', (timeMs: number): void => {
      this.handleSeekDone(timeMs);
    });
    player.on('durationUpdate', (durationMs: number): void => {
      this.handleDurationUpdate(durationMs);
    });
    player.on('bufferingUpdate', (infoType: media.BufferingInfoType, value: number): void => {
      this.handleBufferingUpdate(infoType, value);
    });
    player.on('videoSizeChange', (width: number, height: number): void => {
      this.handleVideoSizeChange(width, height);
    });
  }

  private emitEvent(event: AvPlayerEventPayload): void {
    if (this.disposed) {
      return;
    }
    try {
      bridge.onAvPlayerEvent(JSON.stringify(event));
    } catch (err) {
      const e = err as BusinessError;
      hilog.error(DOMAIN, TAG, 'onAvPlayerEvent failed: %{public}s', e.message);
    }
  }

  private emitState(state: string): void {
    const event: AvPlayerEventPayload = {
      type: 'state',
      generation: this.generation,
      state: state
    };
    this.emitEvent(event);
  }

  private emitWarning(message: string): void {
    const event: AvPlayerEventPayload = {
      type: 'warning',
      generation: this.generation,
      message: message
    };
    this.emitEvent(event);
  }

  private emitError(message: string, code: number | undefined): void {
    const event: AvPlayerEventPayload = {
      type: 'error',
      generation: this.generation,
      message: message
    };
    if (code !== undefined) {
      event.code = code;
    }
    this.emitEvent(event);
  }

  private handleStateChange(state: media.AVPlayerState, reason: media.StateChangeReason): void {
    if (this.disposed) {
      return;
    }
    hilog.debug(DOMAIN, TAG, 'stateChange %{public}s reason %{public}d', state, reason);
    if (state === 'prepared') {
      if (!this.statePreparedEmitted) {
        this.statePreparedEmitted = true;
        this.emitState('prepared');
      }
      this.emitPreparedOnce().catch((err: BusinessError) => {
        hilog.error(DOMAIN, TAG, 'emitPrepared failed: %{public}s', this.errorMessage(err));
      });
      return;
    }
    if (state === 'completed') {
      // Report EOF separately; do not emit a conflicting `stopped` state.
      const event: AvPlayerEventPayload = { type: 'completed', generation: this.generation };
      this.emitEvent(event);
      return;
    }
    if (state === 'released') {
      this.emitState('idle');
      return;
    }
    if (state === 'error') {
      // The error callback carries code/message and reports the error event.
      return;
    }
    if (state === 'idle' || state === 'initialized' || state === 'playing' || state === 'paused' || state === 'stopped') {
      this.emitState(state);
    }
  }

  private emitPreparedOnce(): Promise<void> {
    if (this.preparedEmitPromise !== undefined) {
      return this.preparedEmitPromise;
    }
    const promise: Promise<void> = this.doEmitPrepared();
    this.preparedEmitPromise = promise;
    return promise;
  }

  private async doEmitPrepared(): Promise<void> {
    const player = this.avPlayer;
    if (player === undefined || this.disposed) {
      return;
    }
    let durationMs = this.durationMs;
    try {
      const reportedDuration = this.finiteNonNegative(player.duration);
      if (reportedDuration > 0) {
        durationMs = reportedDuration;
        this.durationMs = reportedDuration;
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'read duration failed: %{public}s', e.message);
    }
    let width = this.videoWidth;
    let height = this.videoHeight;
    try {
      const reportedWidth = this.finiteNonNegative(player.width);
      const reportedHeight = this.finiteNonNegative(player.height);
      if (reportedWidth > 0 && reportedHeight > 0) {
        width = Math.round(reportedWidth);
        height = Math.round(reportedHeight);
        this.videoWidth = width;
        this.videoHeight = height;
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'read video size failed: %{public}s', e.message);
    }
    let hasVideo: boolean = width > 0 && height > 0;
    let hasAudio: boolean = false;
    let trackCount = 0;
    try {
      const tracks: media.MediaDescription[] = await player.getTrackDescription();
      trackCount = tracks.length;
      for (let i = 0; i < tracks.length; i++) {
        const rawType: Object = tracks[i][media.MediaDescriptionKey.MD_KEY_TRACK_TYPE];
        const typeNumber: number = rawType as number;
        const typeText: string = rawType as string;
        if (typeNumber === media.MediaType.MEDIA_TYPE_VID || typeText === 'video') {
          hasVideo = true;
        } else if (typeNumber === media.MediaType.MEDIA_TYPE_AUD || typeText === 'audio') {
          hasAudio = true;
        }
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'getTrackDescription failed: %{public}s', e.message);
    }
    if (trackCount === 0) {
      // Track discovery unavailable/failed: assume audio-only unless a video
      // surface size was already reported.
      hasAudio = true;
    }
    if (this.disposed) {
      return;
    }
    const prepared: AvPlayerEventPayload = {
      type: 'prepared',
      generation: this.generation,
      duration_secs: durationMs / 1000,
      width: width,
      height: height,
      has_video: hasVideo,
      has_audio: hasAudio,
      title: this.currentTitle
    };
    this.emitEvent(prepared);

    const startSecs = this.pendingStartPositionSecs;
    this.pendingStartPositionSecs = null;
    if (startSecs !== null && startSecs > 0) {
      let startMs = Math.round(startSecs * 1000);
      if (!Number.isFinite(startMs) || startMs < 0) {
        startMs = 0;
      }
      if (durationMs > 0 && startMs > durationMs) {
        startMs = durationMs;
      }
      try {
        player.seek(startMs);
      } catch (err) {
        const e = err as BusinessError;
        this.emitWarning('ohos: failed to apply start position: ' + this.errorMessage(e));
      }
    }
  }

  private handlePlayerError(err: BusinessError): void {
    if (this.disposed) {
      return;
    }
    this.errorReportedInCurrentOp = true;
    const message: string = 'ohos: AVPlayer error: ' + this.errorMessage(err);
    let code: number | undefined = undefined;
    if (err !== undefined && err !== null && typeof err.code === 'number') {
      code = err.code;
    }
    this.emitError(message, code);
  }

  private handleTimeUpdate(timeMs: number): void {
    if (this.disposed) {
      return;
    }
    const positionMs = this.finiteNonNegative(timeMs);
    this.lastPositionMs = positionMs;
    this.refreshDurationFromPlayer();
    const event: AvPlayerEventPayload = {
      type: 'position',
      generation: this.generation,
      position_secs: positionMs / 1000,
      duration_secs: this.durationMs / 1000
    };
    this.emitEvent(event);
  }

  private handleSeekDone(timeMs: number): void {
    if (this.disposed) {
      return;
    }
    const positionMs = this.finiteNonNegative(timeMs);
    this.lastPositionMs = positionMs;
    this.refreshDurationFromPlayer();
    const event: AvPlayerEventPayload = {
      type: 'position',
      generation: this.generation,
      position_secs: positionMs / 1000,
      duration_secs: this.durationMs / 1000
    };
    this.emitEvent(event);
  }

  private handleDurationUpdate(durationMs: number): void {
    if (this.disposed) {
      return;
    }
    const duration = this.finiteNonNegative(durationMs);
    if (duration > 0) {
      this.durationMs = duration;
    }
    const event: AvPlayerEventPayload = {
      type: 'position',
      generation: this.generation,
      position_secs: this.lastPositionMs / 1000,
      duration_secs: this.durationMs / 1000
    };
    this.emitEvent(event);
  }

  private refreshDurationFromPlayer(): void {
    const player = this.avPlayer;
    if (player === undefined) {
      return;
    }
    try {
      const duration = this.finiteNonNegative(player.duration);
      if (duration > 0) {
        this.durationMs = duration;
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.debug(DOMAIN, TAG, 'read duration failed: %{public}s', e.message);
    }
  }

  private handleBufferingUpdate(infoType: media.BufferingInfoType, value: number): void {
    if (this.disposed) {
      return;
    }
    if (infoType === media.BufferingInfoType.BUFFERING_START) {
      this.buffering = true;
      this.bufferingPercent = null;
      const event: AvPlayerEventPayload = {
        type: 'buffering',
        generation: this.generation,
        buffering: true,
        percent: null
      };
      this.emitEvent(event);
    } else if (infoType === media.BufferingInfoType.BUFFERING_END) {
      this.buffering = false;
      this.bufferingPercent = null;
      const event: AvPlayerEventPayload = {
        type: 'buffering',
        generation: this.generation,
        buffering: false,
        percent: null
      };
      this.emitEvent(event);
    } else if (infoType === media.BufferingInfoType.BUFFERING_PERCENT) {
      let percent = Math.round(value);
      if (!Number.isFinite(percent) || percent < 0) {
        percent = 0;
      }
      if (percent > 100) {
        percent = 100;
      }
      this.bufferingPercent = percent;
      const event: AvPlayerEventPayload = {
        type: 'buffering',
        generation: this.generation,
        buffering: this.buffering,
        percent: percent
      };
      this.emitEvent(event);
    }
  }

  private handleVideoSizeChange(width: number, height: number): void {
    if (this.disposed) {
      return;
    }
    const w = this.finiteNonNegative(width);
    const h = this.finiteNonNegative(height);
    if (w > 0 && h > 0) {
      this.videoWidth = Math.round(w);
      this.videoHeight = Math.round(h);
    }
  }

  private pollAndExecute(): void {
    if (this.disposed) {
      return;
    }
    let ops: AvCommandPayload[] = [];
    try {
      const raw: string = bridge.pollAvCommands();
      if (raw !== undefined && raw !== null && raw.length > 0) {
        const parsed = JSON.parse(raw) as AvCommandPayload[];
        if (parsed !== undefined && parsed !== null) {
          ops = parsed;
        }
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.error(DOMAIN, TAG, 'pollAvCommands failed: %{public}s', e.message);
      return;
    }
    for (let i = 0; i < ops.length; i++) {
      this.opQueue.push(ops[i]);
    }
    if (!this.draining && this.opQueue.length > 0) {
      this.draining = true;
      this.drainQueue().catch((err: BusinessError) => {
        hilog.error(DOMAIN, TAG, 'drainQueue failed: %{public}s', this.errorMessage(err));
      });
    }
  }

  private async drainQueue(): Promise<void> {
    try {
      while (!this.disposed && this.opQueue.length > 0) {
        const op = this.opQueue.shift();
        if (op === undefined) {
          continue;
        }
        if (op.generation < this.generation) {
          this.emitCommandResult(op, false, 'ohos: stale AVPlayer op generation');
          continue;
        }
        this.generation = op.generation;
        this.errorReportedInCurrentOp = false;
        let result: OpResult;
        try {
          result = await this.executeOp(op);
        } catch (err) {
          const e = err as BusinessError;
          result = { ok: false, error: 'ohos: ' + this.errorMessage(e) };
        }
        if (result.ok) {
          this.emitCommandResult(op, true, undefined);
        } else {
          const message: string = result.error !== undefined ? result.error : 'ohos: AVPlayer op failed';
          this.emitCommandResult(op, false, message);
        }
      }
    } finally {
      this.draining = false;
      if (!this.disposed && this.opQueue.length > 0) {
        this.draining = true;
        this.drainQueue().catch((err: BusinessError) => {
          hilog.error(DOMAIN, TAG, 'drainQueue failed: %{public}s', this.errorMessage(err));
        });
      }
    }
  }

  private emitCommandResult(op: AvCommandPayload, ok: boolean, error: string | undefined): void {
    const event: AvPlayerEventPayload = {
      type: 'command_result',
      generation: op.generation,
      seq: op.seq,
      ok: ok
    };
    if (!ok && error !== undefined) {
      event.error = error;
    }
    this.emitEvent(event);
  }

  private async executeOp(op: AvCommandPayload): Promise<OpResult> {
    try {
      if (op.op === 'load') {
        return await this.executeLoad(op);
      }
      if (op.op === 'play') {
        const player = await this.ensurePlayer();
        if (player.state === 'playing') {
          return { ok: true };
        }
        await player.play();
        return { ok: true };
      }
      if (op.op === 'pause') {
        const player = await this.ensurePlayer();
        if (player.state === 'paused' || player.state === 'stopped' || player.state === 'idle') {
          return { ok: true };
        }
        await player.pause();
        return { ok: true };
      }
      if (op.op === 'stop') {
        this.buffering = false;
        this.bufferingPercent = null;
        const player = this.avPlayer;
        if (player === undefined) {
          return { ok: true };
        }
        if (player.state === 'idle' || player.state === 'stopped') {
          return { ok: true };
        }
        await player.stop();
        return { ok: true };
      }
      if (op.op === 'release') {
        this.buffering = false;
        this.bufferingPercent = null;
        const player = this.avPlayer;
        this.avPlayer = undefined;
        if (player === undefined) {
          return { ok: true };
        }
        await player.release();
        return { ok: true };
      }
      if (op.op === 'seek') {
        return this.executeSeek(op);
      }
      if (op.op === 'set_volume') {
        return this.executeSetVolume(op);
      }
      if (op.op === 'set_mute') {
        return this.executeSetMute(op);
      }
      if (op.op === 'set_speed') {
        return this.executeSetSpeed(op);
      }
      return { ok: false, error: 'ohos: unsupported AVPlayer op: ' + op.op };
    } catch (err) {
      const e = err as BusinessError;
      const message: string = 'ohos: ' + this.errorMessage(e);
      if (op.op === 'load' && !this.errorReportedInCurrentOp) {
        this.errorReportedInCurrentOp = true;
        this.emitError(message, undefined);
      }
      return { ok: false, error: message };
    }
  }

  private async executeLoad(op: AvCommandPayload): Promise<OpResult> {
    this.currentTitle = this.deriveTitle(op.source);
    const start = op.start_position_secs;
    this.pendingStartPositionSecs = (start !== undefined && start !== null) ? start : null;
    this.preparedEmitPromise = undefined;
    this.statePreparedEmitted = false;
    this.errorReportedInCurrentOp = false;
    this.durationMs = 0;
    this.lastPositionMs = 0;
    this.videoWidth = 0;
    this.videoHeight = 0;
    this.buffering = false;
    this.bufferingPercent = null;

    const player = await this.ensurePlayer();
    if (player.state !== 'idle') {
      await player.reset();
    }
    const source = op.source;
    if (source === undefined) {
      throw new Error('ohos: load op is missing source');
    }
    if (source.local_path !== undefined && source.local_path.length > 0) {
      if (!source.local_path.startsWith('/')) {
        throw new Error('ohos: local_path must be an absolute sandbox path');
      }
      player.url = this.toFileUri(source.local_path);
    } else if (source.uri !== undefined && source.uri.length > 0) {
      if (!source.uri.startsWith('file://')) {
        throw new Error('ohos: only file:// URIs are supported in v1 (no network playback)');
      }
      player.url = source.uri;
    } else if (source.file_descriptor !== undefined) {
      const avFd: media.AVFileDescriptor = {
        fd: source.file_descriptor.fd,
        offset: 0
      };
      try {
        const stat = fileIo.statSync(source.file_descriptor.fd);
        if (stat.size > 0) {
          avFd.length = stat.size;
        }
      } catch (err) {
        const e = err as BusinessError;
        hilog.warn(DOMAIN, TAG, 'stat fd failed: %{public}s', e.message);
      }
      player.fdSrc = avFd;
    } else {
      throw new Error('ohos: unsupported MediaSource for AVPlayer');
    }
    if (this.surfaceId.length > 0) {
      player.surfaceId = this.surfaceId;
    }
    await player.prepare();
    if (!this.statePreparedEmitted) {
      this.statePreparedEmitted = true;
      this.emitState('prepared');
    }
    await this.emitPreparedOnce();
    this.applyHostVolume(player);
    return { ok: true };
  }

  private executeSeek(op: AvCommandPayload): OpResult {
    const player = this.avPlayer;
    if (player === undefined) {
      return { ok: false, error: 'ohos: AVPlayer not initialized' };
    }
    const positionSecs = op.position_secs !== undefined ? op.position_secs : 0;
    let positionMs = Math.round(positionSecs * 1000);
    if (!Number.isFinite(positionMs) || positionMs < 0) {
      positionMs = 0;
    }
    if (this.durationMs > 0 && positionMs > this.durationMs) {
      positionMs = this.durationMs;
    }
    player.seek(positionMs);
    return { ok: true };
  }

  private executeSetVolume(op: AvCommandPayload): OpResult {
    const percent = op.volume_percent !== undefined ? op.volume_percent : 100;
    let clamped = percent;
    if (!Number.isFinite(clamped)) {
      clamped = 100;
    }
    if (clamped < 0) {
      clamped = 0;
    }
    if (clamped > 100) {
      clamped = 100;
    }
    this.volume = clamped / 100;
    const player = this.avPlayer;
    if (player === undefined) {
      return { ok: true };
    }
    player.setVolume(this.muted ? 0 : this.volume);
    return { ok: true };
  }

  private executeSetMute(op: AvCommandPayload): OpResult {
    this.muted = op.muted === true;
    const player = this.avPlayer;
    if (player === undefined) {
      return { ok: true };
    }
    player.setVolume(this.muted ? 0 : this.volume);
    return { ok: true };
  }

  private executeSetSpeed(op: AvCommandPayload): OpResult {
    const player = this.avPlayer;
    if (player === undefined) {
      return { ok: false, error: 'ohos: AVPlayer not initialized' };
    }
    const speed = op.speed !== undefined ? op.speed : 1.0;
    const mapped = this.mapPlaybackSpeed(speed);
    if (mapped === undefined) {
      const message = 'ohos: AVPlayer does not support playback speed ' + speed.toString();
      this.emitWarning(message);
      return { ok: false, error: message };
    }
    try {
      player.setSpeed(mapped);
      return { ok: true };
    } catch (err) {
      const e = err as BusinessError;
      const message = 'ohos: AVPlayer setSpeed failed: ' + this.errorMessage(e);
      this.emitWarning(message);
      return { ok: false, error: message };
    }
  }

  private mapPlaybackSpeed(speed: number): media.PlaybackSpeed | undefined {
    if (!Number.isFinite(speed) || speed <= 0) {
      return undefined;
    }
    if (Math.abs(speed - 0.125) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_0_125_X;
    }
    if (Math.abs(speed - 0.25) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_0_25_X;
    }
    if (Math.abs(speed - 0.5) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_0_50_X;
    }
    if (Math.abs(speed - 0.75) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_0_75_X;
    }
    if (Math.abs(speed - 1.0) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_1_00_X;
    }
    if (Math.abs(speed - 1.25) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_1_25_X;
    }
    if (Math.abs(speed - 1.5) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_1_50_X;
    }
    if (Math.abs(speed - 1.75) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_1_75_X;
    }
    if (Math.abs(speed - 2.0) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_2_00_X;
    }
    if (Math.abs(speed - 3.0) < 0.0001) {
      return media.PlaybackSpeed.SPEED_FORWARD_3_00_X;
    }
    return undefined;
  }

  private applyHostVolume(player: media.AVPlayer): void {
    try {
      player.setVolume(this.muted ? 0 : this.volume);
    } catch (err) {
      const e = err as BusinessError;
      this.emitWarning('ohos: failed to apply stored volume: ' + this.errorMessage(e));
    }
  }

  private toFileUri(localPath: string): string {
    const segments: string[] = localPath.split('/');
    let encoded = '';
    for (let i = 0; i < segments.length; i++) {
      if (i > 0) {
        encoded += '/';
      }
      encoded += encodeURIComponent(segments[i]);
    }
    return 'file://' + encoded;
  }

  private deriveTitle(source: BridgeMediaSource | undefined): string {
    if (source === undefined) {
      return 'Untitled';
    }
    if (source.local_path !== undefined && source.local_path.length > 0) {
      return this.baseName(source.local_path);
    }
    if (source.uri !== undefined && source.uri.length > 0) {
      return this.baseName(source.uri);
    }
    if (source.file_descriptor !== undefined && source.file_descriptor.display_name !== undefined &&
      source.file_descriptor.display_name.length > 0) {
      return source.file_descriptor.display_name;
    }
    return 'Untitled';
  }

  private baseName(value: string): string {
    let text = value;
    const queryIndex = text.indexOf('?');
    if (queryIndex >= 0) {
      text = text.substring(0, queryIndex);
    }
    const slashIndex = text.lastIndexOf('/');
    if (slashIndex >= 0) {
      text = text.substring(slashIndex + 1);
    }
    if (text.length === 0) {
      return value;
    }
    return text;
  }
}
