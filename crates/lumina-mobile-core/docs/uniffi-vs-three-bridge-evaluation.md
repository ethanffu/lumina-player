# 移动 FFI 方案评估：UniFFI 单生成器 vs 现有三桥（OHOS NAPI / Android JNI / iOS C ABI）

- 状态：Keel 提出的 T4 方案评估（Item 111 / W2），仅作决策参考，不引入 UniFFI 依赖、不改动任何桥接/后端/manifest。
- 背景：当前 `main` 已有三套独立桥——OHOS `lumina-ohos-bridge`（`napi-ohos` JSON 导出）、Android `lumina-android-bridge`（JNI 静态符号 JSON 导出）、iOS `lumina-ios-bridge`（`extern "C"` JSON 导出），以及 Keel 的共享纯数据合同 `crates/lumina-mobile-core`（`HostBridge`/`HostSession`/`MobileError`/`ui_capabilities`）。`docs/OWNERSHIP.md:144-147` 与 `docs/PARITY.md:276-277` 曾把 UniFFI 作为 Swift/Kotlin 单源生成的候选项，同时明确 HarmonyOS 继续走 `napi-ohos`。本评估判断是否应现在切换到 UniFFI 单生成器。

## 1. 对比维度

| 维度 | UniFFI 单生成器（Kotlin/Swift 由同一 Rust 接口生成） | 继续现有三桥（JSON over NAPI/JNI/C ABI） |
| --- | --- | --- |
| 类型安全 | 强：Rust 接口/record/enum/error 由脚手架生成 Kotlin/Swift 类型，编译期检查字段与错误类型；但需要维护 UniFFI 注解/UDL 与生成物同步，跨语言枚举/可选值仍有映射边界。 | 弱：当前三桥在边界传 JSON 字符串（`String`/`jstring`/`const char*`），解析错误在运行时暴露；已通过共享 Rust 纯数据类型与测试减少 schema 漂移，但壳侧仍无生成类型。 |
| 构建/工具链 | 高改动：新增 `uniffi` 依赖、proc-macro/UDL、`uniffi-bindgen` 生成步骤、Kotlin/Swift 生成产物纳入 Gradle/Xcode 构建，需固定版本并处理 Rust 1.100/MSRV 与 CI 工具链；OHOS NAPI 仍需独立实现，不能靠 UniFFI 覆盖 HarmonyOS。 | 低：现有依赖最少（`napi-ohos`/`napi-derive-ohos`、`jni`、`serde`/`serde_json`），构建已接入各平台和 CI（如 `android-check`、`ios-simulator`、`ohos.yml`）；新增合同只需要改 Rust 纯数据与 JSON 字段。 |
| Kotlin JNA/运行时/体积 | 需评估 Kotlin 绑定生成的运行时依赖（常见为 JNA/生成支持库，具体以所选 UniFFI 版本与绑定模式为准）及其打包、ProGuard/R8、方法数、加载本地库和最低 Android API 影响；当前仓库无 UniFFI/Kotlin 生成链验证。 | 无 JNA/额外 Kotlin 生成运行时；Kotlin 侧只调用固定 JNI 静态符号和解析 JSON（如 `crates/lumina-android-bridge/src/lib.rs:351-474`），现有壳已有 JSON 编解码栈。 |
| 异步/事件流 | UniFFI 支持 async 接口与回调/监听器，但需要 Rust 异步运行时与 Kotlin 协程/Swift async 的桥接策略，且回调对象生命周期、取消与线程归属需设计；当前共享 `HostBridge`/`HostSession` 是同步主机轮询模型（ops 队列 + 回调事件），异步生成能力未必直接匹配。 | 现有模型已是显式同步轮询：`dispatch`/`poll_events`/`poll_*commands`/`on_*_event` 返回 JSON（见 `t4-ffi-bridge-alignment.md`），与 `HostBridge`/`HostSession` 的 host-driven 语义一致；事件流通过轮询和活动事件回调即可工作，无需运行时桥接。 |
| Swift 打包 | 生成 Swift 源与模块映射，可编入 XCFramework/SPM，但需维护生成脚本、头文件/模块名、Swift 并发 `Sendable` 与 Xcode 构建集成，且生成器版本与 Swift 工具链需锁定。 | 现有 C 头文件 + 静态库/C ABI JSON（`crates/lumina-ios-bridge/include/lumina_ios_bridge.h`、`src/lib.rs:268-422`），打包路径已在 `ios/` 与 CI 存在；Swift 侧手写轻量 JSON 解码，改动直接。 |
| 二进制大小 | 生成脚手架、错误/序列化支持与（Kotlin 场景）运行时依赖可能增加体积；增量大小依 UniFFI 版本、是否启用 async/外部类型、LTO/strip 配置而异，本仓库未实测。 | 当前桥主要增加 `serde_json` 与薄桥代码；后端/共享 crate 本身已存在，增量较小，无生成运行时。 |
| 维护成本 | 一旦稳定可减少 Kotlin/Swift 两套手写绑定和部分错误映射重复；但需要双份生成物、版本升级、生成器 bug/回归与三平台（含 OHOS 独立）不同步问题，且共享合同仍在演进（T2 能力、T3 路径、T4 host/session 尚未冻结）。 | 三个桥的 wire 投影/错误前缀/生命周期逻辑确有重复（T4 对齐说明列出 generation/sequence、错误码、AppPaths、能力快照等缺口），但可通过把共享逻辑沉淀到 `lumina-mobile-core` 并以薄 JSON 适配层复用降低重复；每个平台改动独立、可测试、无需生成器锁定。 |
| 迁移风险 | 高：需替换三桥（OHOS 至少保留 NAPI，形成双轨）、重做 Kotlin/Swift 公开 API 与打包、同步 CI/发布脚本，迁移期需保持旧 JSON 接口兼容；在 FFI 表面尚未稳定时引入生成器会放大返工。 | 低：可在现有导出名和 JSON 形状上纯增量补字段/内部复用 `HostBridge`/`HostSession`/`MobileError`/`UiCapabilitySnapshot`，逐步对齐并保留壳兼容性；风险主要是平台运行行为尚未真机验证。 |

