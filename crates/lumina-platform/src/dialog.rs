//! Native file dialogs via `rfd` (xdg-desktop-portal on Wayland/Linux, native
//! panels on Windows/macOS). No GTK dependency is pulled in.

#[cfg(not(target_env = "ohos"))]
use std::path::PathBuf;

#[cfg(not(target_env = "ohos"))]
use lumina_core::{MEDIA_EXTENSIONS, PLAYLIST_EXTENSIONS, SUBTITLE_EXTENSIONS};

/// Localized titles and file-filter names for native dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogLabels {
    pub open_media: String,
    pub open_folder: String,
    pub choose_folder: String,
    pub load_external_subtitle: String,
    pub load_lyrics: String,
    pub load_danmaku: String,
    pub import_playlist: String,
    pub export_playlist: String,
    pub import_shaders: String,
    pub choose_cover_art: String,
    pub media_files_filter: String,
    pub all_files_filter: String,
    pub subtitle_files_filter: String,
    pub lyrics_files_filter: String,
    pub danmaku_files_filter: String,
    pub playlist_files_filter: String,
    pub m3u_playlist_filter: String,
    pub glsl_shaders_filter: String,
    pub images_filter: String,
    pub export_bookmarks: String,
    pub bookmark_export_tsv_filter: String,
    pub bookmark_export_csv_filter: String,
    pub bookmark_export_markdown_filter: String,
}

impl Default for DialogLabels {
    fn default() -> Self {
        Self {
            open_media: "Open Media".to_string(),
            open_folder: "Open Folder".to_string(),
            choose_folder: "Choose Folder".to_string(),
            load_external_subtitle: "Load External Subtitle".to_string(),
            load_lyrics: "Load Lyrics".to_string(),
            load_danmaku: "Load Danmaku".to_string(),
            import_playlist: "Import Playlist".to_string(),
            export_playlist: "Export Playlist".to_string(),
            import_shaders: "Import GLSL Shaders".to_string(),
            choose_cover_art: "Choose Cover Art".to_string(),
            media_files_filter: "Media files".to_string(),
            all_files_filter: "All files".to_string(),
            subtitle_files_filter: "Subtitle files".to_string(),
            lyrics_files_filter: "Lyrics files".to_string(),
            danmaku_files_filter: "Danmaku files".to_string(),
            playlist_files_filter: "Playlist files".to_string(),
            m3u_playlist_filter: "M3U playlist".to_string(),
            glsl_shaders_filter: "GLSL shaders".to_string(),
            images_filter: "Images".to_string(),
            export_bookmarks: "Export Bookmarks".to_string(),
            bookmark_export_tsv_filter: "Anki TSV".to_string(),
            bookmark_export_csv_filter: "CSV".to_string(),
            bookmark_export_markdown_filter: "Markdown".to_string(),
        }
    }
}

