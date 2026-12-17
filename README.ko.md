# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | 한국어 | [Português (Brasil)](README.pt-BR.md)

**Rust**, **GPUI 0.3**, **libmpv**로 구축된 빠르고 네이티브인 크로스 플랫폼 미디어 플레이어입니다.

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player는 하드웨어 디코딩, 현대적인 IINA 스타일 인터페이스, MPRIS2 데스크톱 통합 및 네
가지 Linux 패키지 형식을 모두 갖춘 완전한 Linux MVP(Wayland + X11)를 제공하며, 아키텍처는
처음부터 Windows, macOS, HarmonyOS NEXT를 위해 계층화되어 있습니다.

- **앱 이름 / 바이너리**: `Lumina Player` / `lumina-player`
- **앱 ID**: `io.github.ethanffu.LuminaPlayer`
- **라이선스**: Apache-2.0(LGPL-2.1 `libmpv.so.2` 동적 링크로 라이선스 준수 보장)

## 주요 기능

- **GPU 비디오 파이프라인 및 하드웨어 디코딩**: 헤드리스 EGL + OpenGL FBO 렌더링, 비동기 이중
  버퍼 PBO 리드백, 소프트웨어 폴백, `auto-safe`, VA-API, NVDEC, Vulkan Video 및 소프트웨어 전용
  모드 간 실시간 전환.
- **고급 자막 도구**: 외부 자막 자동 검색, 내장 자막 텍스트 추출, CJK 코드페이지 감지,
  GPU ASS/SSA 렌더링, 이중 자막, 실시간 스타일 조정 및 문장 반복, 자막 텍스트 검색, 온라인 자막
  검색, 인코딩 재정의, 추출 캐시 보호 기능이 있는 `.srt`/`.vtt`/`.ass`/`.ssa` 지연 쓰기 및 로컬
  탄막(danmaku) 오버레이.
- **오디오파일 오디오 엔진**: 피치를 유지하는 배속 재생, 프리셋이 포함된 10밴드 ISO 이퀄라이저,
  사용자 지정 EQ 프리셋, ReplayGain, 갭리스 오디오, 크로스페이드, 채널 믹스, 라우드니스 정규화,
  출력 장치 전환, CUE 시트 재생, 동기화된 LRC 가사(로컬 및 온라인), 실시간 오디오 시각화.
- **미디어 라이브러리 및 워크플로**: 폴더 감시, 포스터 그리드, 태그, 시청 상태, 즐겨찾기, 전역
  검색, 저장된 재생 목록, 기록, 이어보기, 북마크 및 재생 프로필을 지원하는 SQLite 기반
  라이브러리.
- **재생 및 비디오 제어**: 시크 바 호버 썸네일, 챕터 및 A-B 반복, 스마트 인트로/아웃트로
  건너뛰기, 비디오 자르기/확대/이동/회전/뒤집기, 디인터레이싱, HDR 톤 매핑, 프리셋이 포함된
  GLSL 셰이더 스택, 프레임 단위 이동, 스크린샷, 클립/GIF/WebP 내보내기 및 콘택트 시트.
- **데스크톱 통합**: MPRIS2 제어, 유휴 방지, 단일 인스턴스 IPC, xdg portal 대화 상자, 시스템
  트레이, 데스크톱 알림, X11 항상 위에 표시, 슬립 타이머 및 재생 후 작업.
- **현대적인 인터페이스**: 다크 IINA 스타일 HUD, 미니 플레이어, 명령 팔레트, 설정 패널,
  English / 简体中文 현지화, 테마, 강조 색상 및 트랙패드/마우스 제스처.

전체 기능 참고 자료는 [docs/FEATURES.md](docs/FEATURES.md)를 참조하세요.

## 문서

