# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | 日本語 | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

**Rust**、**GPUI 0.3**、**libmpv** で構築された、高速でネイティブなクロスプラットフォームメディアプレーヤーです。

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player は、ハードウェアデコード、モダンな IINA スタイルのインターフェース、MPRIS2 による
デスクトップ統合、そして 4 種類すべての Linux パッケージ形式を備えた完全な Linux MVP
（Wayland + X11）を提供します。同時に、そのアーキテクチャは当初から Windows、macOS、
HarmonyOS NEXT を見据えて階層化されています。

- **アプリ名 / バイナリ**：`Lumina Player` / `lumina-player`
- **アプリ ID**：`io.github.ethanffu.LuminaPlayer`
- **ライセンス**：Apache-2.0（LGPL-2.1 の `libmpv.so.2` を動的リンクし、ライセンス遵守を確保）

## 機能ハイライト

- **GPU ビデオパイプラインとハードウェアデコード**：ヘッドレス EGL + OpenGL FBO レンダリング、
  非同期ダブルバッファ PBO リードバック、ソフトウェアフォールバック、および `auto-safe`、
  VA-API、NVDEC、Vulkan Video、ソフトウェア専用モード間のリアルタイム切替。
- **字幕の高度なツール**：外部字幕の自動検出、埋め込み字幕のテキスト抽出、CJK コードページ検出、
  GPU ASS/SSA レンダリング、二重字幕、リアルタイムのスタイル調整と 1 文リピート、字幕テキスト検索、
  オンライン字幕検索、エンコーディングの上書き、抽出キャッシュ保護付きの
  `.srt`/`.vtt`/`.ass`/`.ssa` 遅延書き戻し、ローカル弾幕オーバーレイ。
- **オーディオファン向けのオーディオエンジン**：ピッチを維持した速度変更、プリセット付きの
  10 バンド ISO イコライザー、カスタム EQ プリセット、ReplayGain ラウドネス、ギャップレス再生、
  クロスフェード、チャンネルミックス、ラウドネス正規化、出力デバイス切替、CUE シート再生、
  同期 LRC 歌詞（ローカルおよびオンライン）、リアルタイムオーディオビジュアライザー。
- **メディアライブラリとワークフロー**：SQLite ベースのライブラリ、フォルダ監視、ポスターグリッド、
  タグ、視聴済み状態、お気に入り、グローバル検索、保存済みプレイリスト、履歴、再生位置の再開、
  ブックマーク、再生プロファイル。
- **再生とビデオ操作**：シークバーホバーサムネイル、チャプターと A-B リピート、スマートな
  イントロ/アウトロスキップ、ビデオのトリミング/ズーム/パン/回転/反転、デインターレース、
  HDR トーンマッピング、プリセット付き GLSL シェーダースタック、フレームステップ、
  スクリーンショット、クリップ/GIF/WebP エクスポート、コンタクトシート。
- **デスクトップ統合**：MPRIS2 コントロール、アイドル抑制、単一インスタンス IPC、xdg portal
  ダイアログ、システムトレイ、デスクトップ通知、X11 の常に最前面、スリープタイマー、再生後の
  アクション。
- **モダンなインターフェース**：ダーク IINA スタイルの HUD、ミニプレーヤー、コマンドパレット、
  設定パネル、English / 简体中文 ローカライズ、テーマ、アクセントカラー、
  トラックパッド/マウスジェスチャー。

完全な機能リファレンスは [docs/FEATURES.md](docs/FEATURES.md) を参照してください。

## ドキュメント

| ドキュメント | 内容 |
| :--- | :--- |
| [機能](docs/FEATURES.md) | 機能の詳細、オーディオエンジン、字幕学習ツール、プロファイル、ライブラリ監視 |
| [キーバインドと CLI](docs/KEYBINDINGS.md) | 完全なキーバインド表、CLI リファレンス、環境変数 |
| [設定](docs/CONFIGURATION.md) | `config.toml` の完全リファレンスとデータディレクトリ |
| [アーキテクチャ](docs/ARCHITECTURE.md) | ワークスペース構成、レイヤー境界、ビデオパイプライン、Linux デスクトップ統合、ロードマップ |
| [パッケージング](docs/PACKAGING.md) | 4 種類の Linux パッケージ形式、成果物検証、glibc/CI に関する注記、ライセンス遵守 |
| [テスト](docs/TESTING.md) | 自動テストと Linux Wayland 手動検証チェックリスト |

