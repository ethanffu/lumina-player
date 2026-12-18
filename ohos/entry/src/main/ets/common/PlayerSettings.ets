import { common } from '@kit.AbilityKit';
import { preferences } from '@kit.ArkData';
import { BusinessError } from '@kit.BasicServicesKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

const DOMAIN: number = 0x0000;
const TAG: string = 'LuminaSettings';
const STORE_NAME: string = 'lumina_player_settings';
const KEY_VOLUME: string = 'volume';
const KEY_MUTED: string = 'muted';
const KEY_SPEED: string = 'speed';
const KEY_REPEAT: string = 'repeat';
const KEY_LAST_URL: string = 'last_url';

export interface PlayerSettingsData {
  volume: number;
  muted: boolean;
  speed: number;
  repeat: string;
  lastUrl: string;
}

export function defaultPlayerSettings(): PlayerSettingsData {
  return {
    volume: 100,
    muted: false,
    speed: 1.0,
    repeat: 'off',
    lastUrl: ''
  };
}

/**
 * Thin wrapper over HarmonyOS Preferences (API 11+ `getPreferencesSync` /
 * `putSync` / `flushSync`) that persists basic P1 playback preferences.
 * Every operation is failure-tolerant: if the preferences store cannot be
 * opened or written, callers keep working with in-memory defaults and only a
 * hilog warning is emitted.
 */
export class PlayerSettingsStore {
  private store: preferences.Preferences | undefined = undefined;

  load(context: common.UIAbilityContext): PlayerSettingsData {
    const result: PlayerSettingsData = defaultPlayerSettings();
    try {
      const options: preferences.Options = { name: STORE_NAME };
      this.store = preferences.getPreferencesSync(context, options);
      const rawVolume = this.store.getSync(KEY_VOLUME, 100) as number;
      if (typeof rawVolume === 'number' && Number.isFinite(rawVolume)) {
        result.volume = Math.min(100, Math.max(0, rawVolume));
      }
      const rawMuted = this.store.getSync(KEY_MUTED, false) as boolean;
      if (typeof rawMuted === 'boolean') {
        result.muted = rawMuted;
      }
      const rawSpeed = this.store.getSync(KEY_SPEED, 1.0) as number;
      if (typeof rawSpeed === 'number' && Number.isFinite(rawSpeed) && rawSpeed > 0) {
        result.speed = rawSpeed;
      }
      const rawRepeat = this.store.getSync(KEY_REPEAT, 'off') as string;
      if (typeof rawRepeat === 'string' && rawRepeat.length > 0) {
        result.repeat = rawRepeat;
      }
      const rawUrl = this.store.getSync(KEY_LAST_URL, '') as string;
      if (typeof rawUrl === 'string') {
        result.lastUrl = rawUrl;
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'load settings failed: %{public}s', e.message);
      this.store = undefined;
    }
    return result;
  }

  save(context: common.UIAbilityContext | undefined, settings: PlayerSettingsData): void {
    try {
      if (this.store === undefined) {
        if (context === undefined) {
          return;
        }
        const options: preferences.Options = { name: STORE_NAME };
        this.store = preferences.getPreferencesSync(context, options);
      }
      const volume = Number.isFinite(settings.volume) ? Math.min(100, Math.max(0, settings.volume)) : 100;
      const speed = Number.isFinite(settings.speed) && settings.speed > 0 ? settings.speed : 1.0;
      this.store.putSync(KEY_VOLUME, volume);
      this.store.putSync(KEY_MUTED, settings.muted === true);
      this.store.putSync(KEY_SPEED, speed);
      this.store.putSync(KEY_REPEAT, settings.repeat.length > 0 ? settings.repeat : 'off');
      this.store.putSync(KEY_LAST_URL, settings.lastUrl);
      this.store.flushSync();
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'save settings failed: %{public}s', e.message);
    }
  }
}
