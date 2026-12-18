# T4 移动 FFI 桥接对齐说明（OHOS NAPI / Android JNI / iOS C ABI）

- 状态：Keel 提出的 T4 桥接对齐说明（Item 111 / W2），基于当前 `main`（`4143662`）与已合并的 T2 能力合同、T3 平台适配及三套现有移动桥实现。
- 范围：仅说明共享 `crates/lumina-mobile-core/**` 合同与现有 `crates/lumina-ohos-bridge`、`crates/lumina-android-bridge`、`crates/lumina-ios-bridge` 的对齐关系和增量迁移步骤；本 PR 不修改任何桥接、后端或共享核心文件。
- 所有权：Keel 设计共享合同与纯数据辅助（`HostBridge`/`HostOp`/`HostEvent`/`HostSession`/`MobileError`、`ui_capabilities`）；Lantern（OHOS）、Skiff（Android）、Sextant（iOS）在各自 crate 实现迁移；`lumina-core` 等共享层变更走 Helm -> Compass。

## 1. 共享合同摘要

`lumina-mobile-core` 现有与新增合同（本仓库）：

- `HostBridge<O>`（`src/host.rs:242`）：FIFO 操作队列、单调且回绕安全的序号（`0` 保留，从 `1` 开始并跳过仍 pending 的序号）、媒体 generation 隔离、pending 完成跟踪、`poll_ops` 排空但不清理 pending、重复/未知序号与 malformed 回调拒绝（`HostEventStatus`，`src/host.rs:220`）。`HostOp`/`HostEvent` 信封分别为 `{seq, generation, op}`（`src/host.rs:198`）和 `{generation, seq?, event}`（`src/host.rs:209`）。
- `HostSession<O>`（`src/session.rs:71`）：显式 start/shutdown 生命周期、幂等关闭、毒锁恢复、`dispatch`/`begin_generation`/`poll_ops`/`on_host_event`。
- `MobileError`（`src/host.rs:83`）：稳定 snake_case 错误码（`code()`）与无前缀消息（`message()`），`Display` 为 `"{code}: {message}"`，并附带未来 `CoreError` 映射表。
- 新增 `ui_capabilities`（`src/ui_capabilities.rs`）：`UiFeature`（39 个 `BackendFeature` snake_case 标识，`src/ui_capabilities.rs:55`）、`UiHwDecMode`、`UiSourceKind`、`UiCapabilitySnapshot`（`src/ui_capabilities.rs:396`）、全部 46 个 `UiCommandName`/`UiCommand`（`src/ui_capabilities.rs:868`、`:1122`）以及 `supports_command`/`normalize_command`（`:755`、`:784`）。纯数据、零新增依赖，镜像 `lumina-core` 的 `PlaybackCapabilities`/`PlaybackBackend` 能力与命令映射；`lumina-core` 仍是规范来源。

## 2. 当前三桥导出与 wire 模式（基于现有代码）

三套桥目前都是**同步 JSON 字符串**接口，共用一套进程级 `Mutex<Option<...>>` 单例、相同的 `BridgeAction`/`BridgeEvent`/`BridgeSnapshot` 投影思路（各后端 crate 的 `src/bridge.rs`），并各自维护独立的序号/generation 状态机，尚未直接复用 `HostBridge`/`HostSession`。

### 2.1 OHOS NAPI（`crates/lumina-ohos-bridge`）