## 2. 推荐

**当前阶段继续保留三套薄平台桥，复用 `lumina-mobile-core` 的共享纯数据合同，不立即切换 UniFFI。**

理由：

1. **接口面仍在演进**：能力合同（T2）、`AppPaths`/`PlatformCapabilities`（T3）、host/session 与 UI 能力辅助（T4）刚落地或仍在各平台桥对齐中；先冻结纯数据合同、补齐三桥增量字段与测试，比此时引入生成器更可控。
2. **OHOS 无法被“单一生成器”统一**：HarmonyOS 继续使用 `napi-ohos`（`docs/PARITY.md:276`、`docs/OWNERSHIP.md:146`），UniFFI 即使覆盖 Android/iOS 也仍需维护 OHOS 桥，不能真正消除多桥维护，只会增加第二套生成产物流水线。
3. **Kotlin 运行时/体积约束尚未验证**：UniFFI 的 Kotlin 绑定方式（含 JNA/支持库）对 APK 体积、启动、ProGuard/R8、最低 API 与多 ABI 的影响未在本仓库实测；现有 JNI + JSON 路径无此新增依赖。
4. **共享合同已能降低重复**：`HostBridge`/`HostSession`/`MobileError`/`UiCapabilitySnapshot` 以及 `t4-ffi-bridge-alignment.md` 中的统一错误码、信封与能力解析建议，能让三桥保持薄适配层，而不牺牲各平台独立演进与兼容性。

**重新评估 UniFFI 的触发条件（后续 T5/T6 可选）**：

- 能力、命令、事件、错误和会话生命周期接口已稳定并经过三平台真机/模拟器验证，且不再频繁增改字段；
- 已验证目标 Android `minSdk`/ABI/打包方案下 Kotlin 绑定运行时的体积、启动、R8/ProGuard 与线程约束可接受；
- Swift 生成产物与既有 XCFramework/SPM 打包及 Swift Concurrency 兼容性经测量可接受；
- 异步/事件流要么保持同步 host-poll 模型无需生成 async 桥，要么明确完成与 Kotlin 协程/Swift async 的桥接设计；
- 接受 OHOS 继续独立桥（或明确解决 HarmonyOS 侧的统一方案）且迁移成本、双轨期兼容方案获批。

## 3. 明确未验证项

- **UniFFI 版本与工具链**：未在本仓库选定/验证 UniFFI 版本及其对 Rust 1.100 edition 2024、proc-macro/UDL、`uniffi-bindgen` 的兼容性；未验证生成步骤在现有 Linux/Android/iOS CI 的可重复性。
- **Kotlin 绑定运行时**：未实测 Kotlin 生成绑定的依赖形态（JNA/支持库与否）、APK 体积增量、方法数、ProGuard/R8 规则、多 ABI 打包、加载行为与最低 Android API 影响。
- **Swift 打包与并发**：未实测生成 Swift 绑定与现有 `ios/` Xcode/XCFramework 打包、模块映射、`Sendable`/MainActor/async 集成及二进制增量。
- **异步/事件流**：未验证 UniFFI async/callback 与现有同步 host-poll 模型、Kotlin 协程调度、Swift actor 的适配成本与取消/生命周期语义。
- **二进制大小**：未在 release LTO/strip 配置下对比三桥 JSON 方案与 UniFFI 方案在 Android/iOS（及各 ABI）上的实际体积增量。
- **现有三桥运行时**：当前 Linux 主机未运行 Android JNI、iOS C ABI、OHOS NAPI 真机/模拟器；三桥现有构建仅由各自 CI/静态检查覆盖（如 `android-check`、`ios-simulator`、OHOS `cargo check`/HAP 构建），运行时行为、线程模型、沙箱目录与 JSON 编解码性能均属未验证。
