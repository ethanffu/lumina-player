# macOS assets plan

This directory is the home for macOS-specific visual assets. No binary icon
files are committed yet: `LuminaPlayer.icns` and reviewed menu bar template
images must be generated on macOS (or with macOS-compatible tooling) and
reviewed by the owner before release. The menu bar `NSStatusItem` itself is
already implemented (`crates/lumina-platform/src/macos/menu_bar_native.rs`) and
currently uses a system SF Symbol template image with an
`NSImageNameStatusAvailable` fallback. `packaging/macos/build-app.sh` copies
`assets/macos/LuminaPlayer.icns` into `Lumina Player.app/Contents/Resources/`
when it exists and prints a warning when it is absent; it never invents or
substitutes an icon.

The existing Compass-owned artwork under `assets/icons/` is not modified here:

- `assets/icons/lumina-player.svg` — full-color application artwork (source for
  the `.icns` iconset).
- `assets/icons/lumina-player-tray-32.png` and
  `assets/icons/lumina-player-tray-64.png` — Linux StatusNotifier tray icons.
  They are colored RGBA images; do not reuse them unchanged as a macOS menu bar
  symbol, which must be a monochrome template image.

## 1. Application icon: `assets/macos/LuminaPlayer.icns`

`packaging/macos/Info.plist` declares `CFBundleIconFile` = `LuminaPlayer`, so
the bundle expects `Lumina Player.app/Contents/Resources/LuminaPlayer.icns`.

Generate an `.iconset` from the SVG on macOS. SVG rasterization is the only
step that depends on host tooling; `sips` resizes the resulting PNG and
`iconutil` packs the iconset:

```bash
mkdir -p build/icon
# Option A (built into macOS via Quick Look):
qlmanage -t -s 1024 -o build/icon assets/icons/lumina-player.svg
mv "build/icon/lumina-player.svg.png" build/icon/master-1024.png
# Option B (librsvg, if installed):
# rsvg-convert -w 1024 -h 1024 assets/icons/lumina-player.svg -o build/icon/master-1024.png

mkdir -p build/LuminaPlayer.iconset
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" build/icon/master-1024.png \
        --out "build/LuminaPlayer.iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" build/icon/master-1024.png \
        --out "build/LuminaPlayer.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns build/LuminaPlayer.iconset -o assets/macos/LuminaPlayer.icns
```

Required iconset entries:

| File | Pixel size |
| :--- | :--- |
| `icon_16x16.png` | 16×16 |
| `icon_16x16@2x.png` | 32×32 |
| `icon_32x32.png` | 32×32 |
| `icon_32x32@2x.png` | 64×64 |
| `icon_128x128.png` | 128×128 |
| `icon_128x128@2x.png` | 256×256 |
| `icon_256x256.png` | 256×256 |
| `icon_256x256@2x.png` | 512×512 |
| `icon_512x512.png` | 512×512 |
| `icon_512x512@2x.png` | 1024×1024 |

Add `build/` to local cleanup or keep generated iconsets outside the repository;
do not commit intermediate `build/` output.

## 2. Menu bar template icons

The implemented `NSStatusItem` menu bar item (see `docs/MACOS.md`, "Menu bar
(`NSStatusItem`)") currently renders a system SF Symbol template image
(`play.circle.fill` while playing, `music.note` otherwise) with
`NSImageNameStatusAvailable` as fallback. Reviewed custom template images are
still pending; they must adapt to light/dark menu bars and accent highlighting:

- Monochrome black shape with alpha transparency only (no color, no baked
  shadows, no white background); macOS uses the alpha channel as a mask when
  the image is marked as a template.
- `16×16` points at 1x (`lumina-menubarTemplate.png`, 16×16 pixels) and
  `16×16` points at 2x (`lumina-menubarTemplate@2x.png`, 32×32 pixels). A
  `18×18`/`36×36` variant may be added if the design needs more optical weight.
- Keep the glyph inside a 16×16 canvas with roughly 1–2 px transparent padding
  so it aligns with system status items. The Apple template naming suffix
  `Template` is conventional, but the implementation must also call
  `NSImage.setTemplate(true)` / `setTemplate:YES`.
- Future paths once reviewed assets exist:
  `assets/macos/menubar/lumina-menubarTemplate.png` and
  `assets/macos/menubar/lumina-menubarTemplate@2x.png`.

Generation suggestion (after designing a simple monochrome SVG glyph such as
`assets/macos/menubar/lumina-menubar.svg`): rasterize the SVG at 16×16 and
32×32 with `rsvg-convert` or `qlmanage`/`sips`, verify alpha-only content, and
register the two files in the menu bar asset loading code (replacing the
current SF Symbol fallback) only after owner review. No binary placeholder is
committed here because a fake icon could be mistaken for final artwork; the
shipped menu bar item keeps using the system template symbol until reviewed
assets exist.

## 3. Optional future assets

- DMG background image and volume icon (`packaging/macos/`), only if owner
  approves custom DMG layout.
- Additional menu bar glyphs or a monochrome app badge if requested by design.

## Verification status

- Linux: no binary assets are present, so there is nothing to validate beyond
  this document. `packaging/macos/build-app.sh` was tested without an icon
  (warning path) and with a temporary `.icns` placeholder to exercise copying.
- macOS-only and unverified: actual `sips`/`iconutil` generation, visual
  quality of the iconset, menu bar appearance/actions of the implemented
  `NSStatusItem` (SF Symbol template rendering in light/dark menu bars), and
  any future reviewed custom template image.
