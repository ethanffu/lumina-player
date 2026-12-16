//! Native file dialogs via `rfd` (xdg-desktop-portal on Wayland/Linux, native
//! panels on Windows/macOS). No GTK dependency is pulled in.

use std::path::PathBuf;

use lumina_core::{MEDIA_EXTENSIONS, PLAYLIST_EXTENSIONS, SUBTITLE_EXTENSIONS};

/// Pick one or more media files. Returns `None` when cancelled.
pub async fn pick_media_files() -> Option<Vec<PathBuf>> {
    let files = rfd::AsyncFileDialog::new()
        .set_title("Open Media")
        .add_filter("Media files", MEDIA_EXTENSIONS)
        .add_filter("All files", &["*"])
        .pick_files()
        .await?;
    Some(
        files
            .into_iter()
            .map(|handle| handle.path().to_path_buf())
            .collect(),
    )
}

/// Pick one media file. Returns `None` when cancelled.
pub async fn pick_media_file() -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Open Media")
        .add_filter("Media files", MEDIA_EXTENSIONS)
        .add_filter("All files", &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Pick a folder containing media files. Returns `None` when cancelled.
pub async fn pick_media_folder() -> Option<PathBuf> {
    let folder = rfd::AsyncFileDialog::new()
        .set_title("Open Folder")
        .pick_folder()
        .await?;
    Some(folder.path().to_path_buf())
}

/// Pick an arbitrary folder (e.g. the screenshot destination directory).
/// Returns `None` when cancelled.
pub async fn pick_folder() -> Option<PathBuf> {
    let folder = rfd::AsyncFileDialog::new()
        .set_title("Choose Folder")
        .pick_folder()
        .await?;
    Some(folder.path().to_path_buf())
}

/// Pick an external subtitle file. Returns `None` when cancelled.
pub async fn pick_subtitle_file() -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Load External Subtitle")
        .add_filter("Subtitle files", SUBTITLE_EXTENSIONS)
        .add_filter("All files", &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Pick a lyrics file (`.lrc` / `.txt`). Returns `None` when cancelled.
pub async fn pick_lyrics_file() -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Load Lyrics")
        .add_filter("Lyrics files", &["lrc", "txt"])
        .add_filter("All files", &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

// --- Video Crop, Export & Danmaku ---
/// Pick a local danmaku file (`.xml` / `.json`). Returns `None` when cancelled.
pub async fn pick_danmaku_file() -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Load Danmaku")
        .add_filter("Danmaku files", &["xml", "json"])
        .add_filter("All files", &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Pick an M3U/M3U8 playlist file. Returns `None` when cancelled.
pub async fn pick_playlist_file() -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Import Playlist")
        .add_filter("Playlist files", PLAYLIST_EXTENSIONS)
        .add_filter("All files", &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Choose a destination for exporting the current queue as an M3U playlist.
pub async fn save_playlist_file(default_name: &str) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Export Playlist")
        .set_file_name(default_name)
        .add_filter("M3U playlist", PLAYLIST_EXTENSIONS)
        .add_filter("All files", &["*"])
        .save_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Pick one or more GLSL shader / hook files. Returns `None` when cancelled.
pub async fn pick_shader_files() -> Option<Vec<PathBuf>> {
    let files = rfd::AsyncFileDialog::new()
        .set_title("Import GLSL Shaders")
        .add_filter("GLSL shaders", &["glsl", "hook"])
        .add_filter("All files", &["*"])
        .pick_files()
        .await?;
    Some(
        files
            .into_iter()
            .map(|handle| handle.path().to_path_buf())
            .collect(),
    )
}

// --- Audio Visuals, Tags & Groups ---

/// Pick a replacement cover image for the audio tag editor. Returns `None`
/// when cancelled.
pub async fn pick_cover_image() -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Choose Cover Art")
        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
        .add_filter("All files", &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Blocking convenience wrappers (used from CLI utilities and tests).
pub fn pick_media_files_blocking() -> Option<Vec<PathBuf>> {
    let files = rfd::FileDialog::new()
        .set_title("Open Media")
        .add_filter("Media files", MEDIA_EXTENSIONS)
        .add_filter("All files", &["*"])
        .pick_files()?;
    Some(files)
}

/// Blocking external subtitle picker.
pub fn pick_subtitle_file_blocking() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Load External Subtitle")
        .add_filter("Subtitle files", SUBTITLE_EXTENSIONS)
        .add_filter("All files", &["*"])
        .pick_file()
}

/// Blocking lyrics file picker.
pub fn pick_lyrics_file_blocking() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Load Lyrics")
        .add_filter("Lyrics files", &["lrc", "txt"])
        .add_filter("All files", &["*"])
        .pick_file()
}