| 문서 | 내용 |
| :--- | :--- |
| [기능](docs/FEATURES.md) | 전체 기능 세부 정보, 오디오파일 엔진, 자막 학습 도구, 프로필, 라이브러리 감시 |
| [키 바인딩 및 CLI](docs/KEYBINDINGS.md) | 전체 키 바인딩 표, CLI 참고 자료 및 환경 변수 |
| [구성](docs/CONFIGURATION.md) | 전체 `config.toml` 참고 자료 및 데이터 디렉터리 |
| [아키텍처](docs/ARCHITECTURE.md) | 워크스페이스 레이아웃, 계층 경계, 비디오 파이프라인, Linux 데스크톱 통합, 로드맵 |
| [패키징](docs/PACKAGING.md) | 네 가지 Linux 패키지 형식, 아티팩트 검증, glibc/CI 참고 사항, 라이선스 준수 |
| [테스트](docs/TESTING.md) | 자동화 테스트 및 Linux Wayland 수동 검증 체크리스트 |

## 저장소 구조

```text
crates/
├── lumina-core/          # 순수 Rust 코어: 상태, 재생 목록, 저장소, 메타데이터, 가사, 구성, 라이브러리
├── lumina-backend-mpv/   # libmpv 엔진, EGL/PBO 렌더러, 소프트웨어 폴백, 썸네일
├── lumina-platform/      # MPRIS2, 유휴 방지, IPC, xdg portal 대화 상자, 트레이, 감시자, EWMH
├── lumina-ui/            # GPUI 0.3 + gpui-component 플레이어 뷰, HUD, 모달, 설정
└── lumina-app/           # `lumina-player` 바이너리, CLI, 패키징 메타데이터
assets/                   # SVG 아이콘, .desktop 항목, AppStream 메타정보
packaging/                # Arch PKGBUILD, AppImage 스크립트, 패키징 오케스트레이터, Docker 도우미
docs/                     # 기능, 키 바인딩, 구성, 아키텍처, 패키징, 테스트에 대한 상세 문서
.github/workflows/        # CI 검증 및 배포판별 릴리스 매트릭스
```

계층 경계, 비디오 프레젠테이션 파이프라인 및 멀티 플랫폼 로드맵은
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)를 참조하세요.

## 빌드 및 실행(Linux)

요구 사항: Rust 1.95+(1.100으로 테스트됨), `cargo` 및 아래 시스템 라이브러리.

시스템 요구 사항(Arch 패키지 이름): `mpv`(`libmpv.so.2`용), `vulkan-icd-loader`, `wayland`,
`libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat`; 빌드 도구 `rust`(1.95+, 1.100으로
테스트됨), `cargo`, `pkg-config`/`clang`(GPUI 종속성 요구 사항에 따라).

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # 또는 cargo run --release -- [MEDIA...]
```

Arch / Debian / Fedora의 Linux 사전 요구 사항:

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+(빌드; libmpv2 / libmpv.so.2 필요)
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora(빌드)
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## 빠른 사용

```bash
# 파일 또는 폴더 열기
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# 네트워크 스트림 열기
lumina-player "https://example.com/stream.m3u8"
```

일반 컨트롤:

| 키 | 동작 |
| :--- | :--- |
| `Space` | 재생 / 일시정지 |
| `Left` / `Right` | 5초 뒤로 / 5초 앞으로 탐색 |
| `Up` / `Down` | 볼륨 +5% / -5% |
| `F` | 전체 화면 전환 |
| `V` / `Shift+V` | 기본 / 보조 자막 순환 |
| `A` | 오디오 트랙 순환 |
| `L` | 사이드바 전환 |
| `Ctrl+O` / `Ctrl+U` | 파일 열기 / URL 열기 |
| `Ctrl+,` | 설정 열기 |
| `Ctrl+F` | 전역 검색 |
| `Ctrl+M` | 미니 플레이어 전환 |
| `Ctrl+I` | 미디어 정보 검사기 |
| `Ctrl+Shift+P` | 명령 팔레트 |
| `I` | 진단 오버레이 |

모든 단축키, CLI 플래그 및 사용자 지정 옵션은
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md)에 문서화되어 있습니다.

```bash
# 포맷, 린트 및 테스트
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## 기여

기여, 버그 보고 및 기능 요청을 환영합니다. 참여하기 전에
[CONTRIBUTING.md](CONTRIBUTING.md) 및 [SECURITY.md](SECURITY.md)를 읽어 보세요.

## 라이선스

Apache License 2.0 — [LICENSE](LICENSE) 및 [NOTICE](NOTICE)를 참조하세요.
