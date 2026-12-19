# Local patch: embed-resource 3.0.12

This directory is a minimal copy of the `embed-resource` 3.0.12 crate from
crates.io (`sha256 6168487b5e7eb2673e6efe1200b1848016e436a6ca0b8031bf04bd9d493a249f`,
MIT licensed; see `LICENSE`), patched locally so Lumina can embed a single
Windows application manifest.

## Why

GPUI 0.3.0's `windows-manifest` feature is force-enabled by transitive default
features (`gpui-component`, `gpui-base`, `gpui-kit-assets`, `gpui_platform`,
`gpui_platform_windows`), so workspace `default-features = false` cannot
disable it. GPUI's build script calls `embed_resource::compile` for its own
`resources/windows/gpui.rc`, which links its `gpui.lib` resource library into
downstream binaries. Adding a second `RT_MANIFEST` in `lumina-app/build.rs`
then fails at link time with `CVTRES` `CVT1100` ("duplicate resource
type:MANIFEST name:1 language:0x0409") and `LNK1123`.

## Patch

`compile`, `compile_for`, `compile_for_tests`, `compile_for_benchmarks`,
`compile_for_examples`, `compile_for_cdylib` and `compile_for_everything`
return `CompilationResult::Ok` without emitting compile/link directives when the
calling package name (`CARGO_PKG_NAME` seen by the build script) appears in the
comma-separated `EMBED_RESOURCE_SKIP_LINK_PACKAGES` environment variable.
`.cargo/config.toml` sets `EMBED_RESOURCE_SKIP_LINK_PACKAGES = "gpui"` so
GPUI's resource link is suppressed while `lumina-app`'s build script still
embeds `assets/windows/lumina-player.rc` (icon and `VERSIONINFO`) plus
`crates/lumina-app/lumina-player-manifest.rc` (the single
`RT_MANIFEST`). Root `Cargo.toml` wires the fork via
`[patch.crates-io] embed-resource = { path = "vendor/embed-resource" }`.

## Maintenance / rollback

When updating `embed-resource`, copy the new crate version under
`vendor/embed-resource/`, reapply the `package_matches_skip_list` /
`skip_link_for_package` guards at the start of the public compile functions,
update this note, and refresh `Cargo.lock`. To roll back, remove this
directory, the `[patch.crates-io]` entry, `.cargo/config.toml`, the manifest
RC/XML and build-script manifest compile, and restore `Cargo.lock`.
