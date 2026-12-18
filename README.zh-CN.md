# Lumina Player

[English](README.md) | 简体中文 | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player（`lumina-player`，应用 ID `io.github.ethanffu.LuminaPlayer`）是一款使用 **Rust**、
**GPUI 0.3** 和 **libmpv** 构建的快速原生跨平台媒体播放器。

## 平台状态

- **Linux** — 已就绪的桌面目标（MVP；Wayland + X11）：硬件解码、MPRIS2 桌面集成、系统托盘、通知以及全部四种软件包格式（[打包文档](docs/PACKAGING.md)）。
- **Windows** — 进行中：CI 已运行工作区编译检查；平台模块与桥接层接线正在推进，打包和设备验证仍待完成（[docs/WINDOWS.md](docs/WINDOWS.md)）。
- **macOS** — 进行中：CI 已运行工作区编译检查和软件渲染器无头测试；平台模块与桥接层接线正在推进，设备验证、打包和签名仍在规划中（[docs/MACOS.md](docs/MACOS.md)）。
- **HarmonyOS NEXT** — 进行中：ArkUI Stage 壳层、AVPlayer/桥接 crate 以及 CI 中的 OHOS 编译检查；HAP 打包暂缓（[ohos/README.md](ohos/README.md)）。

## 功能亮点

- **视频与播放**：GPU EGL/OpenGL 渲染管线与软件回退，可在 VA-API、NVDEC、Vulkan Video 和软件解码之间实时切换，进度条悬停缩略图、HDR 色调映射、GLSL 着色器、逐帧步进、截图以及片段/GIF/WebP 导出。
- **字幕与学习工具**：外部字幕自动发现、内嵌字幕提取、双字幕、实时样式调整、延迟写回、可搜索字幕文本、单句循环、在线字幕搜索和本地弹幕。
- **发烧级音频引擎**：保持音高的变速播放、10 段 ISO 均衡器、ReplayGain/响度归一化、无缝播放、交叉淡化、输出设备切换、CUE 分轨表、同步 LRC 歌词和实时音频可视化。
- **媒体库与桌面**：基于 SQLite 的媒体库，支持文件夹监视、标签、收藏、历史记录、续播、书签和播放配置；MPRIS2、托盘、通知、单实例 IPC、迷你播放器、命令面板以及 English / 简体中文界面。

完整功能参考请参阅 [docs/FEATURES.md](docs/FEATURES.md)，快捷键与 CLI 参数请参阅 [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md)，`config.toml` 与数据目录请参阅 [docs/CONFIGURATION.md](docs/CONFIGURATION.md)。

## 构建与运行（Linux）

需要 Rust 1.100+（MSRV 1.100；edition 2024）、`cargo`，以及 GPUI、libmpv 和桌面集成所需的 Linux 系统库（Arch/Debian/Fedora 完整软件包列表见 [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)）。

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # 或：cargo run --release --locked -- [MEDIA...]
```

运行 `lumina-player --help` 查看 CLI 选项，使用 `LUMINA_RENDERER=sw` 或 `--software-render` 强制启用软件渲染器，使用 `cargo test --workspace --locked` 运行测试。打包、验证和平台设置请参阅 [docs/PACKAGING.md](docs/PACKAGING.md)、[docs/TESTING.md](docs/TESTING.md) 及各平台文档。

## 文档

| 文档 | 内容 |
| :--- | :--- |
| [架构](docs/ARCHITECTURE.md) | 工作区布局、分层边界、视频管线、平台契约、路线图 |
| [功能](docs/FEATURES.md) | 完整功能参考、音频引擎、字幕工具、媒体库、设置 |
| [配置](docs/CONFIGURATION.md) | `config.toml` 参考和数据目录 |
| [快捷键与 CLI](docs/KEYBINDINGS.md) | 全部快捷键、CLI 选项和环境变量 |
| [测试](docs/TESTING.md) | 自动化测试和 Linux Wayland 手动验证清单 |
| [所有权](docs/OWNERSHIP.md) | 路径所有权和跨平台接口契约 |
| [打包](docs/PACKAGING.md) | Linux 软件包格式、产物校验、glibc/CI 说明、许可证合规 |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | 平台状态、契约和计划 |
| [贡献](CONTRIBUTING.md) · [更新日志](CHANGELOG.md) · [安全](SECURITY.md) | 贡献流程、版本历史和安全漏洞报告 |

## 贡献与许可证

欢迎贡献、报告问题和提出功能请求。参与前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 和
[SECURITY.md](SECURITY.md)。

Apache License 2.0 — 参见 [LICENSE](LICENSE) 和 [NOTICE](NOTICE)。Lumina Player 动态链接
LGPL-2.1-or-later `libmpv.so.2`；详情见[许可证合规](docs/PACKAGING.md#license-compliance)。
