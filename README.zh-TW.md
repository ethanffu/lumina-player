# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | 繁體中文 | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player（`lumina-player`，應用程式 ID `io.github.ethanffu.LuminaPlayer`）是一款使用
**Rust**、**GPUI 0.3** 和 **libmpv** 打造的高速原生跨平台媒體播放器。

## 平台狀態

- **Linux** — 已就緒的桌面目標（MVP；Wayland + X11）：硬體解碼、MPRIS2 桌面整合、系統匣、通知以及全部四種套件格式（[封裝文件](docs/PACKAGING.md)）。
- **Windows** — 進行中：CI 已執行工作區編譯檢查；平台模組與橋接層接線正在推進，封裝與裝置驗證仍待完成（[docs/WINDOWS.md](docs/WINDOWS.md)）。
- **macOS** — 進行中：CI 已執行工作區編譯檢查與軟體渲染器無頭測試；平台模組與橋接層接線正在推進，裝置驗證、封裝與簽章仍在規劃中（[docs/MACOS.md](docs/MACOS.md)）。
- **HarmonyOS NEXT** — 進行中：ArkUI Stage 殼層、AVPlayer／橋接 crate 以及 CI 中的 OHOS 編譯檢查；HAP 封裝暫緩（[ohos/README.md](ohos/README.md)）。

## 功能亮點

- **視訊與播放**：GPU EGL/OpenGL 渲染管線與軟體回退，可在 VA-API、NVDEC、Vulkan Video 與軟體解碼之間即時切換，進度條懸停縮圖、HDR 色調對應、GLSL 著色器、逐格步進、截圖以及片段/GIF/WebP 匯出。
- **字幕與學習工具**：外部字幕自動探索、內嵌字幕擷取、雙字幕、即時樣式調整、延遲寫回、可搜尋字幕文字、單句循環、線上字幕搜尋與本地彈幕。
- **發燒級音訊引擎**：保持音高的變速播放、10 段 ISO 等化器、ReplayGain／響度正規化、無縫播放、交叉淡入淡出、輸出裝置切換、CUE 分軌表、同步 LRC 歌詞與即時音訊視覺化。
- **媒體庫與桌面**：以 SQLite 為基礎的媒體庫，支援資料夾監視、標籤、收藏、歷史記錄、續播、書籤與播放設定檔；MPRIS2、系統匣、通知、單一執行個體 IPC、迷你播放器、命令面板以及 English / 简体中文介面。

完整功能參考請參閱 [docs/FEATURES.md](docs/FEATURES.md)，快速鍵與 CLI 參數請參閱 [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md)，`config.toml` 與資料目錄請參閱 [docs/CONFIGURATION.md](docs/CONFIGURATION.md)。

## 建置與執行（Linux）

需要 Rust 1.100+（MSRV 1.100；edition 2024）、`cargo`，以及 GPUI、libmpv 與桌面整合所需的 Linux 系統函式庫（Arch/Debian/Fedora 完整套件清單見 [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)）。

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # 或：cargo run --release --locked -- [MEDIA...]
```

執行 `lumina-player --help` 查看 CLI 選項，使用 `LUMINA_RENDERER=sw` 或 `--software-render` 強制啟用軟體渲染器，使用 `cargo test --workspace --locked` 執行測試。封裝、驗證與平台設定請參閱 [docs/PACKAGING.md](docs/PACKAGING.md)、[docs/TESTING.md](docs/TESTING.md) 及各平台文件。

## 文件

| 文件 | 內容 |
| :--- | :--- |
| [架構](docs/ARCHITECTURE.md) | 工作區配置、分層邊界、視訊管線、平台契約、路線圖 |
| [功能](docs/FEATURES.md) | 完整功能參考、音訊引擎、字幕工具、媒體庫、設定 |
| [設定](docs/CONFIGURATION.md) | `config.toml` 參考與資料目錄 |
| [快速鍵與 CLI](docs/KEYBINDINGS.md) | 全部快速鍵、CLI 選項與環境變數 |
| [測試](docs/TESTING.md) | 自動化測試與 Linux Wayland 手動驗證清單 |
| [所有權](docs/OWNERSHIP.md) | 路徑所有權與跨平台介面契約 |
| [封裝](docs/PACKAGING.md) | Linux 套件格式、產物驗證、glibc/CI 說明、授權合規 |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | 平台狀態、契約與計畫 |
| [貢獻](CONTRIBUTING.md) · [更新日誌](CHANGELOG.md) · [安全性](SECURITY.md) | 貢獻流程、版本歷史與安全漏洞回報 |

## 貢獻與授權

歡迎貢獻、回報問題與提出功能請求。參與前請閱讀 [CONTRIBUTING.md](CONTRIBUTING.md) 和
[SECURITY.md](SECURITY.md)。

Apache License 2.0 — 參見 [LICENSE](LICENSE) 和 [NOTICE](NOTICE)。Lumina Player 動態連結
LGPL-2.1-or-later `libmpv.so.2`；詳情見[授權合規](docs/PACKAGING.md#license-compliance)。