## リポジトリ構成

```text
crates/
├── lumina-core/          # 純粋な Rust コア：状態、プレイリスト、ストレージ、メタデータ、歌詞、設定、ライブラリ
├── lumina-backend-mpv/   # libmpv エンジン、EGL/PBO レンダラー、ソフトウェアフォールバック、サムネイル
├── lumina-platform/      # MPRIS2、アイドル抑制、IPC、portal ダイアログ、トレイ、ウォッチャー、EWMH
├── lumina-ui/            # GPUI 0.3 + gpui-component のプレーヤービュー、HUD、モーダル、設定
└── lumina-app/           # `lumina-player` バイナリ、CLI、パッケージングメタデータ
assets/                   # SVG アイコン、.desktop エントリ、AppStream メタ情報
packaging/                # Arch PKGBUILD、AppImage スクリプト、パッケージングオーケストレーター、Docker ヘルパー
docs/                     # 機能、キーバインド、設定、アーキテクチャ、パッケージング、テストの詳細ドキュメント
.github/workflows/        # CI 検証とクロスディストリビューションリリースマトリクス
```

レイヤー境界、ビデオ表示パイプライン、マルチプラットフォームのロードマップについては
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) を参照してください。

## ビルドと実行（Linux）

必要条件：Rust 1.95+（1.100 でテスト済み）、`cargo`、および以下のシステムライブラリ。

システム要件（Arch パッケージ名）：`mpv`（`libmpv.so.2` 用）、`vulkan-icd-loader`、`wayland`、
`libxcb`、`libxkbcommon`、`fontconfig`、`freetype2`、`expat`。ビルドツール：`rust`（1.95+、1.100 で
テスト済み）、`cargo`、`pkg-config`/`clang`（GPUI の依存関係に応じて必要）。

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # または cargo run --release -- [MEDIA...]
```

Arch / Debian / Fedora での Linux 事前準備：

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+（ビルド；libmpv2 / libmpv.so.2 が必要）
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora（ビルド）
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## クイック使い方

```bash
# ファイルまたはフォルダーを開く
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# ネットワークストリームを開く
lumina-player "https://example.com/stream.m3u8"
```

主な操作：

| キー | 操作 |
| :--- | :--- |
| `Space` | 再生 / 一時停止 |
| `Left` / `Right` | 5 秒戻る / 5 秒進む |
| `Up` / `Down` | 音量 +5% / -5% |
| `F` | フルスクリーン切替 |
| `V` / `Shift+V` | メイン字幕 / セカンダリ字幕の切替 |
| `A` | 音声トラック切替 |
| `L` | サイドバー切替 |
| `Ctrl+O` / `Ctrl+U` | ファイルを開く / URL を開く |
| `Ctrl+,` | 設定を開く |
| `Ctrl+F` | グローバル検索 |
| `Ctrl+M` | ミニプレーヤー切替 |
| `Ctrl+I` | メディア情報インスペクター |
| `Ctrl+Shift+P` | コマンドパレット |
| `I` | 診断オーバーレイ |

すべてのショートカット、CLI フラグ、カスタマイズオプションは
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md) に記載されています。

```bash
# フォーマット、Lint、テスト
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## コントリビュート

コントリビュート、バグ報告、機能リクエストを歓迎します。参加する前に
[CONTRIBUTING.md](CONTRIBUTING.md) と [SECURITY.md](SECURITY.md) をお読みください。

## ライセンス

Apache License 2.0 — [LICENSE](LICENSE) および [NOTICE](NOTICE) を参照してください。
