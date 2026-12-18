/// <reference path="../types/lumina_ohos_bridge.d.ts" />
import { AbilityConstant, UIAbility, Want } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { fileIo } from '@kit.CoreFileKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { display, window } from '@kit.ArkUI';
import bridge from 'liblumina_ohos_bridge.so';

const DOMAIN: number = 0x0000;
const TAG: string = 'LuminaOhos';

interface BridgeInitOptions {
  dataDir: string;
  configDir: string;
}

interface BridgeResizeViewportAction {
  action: string;
  width: number;
  height: number;
}

/**
 * Stage entry ability: prepares sandbox directories, initialises the Rust
 * bridge, loads the adaptive Index page and forwards main-window viewport size
 * changes (in vp) to the bridge.
 *
 * Baseline lifecycle only: the shell is foreground-only; AVSession, background
 * audio and audio focus are out of scope for this skeleton.
 */
export default class EntryAbility extends UIAbility {
  private mainWindow: window.Window | undefined = undefined;
  private windowSizeCallback: ((size: window.Size) => void) | undefined = undefined;

  onCreate(want: Want, launchParam: AbilityConstant.LaunchParam): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'EntryAbility onCreate');
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    this.initBridge();
    this.bindMainWindow(windowStage);
    windowStage.loadContent('pages/Index', (err) => {
      if (err.code) {
        hilog.error(DOMAIN, TAG, 'Failed to load Index page: %{public}s', JSON.stringify(err));
      } else {
        this.reportCurrentWindowSize();
      }
    });
  }

  onWindowStageDestroy(): void {
    this.unbindMainWindow();
    hilog.info(DOMAIN, TAG, '%{public}s', 'EntryAbility onWindowStageDestroy');
  }

  onForeground(): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'EntryAbility onForeground');
    this.reportCurrentWindowSize();
  }

  onBackground(): void {
    // Baseline foreground-only shell: keep the lifecycle hook logged without
    // starting background playback or AVSession work.
    hilog.info(DOMAIN, TAG, '%{public}s', 'EntryAbility onBackground');
  }

  onDestroy(): void {
    this.unbindMainWindow();
    try {
      const result: string = bridge.shutdown();
      hilog.info(DOMAIN, TAG, 'bridge shutdown: %{public}s', result);
    } catch (err) {
      const e = err as BusinessError;
      hilog.error(DOMAIN, TAG, 'bridge shutdown failed: %{public}s', e.message);
    }
  }

  private initBridge(): void {
    try {
      const baseDir: string = this.context.filesDir + '/lumina';
      const dataDir: string = baseDir + '/data';
      const configDir: string = baseDir + '/config';
      this.ensureDir(baseDir);
      this.ensureDir(dataDir);
      this.ensureDir(configDir);
      const options: BridgeInitOptions = { dataDir: dataDir, configDir: configDir };
      const result: string = bridge.init(JSON.stringify(options));
      hilog.info(DOMAIN, TAG, 'bridge init: %{public}s', result);
    } catch (err) {
      const e = err as BusinessError;
      hilog.error(DOMAIN, TAG, 'bridge init failed: %{public}s', e.message);
    }
  }

  private bindMainWindow(windowStage: window.WindowStage): void {
    try {
      const mainWindow: window.Window = windowStage.getMainWindowSync();
      this.mainWindow = mainWindow;
      const callback: (size: window.Size) => void = (size: window.Size): void => {
        this.forwardViewportFromPixels(size.width, size.height);
      };
      this.windowSizeCallback = callback;
      mainWindow.on('windowSizeChange', callback);
      this.reportCurrentWindowSize();
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'bind main window failed: %{public}s', e.message);
    }
  }

  private unbindMainWindow(): void {
    const mainWindow: window.Window | undefined = this.mainWindow;
    const callback: ((size: window.Size) => void) | undefined = this.windowSizeCallback;
    this.mainWindow = undefined;
    this.windowSizeCallback = undefined;
    if (mainWindow !== undefined && callback !== undefined) {
      try {
        mainWindow.off('windowSizeChange', callback);
      } catch (err) {
        const e = err as BusinessError;
        hilog.warn(DOMAIN, TAG, 'unbind windowSizeChange failed: %{public}s', e.message);
      }
    }
  }

  private reportCurrentWindowSize(): void {
    const mainWindow: window.Window | undefined = this.mainWindow;
    if (mainWindow === undefined) {
      return;
    }
    try {
      const rect: window.Rect = mainWindow.getWindowProperties().windowRect;
      this.forwardViewportFromPixels(rect.width, rect.height);
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'getWindowProperties failed: %{public}s', e.message);
    }
  }

  private forwardViewportFromPixels(widthPx: number, heightPx: number): void {
    const widthVp: number = this.pixelsToVp(widthPx);
    const heightVp: number = this.pixelsToVp(heightPx);
    if (widthVp <= 0 || heightVp <= 0) {
      return;
    }
    this.dispatchResizeViewport(widthVp, heightVp);
  }

  private pixelsToVp(valuePx: number): number {
    if (!Number.isFinite(valuePx) || valuePx <= 0) {
      return 0;
    }
    let density: number = 1;
    try {
      const displayInfo = display.getDefaultDisplaySync();
      if (Number.isFinite(displayInfo.densityPixels) && displayInfo.densityPixels > 0) {
        density = displayInfo.densityPixels;
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.debug(DOMAIN, TAG, 'getDefaultDisplaySync failed: %{public}s', e.message);
    }
    return Math.round(valuePx / density);
  }

  private dispatchResizeViewport(width: number, height: number): void {
    try {
      const action: BridgeResizeViewportAction = {
        action: 'resize_viewport',
        width: width,
        height: height
      };
      bridge.dispatch(JSON.stringify(action));
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'resize_viewport dispatch failed: %{public}s', e.message);
    }
  }

  private ensureDir(dir: string): void {
    try {
      if (!fileIo.accessSync(dir)) {
        fileIo.mkdirSync(dir, true);
      }
    } catch (err) {
      const e = err as BusinessError;
      hilog.warn(DOMAIN, TAG, 'mkdir failed for %{public}s: %{public}s', dir, e.message);
    }
  }
}
