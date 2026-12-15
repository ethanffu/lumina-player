//! Pure-Rust audio tag and embedded album artwork extraction via `lofty`.
//!
//! Used by the audio-only view to drive a "now playing" card (cover art,
//! title/artist/album and format badges such as `FLAC · 96kHz · 24-bit`)
//! without any external tools.

use std::path::Path;

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::prelude::{Accessor, ItemKey, TagExt};
use lofty::probe::Probe;

use crate::backend::CoreError;

/// Embedded artwork extracted from an audio file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioArtwork {
    /// Raw image bytes (PNG/JPEG usually).
    pub data: Vec<u8>,
    /// MIME type declared by the tag (`image/jpeg`, `image/png`, ...).
    pub mime: Option<String>,
}

/// Metadata for an audio file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub year: Option<u32>,
    pub genre: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    /// Overall/audio bitrate in kbps.
    pub bitrate_kbps: Option<u32>,
    pub duration_secs: f64,
    /// Human readable format label, e.g. `FLAC`, `MP3`, `M4A`.
    pub format: String,
    pub artwork: Option<AudioArtwork>,
    /// Embedded lyrics text (USLT / LYRICS / ©lyr / APE Lyrics).
    pub lyrics: Option<String>,
}

impl AudioMetadata {
    /// Title, falling back to the file stem when the tag has none.
    pub fn display_title(&self, path: &Path) -> String {
        self.title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Unknown title".to_string())
    }

    /// Compact format/spec badges, e.g. `["FLAC", "96kHz", "24-bit", "Stereo"]`.
    pub fn badges(&self) -> Vec<String> {
        let mut badges = Vec::new();
        if !self.format.is_empty() {
            badges.push(self.format.clone());
        }
        if let Some(rate) = self.sample_rate {
            if rate % 1000 == 0 {
                badges.push(format!("{}kHz", rate / 1000));
            } else {
                badges.push(format!("{:.1}kHz", rate as f64 / 1000.0));
            }
        }
        if let Some(bits) = self.bit_depth {
            badges.push(format!("{bits}-bit"));
        }
        if let Some(channels) = self.channels {
            let label = match channels {
                1 => "Mono".to_string(),
                2 => "Stereo".to_string(),
                n => format!("{n}ch"),
            };
            badges.push(label);
        }
        if let Some(kbps) = self.bitrate_kbps {
            badges.push(format!("{kbps}kbps"));
        }
        badges
    }
}

fn format_label(file_type: Option<FileType>, path: &Path) -> String {
    match file_type {
        Some(FileType::Aac) => "AAC".to_string(),
        Some(FileType::Aiff) => "AIFF".to_string(),
        Some(FileType::Ape) => "APE".to_string(),
        Some(FileType::Flac) => "FLAC".to_string(),
        Some(FileType::Mpeg) => "MP3".to_string(),
        Some(FileType::Mpc) => "MPC".to_string(),
        Some(FileType::Opus) => "Opus".to_string(),
        Some(FileType::Vorbis) => "OGG Vorbis".to_string(),
        Some(FileType::Speex) => "Speex".to_string(),
        Some(FileType::Wav) => "WAV".to_string(),
        Some(FileType::WavPack) => "WavPack".to_string(),
        Some(FileType::Mp4) => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("m4a")
                .to_ascii_uppercase();
            if ext == "MP4" {
                "MP4 Audio".to_string()
            } else {
                ext
            }
        }
        Some(FileType::Custom(name)) => name.to_string(),
        _ => path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_uppercase())
            .unwrap_or_else(|| "Audio".to_string()),
    }
}