- 导出：`#[napi]` 函数 `bridge_version`、`bridge_health`、`capabilities`、`init`、`shutdown`、`snapshot`、`dispatch`、`poll_events`、`poll_av_commands`、`on_av_player_event`（`crates/lumina-ohos-bridge/src/lib.rs:229-351`）。注释声明 ArkTS 侧为 camelCase 名称（`lib.rs:7-10`）；返回值均为 JSON `String`，错误通过 `napi_ohos::Error::from_reason` 抛出（`lib.rs:103-105`、`:131-151`）。
- 单例与初始化：`STATE: Mutex<Option<SendBridgeState>>`（`lib.rs:95`）；`InitOptions` 为 camelCase `dataDir`/`configDir`（`lib.rs:36-41`），`init_inner`（`lib.rs:153-226`）创建目录后仍以 `unsafe { std::env::set_var(ENV_CONFIG_DIR, ...) }` 注入路径（`lib.rs:189-194`），未调用 T3 `init_app_paths`。同目录重复 `init` 幂等，不同目录返回 `already_initialized:` 字符串（`lib.rs:166-174`）。
- 能力导出：`capabilities` 与 `init`/`health` 返回平台 DTO `AvPlayerCapabilities`（`lib.rs:43-60`、`:112-129`、`:240-244`；字段见 `crates/lumina-backend-ohos/src/avplayer.rs:45-58`）。后端已有 `shared_playback_capabilities()`（`avplayer.rs:102-143`）并通过 `PlaybackBackend::capabilities()` 暴露（`crates/lumina-backend-ohos/src/backend.rs:722-724`），但桥接的 `capabilities`/`init`/`health` JSON 尚未导出共享 `PlaybackCapabilities`，也没有 `UiCapabilitySnapshot` 解析/unknown-feature/revision 字段。
- 操作与事件 wire：`poll_av_commands` 调用 `backend.drain_ops()` 返回 `Vec<AvPlayerOp>` JSON 数组（`lib.rs:315-326`），元素形状为 `{seq, generation, op, ...}`（`crates/lumina-backend-ohos/src/avplayer.rs:164-169`，`op` 为 snake_case 内部标签 `:173-195`）；`on_av_player_event` 解析 `AvPlayerEvent`（`lib.rs:328-351`，事件形状 `{generation, seq?, type, ...}` 见 `avplayer.rs:256-264`）。`dispatch` 接受 `BridgeAction` JSON 并返回 `{"events":[...]}`（`lib.rs:282-299`）；`poll_events` 仅把后端事件灌入 controller 并返回 `BridgeEventsResponse`（`lib.rs:301-313`；DTO 见 `crates/lumina-backend-ohos/src/bridge.rs:335-343`）。

### 2.2 Android JNI（`crates/lumina-android-bridge`）

- 导出：Kotlin `io.github.ethanffu.luminaplayer.bridge.LuminaBridge` 对象的静态 JNI 符号 `Java_..._nativeBridgeVersion`/`nativeBridgeHealth`/`nativeCapabilities`/`nativeInit`/`nativeShutdown`/`nativeSnapshot`/`nativeDispatch`/`nativePollEvents`/`nativePollHostCommands`/`nativeOnHostEvent`（`crates/lumina-android-bridge/src/lib.rs:351-474`；模块注释 `:7-15`）。成功返回 Java `String` JSON，失败通过 `throw_new("java/lang/RuntimeException", ...)` 抛出字符串消息（`lib.rs:307-348`），panic 也转为字符串异常。
- 单例与初始化：`STATE`（`lib.rs:100`）；`InitOptions` camelCase `dataDir`/`configDir`（`lib.rs:41-46`），`init_inner`（`lib.rs:147-218`）同样用 `set_var`（`lib.rs:182-187`）；同目录幂等、不同目录 `already_initialized:`（`lib.rs:158-167`）。`shutdown_inner` 只调用 `controller.shutdown()` 而不清空单例（`lib.rs:220-226`）。
- 能力导出：`capabilities`/`init`/`health` 返回 `ExoPlayerCapabilities`（`lib.rs:48-65`、`:112-145`；字段见 `crates/lumina-backend-android/src/exoplayer.rs:44-57`）。**关键缺口**：`ExoPlayerBackend` 的 `PlaybackBackend` 实现未覆写 `capabilities()`（`crates/lumina-backend-android/src/backend.rs:697-719`），控制器会走共享 trait 的默认 `desktop_full`，与平台 JSON 声明的窄能力矩阵不一致；也尚未提供共享 `PlaybackCapabilities` 或 `UiCapabilitySnapshot` 输出。
- 操作与事件 wire：`poll_host_commands` 调用 `backend.drain_ops()` 返回 `Vec<ExoPlayerOp>` JSON 数组（`lib.rs:267-274`；形状 `{seq, generation, op, ...}` 见 `crates/lumina-backend-android/src/exoplayer.rs:114-119`、`:123-145`）；`on_host_event` 解析 `ExoPlayerEvent`（`lib.rs:276-295`；形状 `{generation, seq?, type, ...}` 见 `exoplayer.rs:207-215`、`:162-205`）。`dispatch`/`poll_events` 与 OHOS 同为 `BridgeAction` -> `{"events":[...]}`（`lib.rs:242-265`；投影 DTO 见 `crates/lumina-backend-android/src/bridge.rs:19-53`、`:289-296`）。

