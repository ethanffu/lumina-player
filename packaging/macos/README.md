# macOS packaging skeleton

Status: Item 127 macOS P2 acceptance refresh (2026-12-18, base `main` `d7af6df`;
retains the Item 116 P1 acceptance/bundle-id refresh and the Item 104 / PR #71
packaging and unsigned release skeleton). These files define the `.app`
metadata/layout, DMG build, Homebrew cask preparation, static validation and
the unsigned `.github/workflows/release-macos.yml` skeleton. Nothing here
signs, notarizes, creates a GitHub Release, holds secrets, pushes a release tag
or publishes a Homebrew cask/tap; those stages are owner-deferred. No real Mac
is available, so macOS-only runtime behavior (launch, DMG mount, signing,
notarization, Gatekeeper and the P1/P2 manual acceptance runbooks) remains
**UNVERIFIED**. See [`docs/MACOS.md`](../../docs/MACOS.md) for the architecture,
integration plan, verification levels, P1/P2 acceptance matrices/runbooks and
approval gates.

## Layout

```text
packaging/macos/
├── Info.plist                              # bundle metadata template
├── entitlements.plist                      # hardened-runtime entitlements template
├── build-app.sh                            # unsigned .app assembler (Linux-runnable)
├── build-dmg.sh                            # macOS hdiutil UDZO DMG script (UNVERIFIED)
├── sign-and-notarize.sh                    # owner-only Developer ID sign + notarytool draft
├── render-homebrew-cask.sh                 # render cask from version + DMG SHA (manual owner step)
├── validate-static.sh                      # Linux/macOS static validation used by CI
├── homebrew/
│   └── lumina-player.rb.template           # Homebrew cask template (not published)
└── README.md                               # this file
```

Related:

- `.github/workflows/release-macos.yml` — unsigned packaging workflow skeleton
  (`workflow_dispatch` only; SHA-pinned actions; no secrets/release creation).
- `assets/macos/README.md` — required `.icns` and menu bar template icon assets
  (no binary icons are committed yet).

## Placeholder tokens

`Info.plist` contains tokens substituted by `build-app.sh` using `python3` +
`plistlib` (the script rejects any leftover `@@...@@` tokens):

| Token | Plist key | Default / source |
| :--- | :--- | :--- |
| `@@VERSION@@` | `CFBundleShortVersionString` | `[workspace.package] version` from root `Cargo.toml` (`0.1.0`), or `--version` |
| `@@BUILD_NUMBER@@` | `CFBundleVersion` | `--build-number` / `LUMINA_BUILD_NUMBER`, default `1` (numeric dot-separated) |
| `@@MIN_MACOS@@` | `LSMinimumSystemVersion` | `--min-macos` / `LUMINA_MIN_MACOS`, owner-approved default `13.0` (verify on a real Mac) |

`Info.plist` uses the resolved lowercase macOS bundle identifier
`io.github.ethanffu.luminaplayer` (Helm/owner decision 2026-12-18; the same
lowercase root identifier applies to iOS/iPadOS, Android and OHOS). The cask
`zap` paths, `build-app.sh` identifier assertion, `validate-static.sh` expected
value and `docs/MACOS.md` wording were updated in Item 116. The Linux desktop
app id `io.github.ethanffu.LuminaPlayer` stays unchanged for packaging
compatibility, and shared Linux assets/READMEs/MPRIS etc. intentionally keep
the mixed-case id. The shared runtime `app_id` literal in
`crates/lumina-app/src/main.rs` is outside Tiller's paths and was not changed;
harmonizing it would be a separate Compass/Helm request.

`homebrew/lumina-player.rb.template` uses `@@VERSION@@`, `@@DMG_URL@@` and
`@@SHA256@@`. Render it with `render-homebrew-cask.sh` only when a real
signed-and-notarized release artifact exists. Do not commit rendered files with
real release URLs/checksums until a release/publication workflow is approved.

## Building the unsigned bundle

`build-app.sh` runs on Linux and macOS so bundle layout and metadata can be
checked without macOS:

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
find "$out_dir/Lumina Player.app" -print
rm -rf "$tmp_bin" "$out_dir"

# On a Mac with a real release build:
packaging/macos/build-app.sh --bin target/release/lumina-player --out dist

# Optional arch check (macOS lipo; arm64-first pilot default):
packaging/macos/build-app.sh --bin target/release/lumina-player --out dist \
    --arch arm64   # or x86_64 / universal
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

`build-app.sh` copies `--frameworks-dir` dylibs unchanged; it does **not** run
`install_name_tool`, add rpaths, sign or notarize. It runs `plutil -lint` on the
rendered plist when `plutil` is available (macOS) in addition to Python
`plistlib` validation. Assembled bundles are not launchable release artifacts
until built/validated/signed on a Mac; the unsigned workflow artifact links
Homebrew `mpv` on the runner only.

