# Windows assets

Status: **merged; unverified on a real Windows 10/11 device.** The `.rc` script is compiled by
`crates/lumina-app/build.rs` through `embed-resource` (wired in PR #22), and the `.ico` is
referenced by the NSIS and WiX packaging scripts. The release build linked successfully with the
embedded icon/`VERSIONINFO` and the then-active GPUI manifest on the hosted `windows-latest`
runner in PR #78; PR #158 now embeds a single custom application manifest from
`crates/lumina-app/lumina-player-manifest.rc`/`lumina-player.manifest.xml` while the vendored
`embed-resource` patch suppresses GPUI's bundled manifest link (`assets/windows/lumina-player.rc`
still carries icon/`VERSIONINFO` only). Rendered resources/manifest behavior, version metadata
inspection and icon appearance on a real Windows 10/11 device remain UNVERIFIED. See
[`docs/WINDOWS.md`](../../docs/WINDOWS.md).

## Files

| File | Purpose |
| :--- | :--- |
| `lumina-player.rc` | Resource script compiled by `build.rs`: application icon and `VERSIONINFO` metadata only. It intentionally has no `RT_MANIFEST` resource; the executable's single custom application manifest comes from Compass-owned `crates/lumina-app/lumina-player-manifest.rc`/`lumina-player.manifest.xml` (PR #158) with GPUI's bundled manifest link suppressed by the vendored `embed-resource` patch. |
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
build-script working directory. The `.rc` contains only the application icon and `VERSIONINFO`;
it intentionally has no `RT_MANIFEST` resource. Since PR #158, `build.rs` also compiles
`crates/lumina-app/lumina-player-manifest.rc` referencing
`crates/lumina-app/lumina-player.manifest.xml` for the executable's single application manifest
(`RT_MANIFEST` type 24 ID 1), while the vendored minimal `embed-resource` patch
(`vendor/embed-resource`, `.cargo/config.toml` `EMBED_RESOURCE_SKIP_LINK_PACKAGES=gpui`)
suppresses GPUI 0.3.0's bundled manifest link. Adding another `RT_MANIFEST` in
`lumina-player.rc` would recreate duplicate `MANIFEST` `CVTRES` `CVT1100`/`LNK1123` failures; do
not add one.

The active executable manifest is Compass-owned `crates/lumina-app/lumina-player.manifest.xml`
with `asInvoker`, Windows 10 `supportedOS`, PerMonitorV2 DPI awareness (legacy `true/pm` +
`PerMonitorV2`), `SegmentHeap`, Common-Controls v6, `longPathAware=true`, UTF-8 `activeCodePage`
and root `assemblyIdentity` `io.github.ethanffu.LuminaPlayer` version `<workspace version>.0`;
`build.rs` asserts version parity and host static tests
(`crates/lumina-app/tests/windows_manifest_guard.rs`) guard the manifest and single-manifest
setup. The hosted `windows-latest` release build compiled/linked resources on PR #78 before this
custom manifest; `rc.exe`/resource inspection, rendering of long paths/UTF-8 active code page/
DPI/assembly identity and version metadata remain **UNVERIFIED** on a real Windows 10/11 device.

`VERSIONINFO` carries `0.1.0` from the workspace version and must be updated when the version
changes; `packaging/windows/check-version-parity.sh` verifies it against `Cargo.toml` and the
optional release tag.
