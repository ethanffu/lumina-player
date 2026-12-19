//! Static guards for the Windows single-manifest setup.
//!
//! These tests run on every host target: they check the checked-in manifest
//! XML, resource scripts and suppression wiring so a duplicate RT_MANIFEST or
//! a stale assemblyIdentity version is caught before a Windows build/link.

use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root exists")
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn strip_whitespace(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

#[test]
fn application_manifest_has_required_settings_and_version() {
    let manifest = read("crates/lumina-app/lumina-player.manifest.xml");
    let compact = strip_whitespace(&manifest);
    let package_version = env!("CARGO_PKG_VERSION");
    let expected_version = format!("version=\"{package_version}.0\"");

    assert!(
        compact.contains("manifestVersion=\"1.0\""),
        "manifest must declare manifestVersion 1.0"
    );
    assert!(
        compact.contains("type=\"win32\""),
        "manifest must declare a win32 assembly"
    );
    assert!(
        compact.contains("name=\"io.github.ethanffu.LuminaPlayer\""),
        "manifest must carry the Lumina root assemblyIdentity name"
    );
    assert!(
        compact.contains(&format!("assemblyIdentitytype=\"win32\"name=\"io.github.ethanffu.LuminaPlayer\"{expected_version}processorArchitecture=\"*\"")),
        "manifest root assemblyIdentity version must be <workspace version>.0 (expected {expected_version})"
    );
    for required in [
        "requestedExecutionLevellevel=\"asInvoker\"uiAccess=\"false\"",
        "supportedOSId=\"{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}\"",
        "dpiAwarexmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">true/pm<",
        "dpiAwarenessxmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">PerMonitorV2<",
        "heapTypexmlns=\"http://schemas.microsoft.com/SMI/2020/WindowsSettings\">SegmentHeap<",
        "longPathAwarexmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">true<",
        "activeCodePagexmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">UTF-8<",
        "name=\"Microsoft.Windows.Common-Controls\"",
        "version=\"6.0.0.0\"",
        "publicKeyToken=\"6595b64144ccf1df\"",
    ] {
        assert!(
            compact.contains(required),
            "manifest is missing required setting fragment: {required}"
        );
    }
}

fn manifest_directive_count(rc: &str) -> usize {
    rc.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .filter(|line| {
            let mut parts = line.split_whitespace();
            matches!((parts.next(), parts.next()), (Some(id), Some(ty))
                if id == "1" && (ty == "RT_MANIFEST" || ty == "24"))
        })
        .count()
}

#[test]
fn exactly_one_rt_manifest_is_embedded_by_lumina_app() {
    let assets_rc = read("assets/windows/lumina-player.rc");
    assert_eq!(
        manifest_directive_count(&assets_rc),
        0,
        "assets/windows/lumina-player.rc must not embed RT_MANIFEST; lumina-app embeds it"
    );
    assert!(
        assets_rc.contains("1 ICON") && assets_rc.contains("1 VERSIONINFO"),
        "assets/windows/lumina-player.rc must keep the icon and VERSIONINFO resources"
    );

    let manifest_rc = read("crates/lumina-app/lumina-player-manifest.rc");
    assert_eq!(
        manifest_directive_count(&manifest_rc),
        1,
        "lumina-player-manifest.rc must embed exactly one RT_MANIFEST (ID 1)"
    );
    assert!(
        manifest_rc.contains("\"lumina-player.manifest.xml\""),
        "manifest resource script must reference the application manifest XML"
    );
}

#[test]
fn gpui_manifest_link_is_suppressed_via_local_embed_resource_patch() {
    let cargo_toml = read("Cargo.toml");
    assert!(
        cargo_toml.contains("embed-resource = { path = \"vendor/embed-resource\" }"),
        "root Cargo.toml must patch embed-resource to the vendored minimal fork"
    );
    let cargo_config = read(".cargo/config.toml");
    assert!(
        cargo_config.contains("EMBED_RESOURCE_SKIP_LINK_PACKAGES = \"gpui\""),
        ".cargo/config.toml must suppress GPUI's embedded manifest resource link"
    );
    let patched = read("vendor/embed-resource/src/lib.rs");
    assert!(
        patched.contains("EMBED_RESOURCE_SKIP_LINK_PACKAGES"),
        "vendored embed-resource must implement the skip-link opt-out"
    );
}