## DMG, cask preparation and signing drafts

```bash
# Requires macOS (hdiutil + ditto); errors clearly on Linux. The script runs
# `hdiutil verify` after create; DMG mount/launch remains UNVERIFIED:
packaging/macos/build-dmg.sh --help
packaging/macos/build-dmg.sh --app "dist/Lumina Player.app" \
    --out "dist/Lumina_Player-0.1.0.dmg"

# Manual owner step: render the Homebrew cask from a version and DMG SHA-256
# (or local DMG). No network, signing, upload, tap creation or tap push:
packaging/macos/render-homebrew-cask.sh --version 0.1.0 \
    --dmg "dist/Lumina_Player-0.1.0.dmg" --out "dist/lumina-player.rb"
# Or pass --sha256 <64-hex>; --url/--out are optional, default output is stdout.
# Render script checks Ruby syntax with `ruby -c` when Ruby is available.

# Owner-only signing draft; requires macOS, an explicit Developer ID identity
# and a notarytool keychain profile; refuses to run without them. Never store
# secrets in the repo. It is NOT called by release-macos.yml:
LUMINA_MACOS_SIGN_IDENTITY="Developer ID Application: <Name> (<TEAMID>)" \
LUMINA_MACOS_NOTARY_PROFILE="lumina-notary" \
packaging/macos/sign-and-notarize.sh --app "dist/Lumina Player.app" \
    --dmg "dist/Lumina_Player-0.1.0.dmg"
```

`sign-and-notarize.sh` signs nested dylibs/helpers before the app, applies
hardened runtime with `entitlements.plist`, verifies the signature, submits with
`xcrun notarytool submit ... --wait`, staples, and runs `spctl` assessment.
Signing/notarization steps are owner-deferred and have never been executed
against Apple's services or a real Mac; only `--help`/argument refusal and
non-Darwin error paths are checked on Linux. `render-homebrew-cask.sh` performs
no network access, no tap push and no release publication; cask tap publication
is an owner decision after the first signed-and-notarized DMG exists.

## Unsigned release workflow skeleton

`.github/workflows/release-macos.yml` is a manually dispatched
(`workflow_dispatch`; tag trigger commented/deferred) skeleton on `macos-15`:

- SHA-pinned actions consistent with the other repo workflows, `contents: read`,
  no secrets and no signing steps.
- Runs `packaging/macos/validate-static.sh`, the Anchor-owned
  `.github/scripts/check-release-versions.sh` parity check, installs stable Rust
  and Homebrew `mpv`/`ffmpeg`, builds `cargo build --release --locked -p
  lumina-app`, assembles the `.app` via `build-app.sh --min-macos 13.0`, checks
  `plutil -lint`/`lipo -archs`, creates the DMG via `build-dmg.sh`, zips the
  `.app` with `ditto`, writes `SHA256SUMS` and uploads the unsigned artifact
  `lumina-player-macos-unsigned` (DMG, `.app.zip`, `SHA256SUMS`, 14 days).
- Deferred stages are commented in the workflow and intentionally absent:
  Developer ID signing/notarization, pinned libmpv/codec dylib bundling with
  rpath rewrite and LGPL/GPL notices, GitHub Release creation/tag push trigger,
  and Homebrew cask/tap publication.
- The workflow has not been dispatched yet in this environment; its structure,
  YAML, action SHA pins, referenced paths and local script steps are statically
  validated, while macOS runner packaging/DMG execution remains UNVERIFIED until
  a manual dispatch runs.

## Entitlements rationale

`entitlements.plist` grants only
`com.apple.security.cs.disable-library-validation` (see the XML comment for
the full rationale): bundled libmpv/third-party dylibs or plugins may be
signed outside the app's Developer ID Team ID, which hardened runtime library
validation would reject. Re-evaluate/remove it if every bundled dylib is
signed with the same Team ID and no third-party plugins are loaded. App
Sandbox is intentionally not enabled for direct-download distribution. The
unsigned build and unsigned release workflow do not apply entitlements.

## Static validation

`packaging/macos/validate-static.sh` is safe on Linux and macOS (no signing,
notarization, DMG creation, network or Rust builds) and is wired into the
unsigned workflow. It checks:

- `bash -n` for every shell script under `packaging/macos/`;
- `plutil -lint` for all plists when `plutil` is available (macOS), plus
  `python3` + `plistlib` parsing/round-trip of `Info.plist` and
  `entitlements.plist` with expected keys/types, document-type extensions
  parsed from `crates/lumina-core/src/playlist.rs`, and the single documented
  boolean entitlement with no App Sandbox;
