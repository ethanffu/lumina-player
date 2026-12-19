# Windows assets

Status: **merged; unverified on a real Windows 10/11 device.** The `.rc` script is compiled by
`crates/lumina-app/build.rs` through `embed-resource` (wired in PR #22), and the `.ico` is
referenced by the NSIS and WiX packaging scripts. The release build linked successfully with the
embedded icon/`VERSIONINFO` and GPUI's single application manifest on the hosted `windows-latest`
runner in PR #78; resource/manifest rendering, version metadata inspection and icon appearance
remain UNVERIFIED on a real Windows host/device. See
[`docs/WINDOWS.md`](../../docs/WINDOWS.md).

## Files

| File | Purpose |
| :--- | :--- |
| `lumina-player.rc` | Resource script compiled by `build.rs`: application icon and `VERSIONINFO` metadata only. It intentionally has no `RT_MANIFEST` resource because GPUI's default `windows-manifest` feature embeds the single application manifest. |
| `lumina-player.ico` | Real multi-resolution 32-bit BGRA icon (16/24/32/48/64/128/256 px), generated from `assets/icons/lumina-player.svg`; referenced by `packaging/windows/lumina-player.nsi` (installer/uninstaller UI) and `packaging/windows/build-msi.sh` (WiX shortcut/ARP icon). |
| `generate-icon.sh` | Reproducible icon generation script using existing `rsvg-convert` and `ffmpeg`; it does not download or install anything. |

## Icon generation

The checked-in `.ico` was produced from the existing repository SVG without adding tools or
dependencies:

```bash
./assets/windows/generate-icon.sh
# equivalent manual steps:
# for s in 16 24 32 48 64 128 256; do
#   rsvg-convert -w "$s" -h "$s" assets/icons/lumina-player.svg -o "/tmp/icon-$s.png"
# done
# ffmpeg -y -i /tmp/icon-16.png -i /tmp/icon-24.png -i /tmp/icon-32.png \
#   -i /tmp/icon-48.png -i /tmp/icon-64.png -i /tmp/icon-128.png -i /tmp/icon-256.png \
#   -map 0:v -map 1:v -map 2:v -map 3:v -map 4:v -map 5:v -map 6:v \
#   -frames:v 1 assets/windows/lumina-player.ico
```

The output is a standard ICO container with seven BMP-encoded 32-bit frames. Linux checks can
confirm the header/directory/frame layout and that `file`/`ffprobe` recognize the icon; Windows
Explorer, taskbar, installer and shortcut rendering are still **UNVERIFIED** until checked on a
Windows runner/device.

## Resource compilation

`crates/lumina-app/build.rs` compiles `lumina-player.rc` via `embed-resource` (PR #22). The
resource paths in the `.rc` file are relative to `crates/lumina-app`, matching the Cargo
build-script working directory. The `.rc` contains only the application icon and `VERSIONINFO`:
GPUI's default `windows-manifest` feature already embeds exactly one Windows application manifest
(`gpui/resources/windows/gpui.rc` / `gpui.manifest.xml`, type `RT_MANIFEST` ID 1). Embedding a
second manifest resource in `lumina-player.rc` fails at link time with `CVTRES` `CVT1100`
(duplicate `MANIFEST` resource) and `LNK1123`, so do not add one back. The standalone
`lumina-player.manifest` from PR #16 was removed for the same reason.

The active executable manifest therefore comes from GPUI (`asInvoker`, Windows 10 `supportedOS`,
PerMonitorV2 DPI awareness, `SegmentHeap` and the Common-Controls v6 dependency); the earlier
Lumina draft settings that GPUI does not emit (`longPathAware`, UTF-8 `activeCodePage`, a root
`assemblyIdentity`) are not embedded unless GPUI's manifest is customized upstream or the
`windows-manifest` feature is replaced. The hosted `windows-latest` release build compiled and
linked the resources through `build.rs` in PR #78, but `rc.exe`/resource inspection, rendered
resources/manifest behavior and version metadata remain **UNVERIFIED** on a real Windows 10/11
device.

`VERSIONINFO` carries `0.1.0` from the workspace version and must be updated when the version
changes; `packaging/windows/check-version-parity.sh` verifies it against `Cargo.toml` and the
optional release tag.