/// Pick one or more media files. Returns `None` when cancelled.
#[cfg(not(target_env = "ohos"))]
pub async fn pick_media_files(labels: &DialogLabels) -> Option<Vec<PathBuf>> {
    let files = rfd::AsyncFileDialog::new()
        .set_title(&labels.open_media)
        .add_filter(&labels.media_files_filter, MEDIA_EXTENSIONS)
        .add_filter(&labels.all_files_filter, &["*"])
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
#[cfg(not(target_env = "ohos"))]
pub async fn pick_media_file(labels: &DialogLabels) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title(&labels.open_media)
        .add_filter(&labels.media_files_filter, MEDIA_EXTENSIONS)
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Pick a folder containing media files. Returns `None` when cancelled.
#[cfg(not(target_env = "ohos"))]
pub async fn pick_media_folder(labels: &DialogLabels) -> Option<PathBuf> {
    let folder = rfd::AsyncFileDialog::new()
        .set_title(&labels.open_folder)
        .pick_folder()
        .await?;
    Some(folder.path().to_path_buf())
}

/// Pick an arbitrary folder (e.g. the screenshot destination directory).
/// Returns `None` when cancelled.
#[cfg(not(target_env = "ohos"))]
pub async fn pick_folder(labels: &DialogLabels) -> Option<PathBuf> {
    let folder = rfd::AsyncFileDialog::new()
        .set_title(&labels.choose_folder)
        .pick_folder()
        .await?;
    Some(folder.path().to_path_buf())
}

/// Pick an external subtitle file. Returns `None` when cancelled.
#[cfg(not(target_env = "ohos"))]
pub async fn pick_subtitle_file(labels: &DialogLabels) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title(&labels.load_external_subtitle)
        .add_filter(&labels.subtitle_files_filter, SUBTITLE_EXTENSIONS)
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Pick a lyrics file (`.lrc` / `.txt`). Returns `None` when cancelled.
#[cfg(not(target_env = "ohos"))]
pub async fn pick_lyrics_file(labels: &DialogLabels) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title(&labels.load_lyrics)
        .add_filter(&labels.lyrics_files_filter, &["lrc", "txt"])
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

// --- Video Crop, Export & Danmaku ---
/// Pick a local danmaku file (`.xml` / `.json`). Returns `None` when cancelled.
#[cfg(not(target_env = "ohos"))]
pub async fn pick_danmaku_file(labels: &DialogLabels) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title(&labels.load_danmaku)
        .add_filter(&labels.danmaku_files_filter, &["xml", "json"])
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Pick an M3U/M3U8 playlist file. Returns `None` when cancelled.
#[cfg(not(target_env = "ohos"))]
pub async fn pick_playlist_file(labels: &DialogLabels) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title(&labels.import_playlist)
        .add_filter(&labels.playlist_files_filter, PLAYLIST_EXTENSIONS)
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Choose a destination for exporting bookmarks in the selected format.
#[cfg(not(target_env = "ohos"))]
pub async fn save_bookmark_export_file(
    default_name: &str,
    format: lumina_core::BookmarkExportFormat,
    labels: &DialogLabels,
) -> Option<PathBuf> {
    let extension = format.extension();
    let format_filter = match format {
        lumina_core::BookmarkExportFormat::AnkiTsv => &labels.bookmark_export_tsv_filter,
        lumina_core::BookmarkExportFormat::Csv => &labels.bookmark_export_csv_filter,
        lumina_core::BookmarkExportFormat::Markdown => &labels.bookmark_export_markdown_filter,
    };
    let file = rfd::AsyncFileDialog::new()
        .set_title(&labels.export_bookmarks)
        .set_file_name(default_name)
        .add_filter(format_filter, &[extension])
        .add_filter(&labels.all_files_filter, &["*"])
        .save_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Choose a destination for exporting the current queue as an M3U playlist.
#[cfg(not(target_env = "ohos"))]
pub async fn save_playlist_file(default_name: &str, labels: &DialogLabels) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title(&labels.export_playlist)
        .set_file_name(default_name)
        .add_filter(&labels.m3u_playlist_filter, PLAYLIST_EXTENSIONS)
        .add_filter(&labels.all_files_filter, &["*"])
        .save_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Pick one or more GLSL shader / hook files. Returns `None` when cancelled.
#[cfg(not(target_env = "ohos"))]
pub async fn pick_shader_files(labels: &DialogLabels) -> Option<Vec<PathBuf>> {
    let files = rfd::AsyncFileDialog::new()
        .set_title(&labels.import_shaders)
        .add_filter(&labels.glsl_shaders_filter, &["glsl", "hook"])
        .add_filter(&labels.all_files_filter, &["*"])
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
#[cfg(not(target_env = "ohos"))]
pub async fn pick_cover_image(labels: &DialogLabels) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title(&labels.choose_cover_art)
        .add_filter(
            &labels.images_filter,
            &["png", "jpg", "jpeg", "webp", "gif"],
        )
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Blocking convenience wrappers (used from CLI utilities and tests).
#[cfg(not(target_env = "ohos"))]
pub fn pick_media_files_blocking(labels: &DialogLabels) -> Option<Vec<PathBuf>> {
    let files = rfd::FileDialog::new()
        .set_title(&labels.open_media)
        .add_filter(&labels.media_files_filter, MEDIA_EXTENSIONS)
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_files()?;
    Some(files)
}

/// Blocking external subtitle picker.
#[cfg(not(target_env = "ohos"))]
pub fn pick_subtitle_file_blocking(labels: &DialogLabels) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(&labels.load_external_subtitle)
        .add_filter(&labels.subtitle_files_filter, SUBTITLE_EXTENSIONS)
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_file()
}

/// Blocking lyrics file picker.
#[cfg(not(target_env = "ohos"))]
pub fn pick_lyrics_file_blocking(labels: &DialogLabels) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(&labels.load_lyrics)
        .add_filter(&labels.lyrics_files_filter, &["lrc", "txt"])
        .add_filter(&labels.all_files_filter, &["*"])
        .pick_file()
}

// HarmonyOS NEXT has no native `rfd` backend; these stubs keep the public
// dialog API available and report a cancelled dialog until a HAP-safe picker
// is wired in.
#[cfg(target_env = "ohos")]
mod ohos_stubs {
    use std::path::PathBuf;

    use super::DialogLabels;

    macro_rules! cancelled {
        () => {{
            tracing::warn!("native file dialogs are not supported on HarmonyOS NEXT");
            None
        }};
    }

    /// Pick one or more media files. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_media_files(_labels: &DialogLabels) -> Option<Vec<PathBuf>> {
        cancelled!()
    }

    /// Pick one media file. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_media_file(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Pick a folder containing media files. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_media_folder(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Pick an arbitrary folder. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_folder(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Pick an external subtitle file. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_subtitle_file(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Pick a lyrics file. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_lyrics_file(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Pick a local danmaku file. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_danmaku_file(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Pick an M3U/M3U8 playlist file. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_playlist_file(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Choose a bookmark export destination. Always returns `None` on HarmonyOS NEXT.
    pub async fn save_bookmark_export_file(
        _default_name: &str,
        _format: lumina_core::BookmarkExportFormat,
        _labels: &DialogLabels,
    ) -> Option<PathBuf> {
        cancelled!()
    }

    /// Choose a playlist export destination. Always returns `None` on HarmonyOS NEXT.
    pub async fn save_playlist_file(
        _default_name: &str,
        _labels: &DialogLabels,
    ) -> Option<PathBuf> {
        cancelled!()
    }

    /// Pick one or more GLSL shader files. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_shader_files(_labels: &DialogLabels) -> Option<Vec<PathBuf>> {
        cancelled!()
    }

    /// Pick a replacement cover image. Always returns `None` on HarmonyOS NEXT.
    pub async fn pick_cover_image(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Blocking media picker. Always returns `None` on HarmonyOS NEXT.
    pub fn pick_media_files_blocking(_labels: &DialogLabels) -> Option<Vec<PathBuf>> {
        cancelled!()
    }

    /// Blocking subtitle picker. Always returns `None` on HarmonyOS NEXT.
    pub fn pick_subtitle_file_blocking(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }

    /// Blocking lyrics picker. Always returns `None` on HarmonyOS NEXT.
    pub fn pick_lyrics_file_blocking(_labels: &DialogLabels) -> Option<PathBuf> {
        cancelled!()
    }
}