- cask template placeholders/app stanza/lowercase bundle id and zap paths,
  sample rendering from both `--sha256` and `--dmg`, no leftover `@@` tokens
  and `ruby -c` when Ruby is available; rejects the old mixed-case macOS bundle
  id in `Info.plist`, the cask template and `build-app.sh`;
- lowercase macOS bundle id recorded in `docs/MACOS.md` and this README, plus
  `docs/MACOS.md` P1 acceptance matrix/runbook markers for all `P1-1`..`P1-6`
  rows/sections with `Expected result` and `Evidence` entries (Item 116) and
  P2 acceptance matrix/runbook markers for all `P2-1`..`P2-6` rows/sections
  with `Expected result`/`Evidence` entries and `UNVERIFIED` runtime wording
  plus the P2 evidence log (Item 127);
- `.github/workflows/release-macos.yml` existence, full-SHA action pins (regex),
  no `${{ secrets.* }}` expressions, local referenced paths exist and optional
  PyYAML parse when installed;
- `--help` smoke checks for all scripts, dummy executable `.app` assembly into a
  temp directory with layout + rendered `Info.plist` value assertions, and
  cleanup of temporary files.

Local validation on Linux for this Item 127 refresh passed
`packaging/macos/validate-static.sh` (`bash -n`, Python plistlib assertions,
lowercase bundle-id/cask/documentation, P1/P2 acceptance-matrix consistency
and P2 UNVERIFIED/evidence-log checks, workflow SHA-pin/secret/reference checks
and YAML parse via PyYAML, dummy bundle assembly, cask rendering checks),
`cargo fmt --all -- --check`, `cargo test -p lumina-platform --locked`
(128 lib unit tests including the 44 pure macOS module tests, with 3 new Now
Playing publisher edge-case tests; integration tests and doc-tests all
passing) and `git diff --check`. `plutil -lint`, `lipo`, `hdiutil`, `ditto`, `codesign`
and `ruby -c` are macOS/host-tool dependent: `plutil`/`lipo`/`hdiutil`/`ditto`
paths run only on macOS (CI/real Mac), and Ruby is absent locally so rendered
cask syntax is **unverified** here (will be checked on macOS runner if Ruby
exists). The P1/P2 runtime runbooks in `docs/MACOS.md` are manual-only on real
Mac hardware and remain **UNVERIFIED**.

macOS-only and unverified: real bundle launch, `.icns` rendering, code signing,
notarization, stapling, Gatekeeper, `hdiutil` DMG creation/mount, workflow
dispatch on a macOS runner, icon generation and Homebrew cask installation.

## Owner-approval gates

The following remain deferred and are not done in this skeleton:

- Developer ID Application certificate, notarytool credentials/keychain
  profile usage, signing/notarization execution and any release publication.
- Enabling tag triggers, GitHub Release creation/attachment and cask/tap
  publication; no release tags are pushed and no secrets are configured.
- New dependencies (for example Objective-C/AppKit bindings such as `objc2`)
  and any `Cargo.toml`/`Cargo.lock` changes; Compass owns shared manifests.
- Homebrew tap/repository creation, cask publication and release asset URLs.
- Helper-binary bundling (`ffmpeg`, `yt-dlp`) and license/size review, plus
  pinned libmpv redistribution policy and Homebrew-vs-bundled libmpv choice.

## Open packaging questions

- Bundle identifier harmonization is resolved for macOS (2026-12-18
  Helm/owner decision): `Info.plist`, cask zap paths, `build-app.sh`,
  `validate-static.sh` and macOS docs use lowercase
  `io.github.ethanffu.luminaplayer`; Linux packaging/compatibility ids keep the
  existing `io.github.ethanffu.LuminaPlayer`. The shared runtime `app_id`
  literal in `crates/lumina-app/src/main.rs` remains out of Tiller scope.
- Bundle `libmpv` (+ codec dylibs) in `Contents/Frameworks` with
  `install_name_tool`/rpath fixes and notices, or link against Homebrew
  `libmpv` for the pilot? (The unsigned workflow only links Homebrew `mpv`.)
- Universal (`arm64` + `x86_64`) vs arm64-first, and which runner/toolchain
  builds/lipo's each slice? (Owner-approved default: arm64-first.)
- Min macOS version (`13.0` approved default) and whether the cask/subtitle/
  playlist document types need LaunchServices adjustments after real-Mac
  testing.
- PATH-independent helper lookup in shared `lumina-core` (already probes
  `/opt/homebrew/bin`, `/usr/local/bin`, bundled `Contents/Helpers`) versus
  explicit `config.toml` paths only; Finder-launched behavior needs Mac check.
- DMG layout/background design and whether Homebrew cask `zap` paths match the
  `directories` crate paths on macOS.

See [`docs/MACOS.md`](../../docs/MACOS.md) for the full integration plan,
ownership matrix, verification levels, P1/P2 acceptance matrices/runbooks and
proposed P0–P4 slices.
