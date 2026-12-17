# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | 繁體中文 | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

一款使用 **Rust**、**GPUI 0.3** 和 **libmpv** 打造的高速原生跨平台媒體播放器。

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player 提供完整的 Linux MVP（Wayland + X11），具備硬體解碼、現代化的 IINA 風格介面、
MPRIS2 桌面整合以及全部四種 Linux 套件格式；同時其架構從一開始就採用分層設計，可擴展至
Windows、macOS 和 HarmonyOS NEXT。

- **應用程式名稱 / 執行檔**：`Lumina Player` / `lumina-player`
- **應用程式 ID**：`io.github.ethanffu.LuminaPlayer`
- **授權**：Apache-2.0（動態連結 LGPL-2.1 `libmpv.so.2`，確保授權合規）

## 功能亮點

- **GPU 視訊管線與硬體解碼**：無頭 EGL + OpenGL FBO 渲染，非同步雙緩衝 PBO 讀回，軟體回退，
  並可在 `auto-safe`、VA-API、NVDEC、Vulkan Video 和純軟體模式之間即時切換。
- **字幕進階工具**：自動探索外部字幕、擷取內嵌字幕文字、CJK 字碼頁偵測、GPU ASS/SSA 渲染、
  雙字幕、即時樣式調整與單句循環、字幕文字搜尋、線上字幕搜尋、編碼覆寫、
  含擷取快取保護的 `.srt`/`.vtt`/`.ass`/`.ssa` 延遲寫回，以及本機彈幕疊加。
- **發燒級音訊引擎**：保持音調的變速播放、含預設的 10 段 ISO 等化器、自訂等化器預設、
  ReplayGain 響度、無縫播放、交叉淡入淡出、聲道混合、響度正規化、輸出裝置切換、CUE 分軌播放、
  同步 LRC 歌詞（本機與線上）以及即時音訊視覺化。
- **媒體庫與工作流程**：以 SQLite 為基礎的媒體庫，支援資料夾監看、海報網格、標籤、已觀看狀態、
  最愛、全域搜尋、已儲存的播放清單、歷史記錄、續播、書籤和播放設定檔。
- **播放與視訊控制**：進度列懸停縮圖、章節與 A-B 循環、智慧跳過片頭/片尾、視訊
  裁切/縮放/平移/旋轉/翻轉、去交錯、HDR 色調映射、含預設的 GLSL 著色器堆疊、逐格前進、
  截圖、片段/GIF/WebP 匯出以及縮圖拼貼。
- **桌面整合**：MPRIS2 控制、閒置抑制、單一執行個體 IPC、xdg portal 對話框、系統匣、
  桌面通知、X11 始終置頂、睡眠定時器和播放後動作。
- **現代化介面**：深色 IINA 風格 HUD、迷你播放器、命令面板、設定面板、
  English / 简体中文 在地化、主題、強調色以及觸控板/滑鼠手勢。

完整功能參考請參閱 [docs/FEATURES.md](docs/FEATURES.md)。

## 文件

| 文件 | 內容 |
| :--- | :--- |
| [功能](docs/FEATURES.md) | 完整功能詳情、發燒級音訊引擎、字幕學習工具、播放設定檔、媒體庫監看 |
| [快速鍵與 CLI](docs/KEYBINDINGS.md) | 完整快速鍵表、CLI 參考和環境變數 |
| [設定](docs/CONFIGURATION.md) | 完整 `config.toml` 參考和資料目錄 |
| [架構](docs/ARCHITECTURE.md) | 工作區配置、分層邊界、視訊管線、Linux 桌面整合、藍圖 |
| [封裝](docs/PACKAGING.md) | 四種 Linux 套件格式、產物驗證、glibc/CI 說明、授權合規 |
| [測試](docs/TESTING.md) | 自動化測試和 Linux Wayland 手動驗證清單 |

## 儲存庫結構

```text
crates/
├── lumina-core/          # 純 Rust 核心：狀態、播放清單、儲存、中繼資料、歌詞、設定、媒體庫
├── lumina-backend-mpv/   # libmpv 引擎、EGL/PBO 渲染器、軟體回退、縮圖
├── lumina-platform/      # MPRIS2、閒置抑制、IPC、portal 對話框、系統匣、監看器、EWMH
├── lumina-ui/            # GPUI 0.3 + gpui-component 播放器檢視、HUD、對話框、設定
└── lumina-app/           # `lumina-player` 執行檔、CLI、封裝中繼資料
assets/                   # SVG 圖示、.desktop 項目、AppStream 中繼資訊
packaging/                # Arch PKGBUILD、AppImage 腳本、封裝協調器、Docker 輔助工具
docs/                     # 詳細的功能、快速鍵、設定、架構、封裝、測試文件
.github/workflows/        # CI 驗證與跨發行版發布矩陣
```

有關分層邊界、視訊呈現管線與多平台藍圖，請參閱 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 建置與執行（Linux）

環境需求：Rust 1.95+（已在 1.100 測試）、`cargo`，以及下列系統程式庫。

系統需求（Arch 套件名稱）：`mpv`（提供 `libmpv.so.2`）、`vulkan-icd-loader`、`wayland`、
`libxcb`、`libxkbcommon`、`fontconfig`、`freetype2`、`expat`；建置工具 `rust`（1.95+，已在
1.100 測試）、`cargo`、`pkg-config`/`clang`（依 GPUI 相依套件需求安裝）。

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # 或 cargo run --release -- [MEDIA...]
```

Arch / Debian / Fedora 上的 Linux 前置套件相依：

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+（建置；需要 libmpv2 / libmpv.so.2）
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora（建置）
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## 快速使用

```bash
# 開啟檔案或資料夾
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# 開啟網路串流
lumina-player "https://example.com/stream.m3u8"
```

常用控制：

| 按鍵 | 動作 |
| :--- | :--- |
| `Space` | 播放 / 暫停 |
| `Left` / `Right` | 後退 5 秒 / 前進 5 秒 |
| `Up` / `Down` | 音量 +5% / -5% |
| `F` | 切換全螢幕 |
| `V` / `Shift+V` | 切換主字幕 / 次字幕 |
| `A` | 切換音軌 |
| `L` | 切換側邊欄 |
| `Ctrl+O` / `Ctrl+U` | 開啟檔案 / 開啟 URL |
| `Ctrl+,` | 開啟設定 |
| `Ctrl+F` | 全域搜尋 |
| `Ctrl+M` | 切換迷你播放器 |
| `Ctrl+I` | 媒體資訊檢查器 |
| `Ctrl+Shift+P` | 命令面板 |
| `I` | 診斷疊加層 |

所有快速鍵、CLI 參數和自訂選項均記錄在
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md)。

```bash
# 格式化、Lint 與測試
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## 貢獻

歡迎貢獻、回報問題和提出功能請求。參與前請閱讀 [CONTRIBUTING.md](CONTRIBUTING.md)
和 [SECURITY.md](SECURITY.md)。

## 授權

Apache License 2.0 — 參見 [LICENSE](LICENSE) 和 [NOTICE](NOTICE)。