### 2.3 iOS C ABI（`crates/lumina-ios-bridge`）

- 导出：`#[unsafe(no_mangle)] extern "C"` 函数 `lumina_ios_bridge_version`（静态指针）、`lumina_ios_init`、`lumina_ios_capabilities`、`lumina_ios_snapshot`、`lumina_ios_dispatch`、`lumina_ios_poll_events`、`lumina_ios_poll_ops`、`lumina_ios_on_host_event`、`lumina_ios_shutdown`、`lumina_ios_free_string`（`crates/lumina-ios-bridge/src/lib.rs:268-422`；头文件 `crates/lumina-ios-bridge/include/lumina_ios_bridge.h`）。除版本号外均返回堆分配 UTF-8 JSON C 字符串，调用方必须用 `lumina_ios_free_string` 释放；错误以 `{"error":"<prefix>: <detail>"}` JSON 返回（`lib.rs:93-105`、`:141-156`），stable prefix 包括 `invalid_json:`/`invalid_action:`/`not_initialized:`/`already_initialized:`/`null_pointer:`/`internal:`（模块注释 `:7-12`）。
- 单例与初始化：`STATE`（`lib.rs:85`）；`InitOptions` 为 snake_case `config_dir`/`data_dir`，同时接受 camelCase 别名（`lib.rs:36-43`）；`init_inner`（`lib.rs:194-262`）仍调用 `set_var`（`lib.rs:227-233`）。与 OHOS/Android 不同，iOS 在已有单例时即使目录相同也返回 `already_initialized:`（`lib.rs:206-212`），而 `lumina_ios_shutdown` 用 `guard.take()` 释放单例，允许之后重新 init（`lib.rs:392-403`）。
- 能力导出：`init` 返回 `IosCapabilities`（`lib.rs:45-52`、`:185-192`），`lumina_ios_capabilities` 直接序列化 `IosBackend::capabilities()`（`lib.rs:289-294`；字段见 `crates/lumina-backend-ios/src/avplayer.rs:66-112`）。**关键缺口**：`IosBackend` 的 `PlaybackBackend` 实现只覆写 `hwdec_capabilities()`，未覆写 `capabilities()`（`crates/lumina-backend-ios/src/backend.rs:770-792`），因此控制器看到默认 `desktop_full`，与 `IosCapabilities` 中大量 `false` 字段不一致；且 `IosCapabilities` 尚未提供共享 `PlaybackCapabilities`/UI 快照投影。
- 操作与事件 wire：`lumina_ios_poll_ops` 调用 `backend.drain_ops()` 返回 `Vec<IosOp>` JSON 数组（`lib.rs:351-363`；形状 `{seq, generation, op, ...}` 见 `crates/lumina-backend-ios/src/avplayer.rs:216-221`、`:225-271`）；`lumina_ios_on_host_event` 解析 `IosEvent`（`lib.rs:365-390`；形状 `{generation, seq?, type, ...}` 见 `avplayer.rs:346-354`、`:288-344`）。`lumina_ios_dispatch`/`lumina_ios_poll_events` 同样返回 `{"events":[...]}`（`lib.rs:315-349`；投影见 `crates/lumina-backend-ios/src/bridge.rs:19-53`、`:289-296`）。

## 3. 与共享合同的具体 additive 映射缺口

以下均为可增量补齐项；不需要删除既有通道或重写宿主 UI。

1. **Generation/sequence 信封与校验逻辑重复**
   - 现状：三套后端各自维护 `next_seq`/`generation` 和 pending map（例如 OHOS `crates/lumina-backend-ohos/src/backend.rs:24-90` 的 `PendingOp`/`Inner`/`enqueue`，Android 与 iOS 后端对应文件同区域 `:24-90`），而 `HostBridge` 已提供统一规则（`0` 保留、回绕跳过 pending、完成历史 256 条、`HostEventStatus` 分类，`src/host.rs:198-395`）。三桥的 op JSON 已天然接近 `HostOp` 形状，事件 JSON 已接近 `HostEvent` 形状，但拒绝 stale/malformed/duplicate 事件时只返回空事件、没有暴露分类。
   - 增量建议：桥接内部用 `HostBridge<PlatformOp>` 替换/包裹手写序号状态（op/event payload 仍为平台 DTO），将 `HostEvent` 校验结果映射到现有 `on_*_event` 行为；如宿主需要诊断，可在响应中 additive 增加 `rejected`/`status` 字段（保留原 `{"events":[...]}` 形状）。