#[cfg(target_env = "ohos")]
pub use ohos_stubs::{
    pick_cover_image, pick_danmaku_file, pick_folder, pick_lyrics_file, pick_lyrics_file_blocking,
    pick_media_file, pick_media_files, pick_media_files_blocking, pick_media_folder,
    pick_playlist_file, pick_shader_files, pick_subtitle_file, pick_subtitle_file_blocking,
    save_bookmark_export_file, save_playlist_file,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_dialog_labels_are_non_empty() {
        let labels = DialogLabels::default();
        for value in [
            &labels.open_media,
            &labels.open_folder,
            &labels.choose_folder,
            &labels.load_external_subtitle,
            &labels.load_lyrics,
            &labels.load_danmaku,
            &labels.import_playlist,
            &labels.export_playlist,
            &labels.import_shaders,
            &labels.choose_cover_art,
            &labels.media_files_filter,
            &labels.all_files_filter,
            &labels.subtitle_files_filter,
            &labels.lyrics_files_filter,
            &labels.danmaku_files_filter,
            &labels.playlist_files_filter,
            &labels.m3u_playlist_filter,
            &labels.glsl_shaders_filter,
            &labels.images_filter,
            &labels.export_bookmarks,
            &labels.bookmark_export_tsv_filter,
            &labels.bookmark_export_csv_filter,
            &labels.bookmark_export_markdown_filter,
        ] {
            assert!(!value.trim().is_empty());
        }
    }
}
