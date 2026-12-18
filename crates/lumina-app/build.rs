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
        for path in [&rc_path, &icon_path] {
            println!("cargo:rerun-if-changed={}", path.display());
        }
        embed_resource::compile(rc_path, embed_resource::NONE)
            .manifest_required()
            .expect("failed to embed Windows resources");
    }
}
