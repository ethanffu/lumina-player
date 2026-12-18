# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | 日本語 | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player（`lumina-player`、アプリ ID `io.github.ethanffu.LuminaPlayer`）は、**Rust**、**GPUI 0.3**、
**libmpv** で構築された高速でネイティブなクロスプラットフォームメディアプレーヤーです。

## プラットフォームの状況

- **Linux** — デスクトップ向けの完成ターゲット（MVP；Wayland + X11）：ハードウェアデコード、MPRIS2 デスクトップ統合、システムトレイ、通知、4 種類のパッケージ形式（[パッケージング](docs/PACKAGING.md)）。
- **Windows** — 進行中：ワークスペースのコンパイルチェックは CI で実行済み。プラットフォームモジュールとブリッジ配線は進行中で、パッケージングと実機検証は未完了です（[docs/WINDOWS.md](docs/WINDOWS.md)）。
- **macOS** — 進行中：ワークスペースのコンパイルチェックとソフトウェアレンダラーのヘッドレステストは CI で実行済み。プラットフォームモジュールとブリッジ配線は進行中で、実機検証、パッケージング、署名は計画段階です（[docs/MACOS.md](docs/MACOS.md)）。
- **HarmonyOS NEXT** — 進行中：ArkUI Stage シェルと AVPlayer／ブリッジクレート、CI での OHOS コンパイルチェックを実施。HAP パッケージングは延期されています（[ohos/README.md](ohos/README.md)）。

## ハイライト

- **ビデオと再生**：GPU EGL/OpenGL パイプラインとソフトウェアフォールバック、VA-API・NVDEC・Vulkan Video・ソフトウェアデコード間のライブ切替、シークバーホバー時のサムネイル、HDR トーンマッピング、GLSL シェーダー、コマ送り、スクリーンショット、クリップ／GIF／WebP 書き出し。
- **字幕と学習ツール**：外部字幕の自動検出、埋め込み字幕の抽出、デュアル字幕、ライブスタイル調整、ディレイの書き戻し、検索可能なトランスクリプト、文単位リピート、オンライン字幕検索、ローカル弾幕。
- **高音質オーディオ**：ピッチを保持した再生速度調整、10 バンド ISO イコライザー、ReplayGain／ラウドネス正規化、ギャップレス再生、クロスフェード、出力デバイス切替、CUE シート、同期 LRC 歌詞、ライブビジュアライザー。
- **ライブラリとデスクトップ**：フォルダー監視、タグ、お気に入り、履歴、レジューム、ブックマーク、再生プロファイルを備えた SQLite ライブラリ。MPRIS2、トレイ、通知、単一インスタンス IPC、ミニプレーヤー、コマンドパレット、English／简体中文 UI。

完全な機能一覧は [docs/FEATURES.md](docs/FEATURES.md)、ショートカットと CLI フラグは [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md)、`config.toml` とデータディレクトリは [docs/CONFIGURATION.md](docs/CONFIGURATION.md) を参照してください。

## ビルドと実行（Linux）

Rust 1.100+（MSRV 1.100；edition 2024）、`cargo`、および GPUI・libmpv・デスクトップ統合に必要な Linux システムライブラリが必要です（Arch／Debian／Fedora の完全なパッケージ一覧は [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)）。

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # または: cargo run --release --locked -- [MEDIA...]
```

CLI オプションは `lumina-player --help`、ソフトウェアレンダラーの強制は `LUMINA_RENDERER=sw` または `--software-render`、テスト実行は `cargo test --workspace --locked` を使用します。パッケージング、検証、プラットフォーム別の設定は [docs/PACKAGING.md](docs/PACKAGING.md)、[docs/TESTING.md](docs/TESTING.md) および各プラットフォームのドキュメントを参照してください。

## ドキュメント

| ドキュメント | 内容 |
| :--- | :--- |
| [アーキテクチャ](docs/ARCHITECTURE.md) | ワークスペース構成、レイヤー境界、ビデオパイプライン、プラットフォーム契約、ロードマップ |
| [機能](docs/FEATURES.md) | 完全な機能リファレンス、オーディオエンジン、字幕ツール、ライブラリ、設定 |
| [設定](docs/CONFIGURATION.md) | `config.toml` リファレンスとデータディレクトリ |
| [キーバインドと CLI](docs/KEYBINDINGS.md) | 全ショートカット、CLI オプション、環境変数 |
| [テスト](docs/TESTING.md) | 自動テストと Linux Wayland の手動検証チェックリスト |
| [オーナーシップ](docs/OWNERSHIP.md) | パス所有権とクロスプラットフォームインターフェース契約 |
| [パッケージング](docs/PACKAGING.md) | Linux パッケージ形式、成果物検証、glibc／CI の注意点、ライセンス遵守 |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | プラットフォームの状況、契約、計画 |
| [コントリビュート](CONTRIBUTING.md) · [変更履歴](CHANGELOG.md) · [セキュリティ](SECURITY.md) | コントリビュート手順、リリース履歴、脆弱性報告 |

## コントリビュートとライセンス

コントリビュート、バグ報告、機能要望を歓迎します。参加する前に
[CONTRIBUTING.md](CONTRIBUTING.md) と [SECURITY.md](SECURITY.md) をお読みください。

Apache License 2.0 — [LICENSE](LICENSE) と [NOTICE](NOTICE) を参照してください。Lumina Player は
LGPL-2.1-or-later の `libmpv.so.2` を動的にリンクします。詳細は[ライセンス遵守](docs/PACKAGING.md#license-compliance)を参照してください。
