# macOS packaging skeleton

Status: Phase 4 macOS foundation draft (2026-12-18, base `main` `3b7ce1d`;
`main` later merged the cross-platform compile-check workflow in `47a03aa`).
These files define the `.app`/DMG metadata, layout and signing drafts. Nothing
here signs, notarizes, uploads or modifies workflows; macOS-only steps are
**unverified** on Linux. See [`docs/MACOS.md`](../../docs/MACOS.md) for the
architecture, integration plan, verification levels and approval gates.

## Layout

```text
packaging/macos/
├── Info.plist                              # bundle metadata template
├── entitlements.plist                      # hardened-runtime entitlements template
├── build-app.sh                            # unsigned .app assembler (Linux-runnable)
├── build-dmg.sh                            # macOS hdiutil UDZO DMG draft
├── sign-and-notarize.sh                    # macOS Developer ID sign + notarytool draft
├── homebrew/
│   └── lumina-player.rb.template           # Homebrew cask template (not published)
└── README.md                               # this file
```

Related: `assets/macos/README.md` describes the required `.icns` and menu bar
template icon assets (no binary icons are committed yet).

## Placeholder tokens

`Info.plist` contains tokens substituted by `build-app.sh` using
`python3` + `plistlib` (the script rejects any leftover `@@...@@` tokens):

| Token | Plist key | Default / source |
| :--- | :--- | :--- |
| `@@VERSION@@` | `CFBundleShortVersionString` | `[workspace.package] version` from root `Cargo.toml` (`0.1.0` at this base), or `--version` |
| `@@BUILD_NUMBER@@` | `CFBundleVersion` | `--build-number` / `LUMINA_BUILD_NUMBER`, default `1` (must be numeric dot-separated) |
| `@@MIN_MACOS@@` | `LSMinimumSystemVersion` | `--min-macos` / `LUMINA_MIN_MACOS`, placeholder proposal `13.0` to confirm |

`homebrew/lumina-player.rb.template` uses `@@VERSION@@`, `@@DMG_URL@@` and
`@@SHA256@@`; the release process replaces them when an actual artifact
exists. Do not commit rendered files containing real release URLs/checksums
until a release workflow is approved.

## Building the unsigned bundle

On Linux or macOS, with any executable standing in for the built binary:

```bash
# --help prints usage without requiring inputs
packaging/macos/build-app.sh --help

# Assemble into a temporary directory (dummy binary for layout checks):
tmp_bin="$(mktemp)"
printf '#!/bin/sh\nexit 0\n' > "$tmp_bin"
chmod +x "$tmp_bin"
out_dir="$(mktemp -d)"
packaging/macos/build-app.sh --bin "$tmp_bin" --out "$out_dir" \
    --version 0.1.0 --build-number 1 --min-macos 13.0
find "$out_dir/Lumina Player.app" -print | sort
rm -rf "$tmp_bin" "$out_dir"

# On a Mac with a real release build:
packaging/macos/build-app.sh --bin target/release/lumina-player --out dist
```

The bundle layout is:

```text
Lumina Player.app/Contents/
├── Info.plist
├── MacOS/lumina-player
├── Resources/
│   ├── LICENSE
│   ├── NOTICE
│   └── LuminaPlayer.icns      # if assets/macos/LuminaPlayer.icns exists or --icon passed
└── Frameworks/                # only if --frameworks-dir supplies *.dylib files
```

`build-app.sh` copies `--frameworks-dir` dylibs unchanged; it does **not**
run `install_name_tool`, add rpaths, sign or notarize. It is deliberately
Linux-runnable so bundle layout and plist substitution can be checked in CI;
assembled bundles are not launchable macOS artifacts until built/validated on a
Mac and signed.

## DMG and signing drafts (macOS only)

```bash
# Requires macOS (hdiutil + ditto); errors clearly on Linux:
packaging/macos/build-dmg.sh --help
packaging/macos/build-dmg.sh --app "dist/Lumina Player.app" \
    --out "dist/Lumina_Player-0.1.0.dmg"

# Requires macOS, explicit Developer ID identity and a notarytool keychain
# profile; refuses to run without them. Never store secrets in the repo:
LUMINA_MACOS_SIGN_IDENTITY="Developer ID Application: <Name> (<TEAMID>)" \
LUMINA_MACOS_NOTARY_PROFILE="lumina-notary" \
packaging/macos/sign-and-notarize.sh --app "dist/Lumina Player.app" \
    --dmg "dist/Lumina_Player-0.1.0.dmg"
```

