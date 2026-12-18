/// <reference path="../types/lumina_ohos_bridge.d.ts" />
import { AbilityConstant, UIAbility, Want } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { fileIo } from '@kit.CoreFileKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { window } from '@kit.ArkUI';
import bridge from 'liblumina_ohos_bridge.so';

const DOMAIN: number = 0x0000;
const TAG: string = 'LuminaOhos';

interface BridgeInitOptions {
  dataDir: string;
  configDir: string;
}

export default class EntryAbility extends UIAbility {
  onCreate(want: Want, launchParam: AbilityConstant.LaunchParam): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'EntryAbility onCreate');
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    this.initBridge();
    windowStage.loadContent('pages/Index', (err) => {
      if (err.code) {
        hilog.error(DOMAIN, TAG, 'Failed to load Index page: %{public}s', JSON.stringify(err));
      }
    });
  }

  onWindowStageDestroy(): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'EntryAbility onWindowStageDestroy');
  }

  onDestroy(): void {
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