fn clean_string(value: Option<std::borrow::Cow<'_, str>>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Extract tags, audio properties and embedded artwork from `path`.
pub fn extract_audio_metadata(path: &Path) -> Result<AudioMetadata, CoreError> {
    let tagged = Probe::open(path)
        .map_err(|err| CoreError::Metadata(format!("failed to open {}: {err}", path.display())))?
        .read()
        .map_err(|err| CoreError::Metadata(format!("failed to read {}: {err}", path.display())))?;

    let format = format_label(Some(tagged.file_type()), path);
    let properties = tagged.properties();

    let mut metadata = AudioMetadata {
        sample_rate: properties.sample_rate(),
        bit_depth: properties.bit_depth(),
        channels: properties.channels(),
        bitrate_kbps: properties
            .overall_bitrate()
            .or_else(|| properties.audio_bitrate()),
        duration_secs: properties.duration().as_secs_f64(),
        format,
        ..AudioMetadata::default()
    };

    // Prefer the format's primary tag, but fall back to any other tag present
    // (for example ID3v1 when ID3v2 is absent).
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    if let Some(tag) = tag {
        metadata.title = clean_string(tag.title());
        metadata.artist = clean_string(tag.artist());
        metadata.album = clean_string(tag.album());
        metadata.album_artist = clean_string(
            tag.get_string(&ItemKey::AlbumArtist)
                .map(std::borrow::Cow::Borrowed),
        );
        metadata.track_number = tag.track();
        metadata.year = tag.year();
        metadata.genre = clean_string(tag.genre());
        metadata.lyrics = clean_string(
            tag.get_string(&ItemKey::Lyrics)
                .map(std::borrow::Cow::Borrowed),
        );

        let pictures = tag.pictures();
        let preferred = pictures
            .iter()
            .find(|picture| picture.pic_type() == PictureType::CoverFront)
            .or_else(|| pictures.first());
        if let Some(picture) = preferred {
            let data = picture.data();
            if !data.is_empty() {
                metadata.artwork = Some(AudioArtwork {
                    data: data.to_vec(),
                    mime: picture.mime_type().map(|mime| mime.as_str().to_string()),
                });
            }
        }
    }

    Ok(metadata)
}

/// Try to extract embedded artwork only (lighter helper for callers that do
/// not need the text tags).
pub fn extract_artwork(path: &Path) -> Result<Option<AudioArtwork>, CoreError> {
    Ok(extract_audio_metadata(path)?.artwork)
}

/// Injection of tags into a file, used by tests and by future "edit tags"
/// features. Kept public so integration crates can build synthetic fixtures.
pub fn write_tags_for_test(
    path: &Path,
    title: Option<&str>,
    artist: Option<&str>,
    album: Option<&str>,
    artwork: Option<(&[u8], &str)>,
) -> Result<(), CoreError> {
    use lofty::tag::{Tag, TagType};

    let file_type = FileType::from_path(path).unwrap_or(FileType::Wav);
    let tag_type = match file_type {
        FileType::Flac | FileType::Opus | FileType::Vorbis | FileType::Speex => {
            TagType::VorbisComments
        }
        FileType::Mp4 => TagType::Mp4Ilst,
        _ => TagType::Id3v2,
    };
    let mut tag = Tag::new(tag_type);
    if let Some(title) = title {
        tag.set_title(title.to_string());
    }
    if let Some(artist) = artist {
        tag.set_artist(artist.to_string());
    }
    if let Some(album) = album {
        tag.set_album(album.to_string());
    }
    if let Some((data, mime)) = artwork {
        let mime_type = lofty::picture::MimeType::from_str(mime);
        tag.push_picture(lofty::picture::Picture::new_unchecked(
            PictureType::CoverFront,
            Some(mime_type),
            None,
            data.to_vec(),
        ));
    }
    tag.save_to_path(path, WriteOptions::default())
        .map_err(|err| CoreError::Metadata(format!("failed to write tags: {err}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a valid 16-bit mono PCM WAV file with 0.25 seconds of silence.
    fn silent_wav(path: &Path, sample_rate: u32, channels: u16, seconds: f32) {
        let bits_per_sample = 16u16;
        let frames = (sample_rate as f32 * seconds) as u32;
        let data_len = frames * channels as u32 * (bits_per_sample as u32 / 8);
        let byte_rate = sample_rate * channels as u32 * (bits_per_sample as u32 / 8);
        let block_align = channels * (bits_per_sample / 8);
        let mut bytes = Vec::with_capacity(44 + data_len as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&byte_rate.to_le_bytes());
        bytes.extend_from_slice(&block_align.to_le_bytes());
        bytes.extend_from_slice(&bits_per_sample.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        bytes.resize(44 + data_len as usize, 0);
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn reads_lossless_properties_and_tags() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.wav");
        silent_wav(&path, 48_000, 2, 0.5);
        let fake_png = b"\x89PNG\r\n\x1a\n-fake-album-art-bytes".to_vec();
        write_tags_for_test(
            &path,
            Some("Lumina Theme"),
            Some("Ethan & Friends"),
            Some("Night Drive"),
            Some((&fake_png, "image/png")),
        )
        .unwrap();

        let metadata = extract_audio_metadata(&path).unwrap();
        assert_eq!(metadata.format, "WAV");
        assert_eq!(metadata.title.as_deref(), Some("Lumina Theme"));
        assert_eq!(metadata.artist.as_deref(), Some("Ethan & Friends"));
        assert_eq!(metadata.album.as_deref(), Some("Night Drive"));
        assert_eq!(metadata.sample_rate, Some(48_000));
        assert_eq!(metadata.bit_depth, Some(16));
        assert_eq!(metadata.channels, Some(2));
        assert!((metadata.duration_secs - 0.5).abs() < 0.01);
        let artwork = metadata.artwork.as_ref().expect("embedded artwork");
        assert_eq!(artwork.data, fake_png);
        assert_eq!(artwork.mime.as_deref(), Some("image/png"));
        assert_eq!(metadata.display_title(&path), "Lumina Theme");

        let badges = metadata.badges();
        assert!(badges.contains(&"WAV".to_string()));
        assert!(badges.contains(&"48kHz".to_string()));
        assert!(badges.contains(&"16-bit".to_string()));
        assert!(badges.contains(&"Stereo".to_string()));
    }

    #[test]
    fn extracts_embedded_lyrics_from_tags() {
        use lofty::tag::{Tag, TagType};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lyrics.wav");
        silent_wav(&path, 44_100, 1, 0.25);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Lyrics Song".to_string());
        assert!(tag.insert_text(ItemKey::Lyrics, "[00:01.00]Hello".to_string()));
        tag.save_to_path(&path, WriteOptions::default()).unwrap();

        let metadata = extract_audio_metadata(&path).unwrap();
        assert_eq!(metadata.title.as_deref(), Some("Lyrics Song"));
        assert_eq!(metadata.lyrics.as_deref(), Some("[00:01.00]Hello"));
    }

    #[test]
    fn untagged_file_falls_back_to_file_stem_and_no_artwork() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("My Recording.wav");
        silent_wav(&path, 44_100, 1, 0.25);

        let metadata = extract_audio_metadata(&path).unwrap();
        assert_eq!(metadata.title, None);
        assert_eq!(metadata.artist, None);
        assert_eq!(metadata.artwork, None);
        assert_eq!(metadata.display_title(&path), "My Recording");
        assert_eq!(metadata.channels, Some(1));
        let badges = metadata.badges();
        assert!(badges.contains(&"44.1kHz".to_string()));
        assert!(badges.contains(&"Mono".to_string()));
        assert!(extract_artwork(&path).unwrap().is_none());
    }

    #[test]
    fn missing_or_garbage_file_returns_metadata_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = extract_audio_metadata(&dir.path().join("missing.mp3")).unwrap_err();
        assert!(matches!(err, CoreError::Metadata(_)));

        let garbage = dir.path().join("garbage.flac");
        std::fs::write(&garbage, b"this is definitely not a flac file").unwrap();
        let err = extract_audio_metadata(&garbage).unwrap_err();
        assert!(matches!(err, CoreError::Metadata(_)));
    }
}