2. **错误码映射仍是字符串前缀，未对齐 `MobileError`**
   - 现状：OHOS 用 `napi_ohos::Error::from_reason("not_initialized: ...")`（`lib.rs:103-105`、`:146-148`），Android 抛 `RuntimeException` 字符串（`lib.rs:307-348`），iOS 返回 `{"error":"prefix: detail"}`（`lib.rs:93-105`）——与现有 `MobileError` 的 `code()`/`message()` 前缀风格接近，但没有稳定机器可读字段，panic 归为 `host:` 而不是 `internal`，`invalid_json`/`invalid_action`/`null_pointer` 也不在 `MobileError` 枚举表中。
   - 增量建议：保持既有字符串兼容，新增可选字段（例如 iOS/OHOS/Android 错误 JSON 增加 `errorCode`/`code`，或平台错误类型增加 code 属性），值采用 `MobileError::code()` 稳定标识（`not_initialized`、`already_initialized`、`invalid_input`、`unsupported_feature`、`backend`、`storage`、`io`、`internal`、`closed`）；桥接层输入/指针类错误归入 `InvalidInput`/`Internal` 并映射到对应 code；未来 `CoreError` 映射遵循 `src/host.rs:62-82` 表格。
3. **`AppPaths` 显式初始化尚未接入**
   - 现状：三桥都在 init 中 `set_var(ENV_CONFIG_DIR/ENV_DATA_DIR)`（OHOS `lib.rs:189-194`；Android `lib.rs:182-187`；iOS `lib.rs:227-233`），且 options 只有 `dataDir`/`configDir`，没有 cache/temp 目录。T3 已提供 `AppPaths`/`init_app_paths`（`crates/lumina-core/src/config.rs:66`、`:121`）。
   - 增量建议：Lantern/Skiff/Sextant 在各自 `init_inner` 改为 `lumina_core::init_app_paths(AppPaths::new(&config_dir, &data_dir, &cache_dir, &temp_dir))`，删除 `set_var`；沿袭 `mobile-adaptation-t3-spec.md` 的派生默认（如 `cache_dir = data_dir.join("cache")`、`temp_dir = cache_dir.join("tmp")` 或各平台沙箱 Caches 目录），后续再以可选字段扩展 `cacheDir`/`tempDir`；统一三桥的重复 init 语义（建议同目录幂等/异目录 `already_initialized`，并明确 shutdown 后是否允许重新 init——当前 iOS 允许、OHOS/Android 保留单例）。
4. **能力快照未对齐 `PlaybackCapabilities` / `UiCapabilitySnapshot`**
   - 现状：三桥只导出平台自己的旧形状（`AvPlayerCapabilities`、`ExoPlayerCapabilities`、`IosCapabilities`），没有 39 个 `BackendFeature` snake_case 数组、`revision`、unknown-feature 保留或统一 volume/speed/hwdec 边界；OHOS 后端虽已实现 `shared_playback_capabilities()`（`avplayer.rs:102-143`），桥接未导出它；Android/iOS 后端未覆写 `PlaybackBackend::capabilities()`（见第 2 节），控制器实际按 `desktop_full` 运行，必须由 Skiff/Sextant 补上投影并保证声明与真实能力一致。
   - 增量建议：在 `init`/`health`/`capabilities` 响应中 additive 增加可选 `playbackCapabilities`（共享 `PlaybackCapabilities` JSON：`features` snake_case 数组、`hwdec.modes`、`volume_min`/`volume_max`、`speed_range`、`revision`）以及可选 `uiCapabilities`（按本 crate `UiCapabilitySnapshot::from_parts` 可解析的字段形状，未知 feature 不报错、边界经 `sanitized()` 夹紧）；保留全部旧字段以兼容现有壳。宿主可把未知 feature 原样透传，由 `UiCapabilitySnapshot` 保留 `unknown_features` 并通过 `declares_feature`/`supports_feature_str` 查询。
