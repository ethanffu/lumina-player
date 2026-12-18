# Windows assets (draft)

Status: **draft / unverified on Windows** (Phase 4 Windows pilot foundation). Nothing in this
directory is compiled into the binary yet; wiring the resource step is a Compass-owned shared
change requested in [`docs/WINDOWS.md`](../../docs/WINDOWS.md).

## Files

| File | Purpose |
| :--- | :--- |
| `lumina-player.manifest` | Win32 application manifest: `asInvoker`, Windows 10/11 `supportedOS`, PerMonitorV2 DPI awareness, `longPathAware`, UTF-8 `activeCodePage`. |
| `lumina-player.rc` | Resource script draft: application icon, embedded manifest (resource type 24, ID 1) and `VERSIONINFO` metadata. |
| `lumina-player.ico` | Real multi-resolution 32-bit BGRA icon (16/24/32/48/64/128/256 px), generated from `assets/icons/lumina-player.svg`. |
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

## Resource compilation (pending shared change)

`lumina-player.rc` is intended to be compiled by a future `crates/lumina-app/build.rs` (see the
Compass request in `docs/WINDOWS.md`). The resource paths in the `.rc` file are relative to
`crates/lumina-app`, matching the Cargo build-script working directory. Do not ship the `.manifest`
as a loose file next to the executable; Windows only reads an embedded application manifest.

`VERSIONINFO` and the manifest `assemblyIdentity` currently carry `0.1.0` / `0.1.0.0` from the
workspace version and must be updated when the version changes.