The notarytool keychain profile is created once, interactively, on the
authorized signing Mac (see `docs/MACOS.md`). `sign-and-notarize.sh` signs
nested dylibs/helpers before the app, applies hardened runtime with
`entitlements.plist`, verifies the signature, submits with
`xcrun notarytool submit ... --wait`, staples, and runs `spctl` assessment.
Neither `build-dmg.sh` nor `sign-and-notarize.sh` has been executed against
macOS or Apple's services in this PR; only their `--help`/argument refusal and
non-Darwin error paths are checkable on Linux.

## Entitlements rationale

`entitlements.plist` grants only
`com.apple.security.cs.disable-library-validation` (see the XML comment for
the full rationale): bundled libmpv/third-party dylibs or plugins may be
signed outside the app's Developer ID Team ID, which hardened runtime library
validation would reject. Re-evaluate/remove it if every bundled dylib is
signed with the same Team ID and no third-party plugins are loaded. App
Sandbox is intentionally not enabled for direct-download distribution.

## Validation performed on Linux

These checks are for the skeleton only and do not validate macOS behavior:

- `python3` + `plistlib` round-trip of `Info.plist` (with tokens substituted in
  memory) and `entitlements.plist`, asserting XML well-formedness, expected
  keys and value types (`CFBundleIdentifier`, `CFBundleExecutable`,
  `CFBundlePackageType`, `LSMinimumSystemVersion`, `NSHighResolutionCapable`,
  `LSApplicationCategoryType`, `CFBundleDocumentTypes` extensions matching
  `crates/lumina-core/src/playlist.rs`, and the single entitlement boolean).
- `bash -n` on all three scripts; `shellcheck` if installed (not installed in
  this environment). `build-dmg.sh`/`sign-and-notarize.sh` `--help` and clear
  refusal/error paths on Linux.
- `build-app.sh` run against a dummy executable into a temp directory,
  checking the resulting `Contents/{Info.plist,MacOS,Resources}` tree; no
  build artifacts are committed (`dist/` is ignored).
- No Rust/shared files, `Cargo.toml`/`Cargo.lock`, workflows or dependencies
  changed, so Linux `cargo fmt`/`clippy`/`test` are unaffected.
- Ruby is not installed here, so `homebrew/lumina-player.rb.template` syntax is
  **unverified**; validate with `ruby -c` after placeholder substitution when
  Ruby is available.
- macOS-only and unverified: real bundle launch, code signing, notarization,
  stapling, Gatekeeper, `hdiutil` DMG creation, icon generation and Homebrew
  cask installation.

## Owner-approval gates

The following require explicit Helm/owner approval and are not done here:

- Developer ID Application certificate, notarytool credentials/keychain
  profile usage, signing/notarization execution and any release publication.
- New GitHub Actions workflows or edits (including `release-macos.yml`, CI
  permission/secret changes and any trigger changes; `ci.yml` and
  `release-linux.yml` are untouched).
- New dependencies (for example Objective-C/AppKit bindings such as `objc2`)
  and any `Cargo.toml`/`Cargo.lock` changes; Compass owns shared manifests.
- Homebrew tap/repository creation, cask publication and release asset URLs.
- Helper-binary bundling (`ffmpeg`, `yt-dlp`) and license/size review, plus
  bundled libmpv redistribution policy and Homebrew-vs-bundled libmpv choice.

## Open packaging questions

- Bundle `libmpv` (+ codec dylibs) in `Contents/Frameworks` with
  `install_name_tool`/rpath fixes and notices, or link against Homebrew
  `libmpv` for the pilot?
- Universal (`arm64` + `x86_64`) vs arm64-first, and which runner/toolchain
  builds/lipo's each slice?
- Min macOS version (`13.0` placeholder) and whether the cask/subtitle/playlist
  document types need LaunchServices adjustments.
- PATH-independent helper lookup in shared `lumina-core` (probe
  `/opt/homebrew/bin`, `/usr/local/bin`, bundled `Contents/Helpers`) versus
  explicit `config.toml` paths only; requested via Helm/Compass.
- DMG layout/background design and whether Homebrew cask `zap` paths match the
  `directories` crate paths on macOS.

See [`docs/MACOS.md`](../../docs/MACOS.md) for the full integration plan,
ownership matrix, verification levels and proposed P0–P4 slices.