5. **Poll ops/events 语义与路由未统一说明/复用**
   - 现状：三桥均有“控制器事件轮询”（`poll_events`，返回 `BridgeEventsResponse`）与“宿主操作轮询”（`poll_av_commands`/`poll_host_commands`/`poll_ops`，直接返回 `backend.drain_ops()` 数组），以及 `dispatch` 返回事件、`on_*_event` 接收宿主回调（OHOS `lib.rs:282-351`；Android `lib.rs:242-295`；iOS `lib.rs:315-390`）。这已经覆盖 `HostSession::poll_ops`/`on_host_event` 的功能面，但事件轮询与宿主操作轮询仍是两套概念；`HostSession::poll_ops` 在非 Running/Closed 时返回空数组，而桥接在未初始化时返回 `not_initialized:` 错误。
   - 增量建议：保持现有函数名和 JSON 顶层形状；在桥接内用 `HostSession`/`HostBridge` 统一操作队列与生命周期（`poll_*commands/ops` 对应 `HostOp` 数组，`on_*_event` 对应经过 `HostEventStatus` 校验的 `HostEvent`），并在平台文档明确 `poll_events`（controller 事件投影）与 `poll_*ops`（宿主待执行操作）的区别；新增 `closed`/`not_initialized` 行为测试锁定兼容约定。

## 4. 建议迁移步骤（各平台 owner 执行）

1. **Keel 侧合同冻结/扩展（已完成于本 PR 的基础）**：共享 `HostBridge`/`HostSession`/`MobileError`/`UiCapabilitySnapshot` 及单测；后续若需 serde 包装 DTO，由 FFI crate 包装或走 Helm -> Compass 评审，不在 `lumina-core` 引入移动依赖。
2. **各平台后端对齐（Skiff/Sextant 优先）**：为 `ExoPlayerBackend`/`IosBackend` 实现 `PlaybackBackend::capabilities()`，从平台 `*Capabilities` 投影 `PlaybackCapabilities`（`features` 仅声明已验证能力，`volume_max=100`、`hwdec.modes` 与真实一致，`revision=0`）；保留 `hwdec_capabilities()` 兼容；为投影 add 合同测试。
3. **桥接初始化错误/路径（三个 owner 并行）**：`init_inner` 改调 `init_app_paths` 并移除 `set_var`（兼容已有 `LUMINA_*` 环境变量输入则保留为回退）；统一同目录幂等、异目录 code=`already_initialized`；JSON 错误响应 additive 增加 `errorCode`（或平台 exception code）并保留原字符串。
4. **能力 JSON additive 扩展**：`capabilities`/`init`/`health` 保留旧平台对象，新增共享 `playbackCapabilities`（和可选 `uiCapabilities`）字段；`UiCapabilitySnapshot::from_parts` 作为宿主/桥接解析参考；补 wire contract 测试（旧字段不变、新字段可解析、未知 feature 忽略、无效边界夹紧）。
5. **序号/生成与 poll 路径对齐**：在后端或桥接内部将手写 `Inner` 序号/pending 逻辑替换为 `HostBridge`（或复用相同规则并新增 `HostEventStatus` 级拒绝分类字段）；保持 `poll_*ops` 数组与 `on_*_event` JSON 兼容；补 stale generation、duplicate seq、unknown seq、closed/shutdown 场景测试。
6. **平台运行验证**：Android/iOS/OHOS 真机或模拟器构建与宿主调用测试由各平台 owner 在具备工具链环境补齐；Linux 主机仅可跑 Rust 单测/静态检查。

## 5. 所有权与未验证项

- 本说明与 `ui_capabilities` 合同由 Keel 负责设计；**本 PR 不改动** `crates/lumina-ohos-bridge`、`crates/lumina-android-bridge`、`crates/lumina-ios-bridge`、三个后端 crate、`lumina-core`、根 manifest 或 CI。实际实现由 Lantern/Skiff/Sextant 在其所有权路径内完成并各自提交 PR。
- 未验证（当前为 Linux 主机、无移动设备/模拟器/NDK/Xcode/HarmonyOS CLT）：
  - OHOS ArkTS NAPI 的实际导出函数名（camelCase 映射由 `napi-ohos` 宏/运行时决定）、主线程调用约束与 ArkTS 侧 JSON 消费行为；
  - Android JNI 符号名、Kotlin 协程线程上的 JNI attach/异常传播及 `RuntimeException` 捕获行为；
  - iOS C ABI 头文件/Swift 导入、堆字符串释放约定与主线程调用行为；
  - 三平台真实沙箱目录、SQLite 打开/回落、`init_app_paths` 在真实运行时的行为；
  - 各平台真实能力矩阵（`speed_range`、`supports_fd`、`hwdec_modes` 等）是否与设备行为一致，以及真机二进制/构建集成。
