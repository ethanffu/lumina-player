fn main() {
    #[cfg(target_os = "windows")]
    {
        use std::path::PathBuf;

        let manifest_dir = PathBuf::from(
            std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by Cargo"),
        );
        let assets = manifest_dir.join("../../assets/windows");
        let rc_path = assets.join("lumina-player.rc");
        let icon_path = assets.join("lumina-player.ico");

        let manifest_xml_path = manifest_dir.join("lumina-player.manifest.xml");
        let manifest_rc_path = manifest_dir.join("lumina-player-manifest.rc");

        let package_version =
            std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION is set by Cargo");
        let manifest_xml = std::fs::read_to_string(&manifest_xml_path)
            .expect("failed to read Windows application manifest");
        let expected_manifest_version = format!("version=\"{package_version}.0\"");
        assert!(
            manifest_xml.contains(&expected_manifest_version),
            "{} must contain {} to match the workspace version",
            manifest_xml_path.display(),
            expected_manifest_version
        );

        for path in [&rc_path, &icon_path, &manifest_xml_path, &manifest_rc_path] {
            println!("cargo:rerun-if-changed={}", path.display());
        }
        // Icon and VERSIONINFO live in the Rudder-owned asset resource script,
        // which must not declare an RT_MANIFEST.
        embed_resource::compile(rc_path, embed_resource::NONE)
            .manifest_required()
            .expect("failed to embed Windows resources");
        // Single application manifest for lumina-player.exe. GPUI 0.3.0's
        // bundled RT_MANIFEST link is suppressed by the local embed-resource
        // patch configured in .cargo/config.toml; without it, adding this
        // manifest duplicates resource type 24 ID 1 and fails to link with
        // CVTRES CVT1100 / LNK1123.
        embed_resource::compile(manifest_rc_path, embed_resource::NONE)
            .manifest_required()
            .expect("failed to embed Windows application manifest");
    }
}
