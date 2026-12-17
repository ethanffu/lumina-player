# Lumina Player

[English](README.md) | 简体中文 | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

一款使用 **Rust**、**GPUI 0.3** 和 **libmpv** 构建的快速、原生跨平台媒体播放器。

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player 提供完整的 Linux MVP（Wayland + X11），具备硬件解码、现代化的 IINA 风格界面、
MPRIS2 桌面集成以及全部四种 Linux 软件包格式；同时其架构从一开始就采用分层设计，可扩展至
Windows、macOS 和 HarmonyOS NEXT。

- **应用名称 / 可执行文件**：`Lumina Player` / `lumina-player`
- **应用 ID**：`io.github.ethanffu.LuminaPlayer`
- **许可证**：Apache-2.0（动态链接 LGPL-2.1 `libmpv.so.2`，确保许可证合规）

## 功能亮点

- **GPU 视频管线与硬件解码**：无头 EGL + OpenGL FBO 渲染，异步双缓冲 PBO 回读，软件回退，
  并可在 `auto-safe`、VA-API、NVDEC、Vulkan Video 和纯软件模式之间实时切换。
- **字幕高级工具**：自动发现外部字幕、提取内嵌字幕文本、CJK 代码页检测、GPU ASS/SSA 渲染、
  双字幕、实时样式调整与单句循环、字幕文本搜索、在线字幕搜索、编码覆盖、
  带提取缓存保护的 `.srt`/`.vtt`/`.ass`/`.ssa` 延迟写回，以及本地弹幕叠加。
- **发烧级音频引擎**：保持音高的变速播放、带预设的 10 段 ISO 均衡器、自定义均衡器预设、
  ReplayGain 响度、无缝播放、交叉淡化、声道混合、响度归一化、输出设备切换、CUE 分轨表播放、
  同步 LRC 歌词（本地与在线）以及实时音频可视化。
- **媒体库与工作流**：基于 SQLite 的媒体库，支持文件夹监视、海报网格、标签、已看状态、
  收藏、全局搜索、已保存的播放列表、历史记录、续播、书签和播放配置。
- **播放与视频控制**：进度条悬停缩略图、章节与 A-B 循环、智能跳过片头/片尾、视频
  裁剪/缩放/平移/旋转/翻转、去隔行、HDR 色调映射、带预设的 GLSL 着色器栈、逐帧步进、
  截图、片段/GIF/WebP 导出以及缩略图拼板。
- **桌面集成**：MPRIS2 控制、空闲抑制、单实例 IPC、xdg portal 对话框、系统托盘、
  桌面通知、X11 始终置顶、睡眠定时器和播放后操作。
- **现代化界面**：深色 IINA 风格 HUD、迷你播放器、命令面板、设置面板、
  English / 简体中文 本地化、主题、强调色以及触控板/鼠标手势。

完整功能参考请参阅 [docs/FEATURES.md](docs/FEATURES.md)。

## 文档

| 文档 | 内容 |
| :--- | :--- |
| [功能](docs/FEATURES.md) | 完整功能详情、发烧级音频引擎、字幕学习工具、播放配置、媒体库监视 |
| [快捷键与 CLI](docs/KEYBINDINGS.md) | 完整快捷键表、CLI 参考和环境变量 |
| [配置](docs/CONFIGURATION.md) | 完整 `config.toml` 参考和数据目录 |
| [架构](docs/ARCHITECTURE.md) | 工作区布局、分层边界、视频管线、Linux 桌面集成、路线图 |
| [打包](docs/PACKAGING.md) | 四种 Linux 软件包格式、产物校验、glibc/CI 说明、许可证合规 |
| [测试](docs/TESTING.md) | 自动化测试和 Linux Wayland 手动验证清单 |

## 仓库结构

```text
crates/
├── lumina-core/          # 纯 Rust 核心：状态、播放列表、存储、元数据、歌词、配置、媒体库
├── lumina-backend-mpv/   # libmpv 引擎、EGL/PBO 渲染器、软件回退、缩略图
├── lumina-platform/      # MPRIS2、空闲抑制、IPC、portal 对话框、托盘、监视器、EWMH
├── lumina-ui/            # GPUI 0.3 + gpui-component 播放器视图、HUD、模态框、设置
└── lumina-app/           # `lumina-player` 可执行文件、CLI、打包元数据
assets/                   # SVG 图标、.desktop 条目、AppStream 元信息
packaging/                # Arch PKGBUILD、AppImage 脚本、打包编排器、Docker 辅助工具
docs/                     # 详细的功能、快捷键、配置、架构、打包、测试文档
.github/workflows/        # CI 校验与跨发行版发布矩阵
```

有关分层边界、视频呈现管线与多平台路线图，请参阅 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 构建与运行（Linux）

环境要求：Rust 1.95+（已在 1.100 测试）、`cargo`，以及下列系统库。

系统要求（Arch 软件包名称）：`mpv`（提供 `libmpv.so.2`）、`vulkan-icd-loader`、`wayland`、
`libxcb`、`libxkbcommon`、`fontconfig`、`freetype2`、`expat`；构建工具 `rust`（1.95+，已在
1.100 测试）、`cargo`、`pkg-config`/`clang`（按 GPUI 依赖要求安装）。

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # 或 cargo run --release -- [MEDIA...]
```

Arch / Debian / Fedora 上的 Linux 前置依赖：

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+（构建；需要 libmpv2 / libmpv.so.2）
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora（构建）
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## 快速使用

```bash
# 打开文件或文件夹
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# 打开网络流
lumina-player "https://example.com/stream.m3u8"
```

常用控制：

| 按键 | 操作 |
| :--- | :--- |
| `Space` | 播放 / 暂停 |
| `Left` / `Right` | 后退 5 秒 / 前进 5 秒 |
| `Up` / `Down` | 音量 +5% / -5% |
| `F` | 切换全屏 |
| `V` / `Shift+V` | 切换主字幕 / 次字幕 |
| `A` | 切换音轨 |
| `L` | 切换侧边栏 |
| `Ctrl+O` / `Ctrl+U` | 打开文件 / 打开 URL |
| `Ctrl+,` | 打开设置 |
| `Ctrl+F` | 全局搜索 |
| `Ctrl+M` | 切换迷你播放器 |
| `Ctrl+I` | 媒体信息检查器 |
| `Ctrl+Shift+P` | 命令面板 |
| `I` | 诊断叠加层 |

所有快捷键、CLI 参数和自定义选项均记录在
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md)。

```bash
# 格式化、Lint 与测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## 贡献

欢迎贡献、报告问题和提出功能请求。参与前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md)
和 [SECURITY.md](SECURITY.md)。

## 许可证

Apache License 2.0 — 参见 [LICENSE](LICENSE) 和 [NOTICE](NOTICE)。
