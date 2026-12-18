# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | 한국어 | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player(`lumina-player`, 앱 ID `io.github.ethanffu.LuminaPlayer`)는 **Rust**, **GPUI 0.3**,
**libmpv**로 구축된 빠르고 네이티브인 크로스 플랫폼 미디어 플레이어입니다.

## 플랫폼 현황

- **Linux** — 데스크톱 완성 대상(MVP, Wayland + X11): 하드웨어 디코딩, MPRIS2 데스크톱 통합, 시스템 트레이, 알림, 네 가지 패키지 형식([패키징](docs/PACKAGING.md)).
- **Windows** — 진행 중: 워크스페이스 컴파일 검사는 CI에서 실행됩니다. 플랫폼 모듈과 브리지 연결은 진행 중이며, 패키징과 실제 기기 검증은 아직 남아 있습니다([docs/WINDOWS.md](docs/WINDOWS.md)).
- **macOS** — 진행 중: 워크스페이스 컴파일 검사와 소프트웨어 렌더러 헤드리스 테스트가 CI에서 실행됩니다. 플랫폼 모듈과 브리지 연결은 진행 중이며, 실제 기기 검증, 패키징, 서명은 계획 단계입니다([docs/MACOS.md](docs/MACOS.md)).
- **HarmonyOS NEXT** — 진행 중: ArkUI Stage 셸과 AVPlayer/브리지 크레이트, CI의 OHOS 컴파일 검사. HAP 패키징은 보류되었습니다([ohos/README.md](ohos/README.md)).

## 주요 기능

- **비디오 및 재생**: 소프트웨어 폴백을 갖춘 GPU EGL/OpenGL 파이프라인, VA-API·NVDEC·Vulkan Video·소프트웨어 디코딩 간 실시간 전환, 시크 바 호버 썸네일, HDR 톤 매핑, GLSL 셰이더, 프레임 단위 이동, 스크린샷, 클립/GIF/WebP 내보내기.
- **자막 및 학습 도구**: 외부 자막 자동 검색, 내장 자막 추출, 이중 자막, 실시간 스타일 조정, 지연 시간 되쓰기, 검색 가능한 트랜스크립트, 문장 반복, 온라인 자막 검색, 로컬 단마쿠.
- **고음질 오디오 엔진**: 피치를 보존하는 재생 속도, 10밴드 ISO 이퀄라이저, ReplayGain/라우드니스 정규화, 갭리스 재생, 크로스페이드, 출력 장치 전환, CUE 시트, 동기화된 LRC 가사, 실시간 비주얼라이저.
- **라이브러리 및 데스크톱**: 폴더 감시, 태그, 즐겨찾기, 기록, 이어보기, 북마크, 재생 프로필을 갖춘 SQLite 라이브러리. MPRIS2, 트레이, 알림, 단일 인스턴스 IPC, 미니 플레이어, 명령 팔레트, English / 简体中文 UI.

전체 기능 참고서는 [docs/FEATURES.md](docs/FEATURES.md), 단축키와 CLI 옵션은 [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md), `config.toml`과 데이터 디렉터리는 [docs/CONFIGURATION.md](docs/CONFIGURATION.md)를 참조하세요.

## 빌드 및 실행(Linux)

Rust 1.100+(MSRV 1.100, edition 2024), `cargo`, GPUI·libmpv·데스크톱 통합을 위한 Linux 시스템 라이브러리가 필요합니다(Arch/Debian/Fedora 전체 패키지 목록은 [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)).

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # 또는: cargo run --release --locked -- [MEDIA...]
```

CLI 옵션은 `lumina-player --help`, 소프트웨어 렌더러 강제는 `LUMINA_RENDERER=sw` 또는 `--software-render`, 테스트 실행은 `cargo test --workspace --locked`를 사용하세요. 패키징, 검증, 플랫폼 설정은 [docs/PACKAGING.md](docs/PACKAGING.md), [docs/TESTING.md](docs/TESTING.md) 및 각 플랫폼 문서를 참조하세요.

## 문서

| 문서 | 내용 |
| :--- | :--- |
| [아키텍처](docs/ARCHITECTURE.md) | 워크스페이스 구조, 레이어 경계, 비디오 파이프라인, 플랫폼 계약, 로드맵 |
| [기능](docs/FEATURES.md) | 전체 기능 참고서, 오디오 엔진, 자막 도구, 라이브러리, 설정 |
| [설정](docs/CONFIGURATION.md) | `config.toml` 참고서 및 데이터 디렉터리 |
| [단축키 및 CLI](docs/KEYBINDINGS.md) | 모든 단축키, CLI 옵션, 환경 변수 |
| [테스트](docs/TESTING.md) | 자동화 테스트 및 Linux Wayland 수동 체크리스트 |
| [소유권](docs/OWNERSHIP.md) | 경로 소유권 및 크로스 플랫폼 인터페이스 계약 |
| [패키징](docs/PACKAGING.md) | Linux 패키지 형식, 산출물 검증, glibc/CI 참고, 라이선스 준수 |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | 플랫폼 현황, 계약, 계획 |
| [기여](CONTRIBUTING.md) · [변경 이력](CHANGELOG.md) · [보안](SECURITY.md) | 기여 절차, 릴리스 이력, 취약점 제보 |

## 기여 및 라이선스

기여, 버그 제보, 기능 요청을 환영합니다. 참여하기 전에 [CONTRIBUTING.md](CONTRIBUTING.md)와
[SECURITY.md](SECURITY.md)를 읽어 주세요.

Apache License 2.0 — [LICENSE](LICENSE)와 [NOTICE](NOTICE)를 참조하세요. Lumina Player는
LGPL-2.1-or-later `libmpv.so.2`를 동적으로 연결합니다. 자세한 내용은 [라이선스 준수](docs/PACKAGING.md#license-compliance)를 참조하세요.
