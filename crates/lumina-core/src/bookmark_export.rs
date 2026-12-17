//! Bookmark export helpers for Anki TSV, RFC 4180 CSV and Markdown.
//!
//! Exporters are pure Rust and operate on the absolute bookmark timestamps
//! stored in SQLite (`position_secs` / `end_secs`). File output uses a sibling
//! temporary file plus atomic rename so a failed save never truncates or
//! leaves a partially written export behind.

use std::fmt;
use std::io::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::backend::{CoreError, format_duration};
use crate::storage::Bookmark;

/// Anki tag attached to every exported bookmark row.
pub const BOOKMARK_EXPORT_TAG: &str = "lumina-player";

/// Output format for bookmark exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookmarkExportFormat {
    /// Anki-importable tab-separated `Front`, `Back`, `Tags` rows with header directives.
    AnkiTsv,
    /// RFC 4180 CSV with a header row.
    Csv,
    /// Markdown list with a media heading and timestamped bullets.
    Markdown,
}

impl BookmarkExportFormat {
    pub const ALL: [Self; 3] = [Self::AnkiTsv, Self::Csv, Self::Markdown];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AnkiTsv => "anki_tsv",
            Self::Csv => "csv",
            Self::Markdown => "markdown",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::AnkiTsv => "tsv",
            Self::Csv => "csv",
            Self::Markdown => "md",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AnkiTsv => "Anki TSV",
            Self::Csv => "CSV",
            Self::Markdown => "Markdown",
        }
    }
}

impl fmt::Display for BookmarkExportFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn export_media_title(media_title: &str) -> String {
    let title = media_title.trim();
    if title.is_empty() {
        "Untitled Media".to_string()
    } else {
        title.to_string()
    }
}

/// Human-readable timestamp or A-B range in absolute media coordinates.
fn bookmark_time_label(bookmark: &Bookmark) -> String {
    let start = format_duration(bookmark.position_secs);
    match bookmark.end_secs.filter(|end| end.is_finite()) {
        Some(end) => format!("{start} - {}", format_duration(end)),
        None => start,
    }
}

/// HTML-escape a cell for Anki's `#html:true` importer, replacing embedded tabs
/// and line breaks with `<br>` for single-line TSV output. CRLF is treated as
/// one break.
fn sanitize_tsv_cell(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("<br>");
            }
            '\n' | '\t' => out.push_str("<br>"),
            other => out.push(other),
        }
    }
    out
}

/// Anki treats lines beginning with `#` as directives/comments, so protect a
/// data row whose first cell starts with `#` by emitting the HTML entity.
fn protect_tsv_row_start(cell: &mut String) {
    if cell.starts_with('#') {
        cell.replace_range(..1, "&#35;");
    }
}

fn export_anki_tsv(media_title: &str, bookmarks: &[Bookmark]) -> String {
    let title = export_media_title(media_title);
    let mut out = String::from("#separator:tab\n#html:true\n#columns:Front\tBack\tTags\n");
    for bookmark in bookmarks {
        let front = format!("{title} — {}", bookmark_time_label(bookmark));
        let mut back_parts = Vec::new();
        if !bookmark.label.trim().is_empty() {
            back_parts.push(bookmark.label.trim());
        }
        if !bookmark.note.trim().is_empty() {
            back_parts.push(bookmark.note.trim());
        }
        let back = back_parts.join("\n");
        let mut front = sanitize_tsv_cell(&front);
        protect_tsv_row_start(&mut front);
        out.push_str(&front);
        out.push('\t');
        out.push_str(&sanitize_tsv_cell(&back));
        out.push('\t');
        out.push_str(BOOKMARK_EXPORT_TAG);
        out.push('\n');
    }
    out
}

/// Escape one CSV field according to RFC 4180.
fn csv_field(value: &str) -> String {
    if value.contains(['"', ',', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn csv_row(fields: &[String]) -> String {
    let mut row = fields
        .iter()
        .map(|field| csv_field(field))
        .collect::<Vec<_>>()
        .join(",");
    row.push_str("\r\n");
    row
}

fn export_csv(media_title: &str, bookmarks: &[Bookmark]) -> String {
    let title = export_media_title(media_title);
    let mut out = csv_row(&[
        "media_title".into(),
        "position_secs".into(),
        "end_secs".into(),
        "label".into(),
        "note".into(),
    ]);
    for bookmark in bookmarks {
        let end = bookmark
            .end_secs
            .filter(|end| end.is_finite())
            .map(|end| end.to_string())
            .unwrap_or_default();
        out.push_str(&csv_row(&[
            title.clone(),
            bookmark.position_secs.to_string(),
            end,
            bookmark.label.clone(),
            bookmark.note.clone(),
        ]));
    }
    out
}

fn markdown_inline(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn export_markdown(media_title: &str, bookmarks: &[Bookmark]) -> String {
    let title = export_media_title(media_title);
    let mut out = format!("# {}\n", markdown_inline(&title));
    if bookmarks.is_empty() {
        return out;
    }
    out.push('\n');
    for bookmark in bookmarks {
        let range = bookmark_time_label(bookmark);
        let label = markdown_inline(bookmark.label.trim());
        if label.is_empty() {
            out.push_str(&format!("- **{range}**\n"));
        } else {
            out.push_str(&format!("- **{range}** — {label}\n"));
        }
        let note = bookmark.note.trim();
        if !note.is_empty() {
            for (index, line) in note.lines().enumerate() {
                if index == 0 {
                    out.push_str("  - ");
                } else {
                    out.push_str("    ");
                }
                out.push_str(line.trim_end());
                out.push('\n');
            }
        }
    }
    out
}

/// Render bookmarks in the requested export format.
///
/// Bookmark positions are exported as stored (absolute media coordinates),
/// with no track-relative rebasing.
pub fn export_bookmarks(
    format: BookmarkExportFormat,
    media_title: &str,
    bookmarks: &[Bookmark],
) -> String {
    match format {
        BookmarkExportFormat::AnkiTsv => export_anki_tsv(media_title, bookmarks),
        BookmarkExportFormat::Csv => export_csv(media_title, bookmarks),
        BookmarkExportFormat::Markdown => export_markdown(media_title, bookmarks),
    }
}

/// Suggested default filename for a bookmark export.
pub fn bookmark_export_file_name(media_title: &str, format: BookmarkExportFormat) -> String {
    let mut stem = String::new();
    let mut previous_dash = false;
    for ch in media_title.trim().chars().take(64) {
        if ch.is_alphanumeric() {
            stem.push(ch);
            previous_dash = false;
        } else if !previous_dash && !stem.is_empty() {
            stem.push('-');
            previous_dash = true;
        }
    }
    let stem = stem.trim_matches('-');
    if stem.is_empty() {
        format!("bookmarks.{}", format.extension())
    } else {
        format!("{stem}-bookmarks.{}", format.extension())
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|err| CoreError::Io(err.error))?;
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

/// Atomically write a bookmark export to `path`.
pub fn save_bookmark_export(
    path: &Path,
    format: BookmarkExportFormat,
    media_title: &str,
    bookmarks: &[Bookmark],
) -> Result<(), CoreError> {
    let content = export_bookmarks(format, media_title, bookmarks);
    write_atomic(path, content.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bookmark(position_secs: f64, end_secs: Option<f64>, label: &str, note: &str) -> Bookmark {
        Bookmark {
            id: 1,
            uri: "file:///tmp/movie.mkv".into(),
            position_secs,
            label: label.into(),
            created_at: 0,
            end_secs,
            note: note.into(),
        }
    }

    #[test]
    fn anki_tsv_exports_points_segments_and_sanitizes_controls() {
        let bookmarks = vec![
            bookmark(12.0, None, "Opening\tHook", "First line\nSecond line"),
            bookmark(65.0, Some(90.0), "Chorus", ""),
        ];
        let tsv = export_bookmarks(
            BookmarkExportFormat::AnkiTsv,
            "My\tMovie\r\nTitle",
            &bookmarks,
        );
        assert!(tsv.ends_with('\n'));
        assert_eq!(
            tsv,
            "#separator:tab\n\
             #html:true\n\
             #columns:Front\tBack\tTags\n\
             My<br>Movie<br>Title — 0:12\tOpening<br>Hook<br>First line<br>Second line\tlumina-player\n\
             My<br>Movie<br>Title — 1:05 - 1:30\tChorus\tlumina-player\n"
        );

        let lines: Vec<&str> = tsv.lines().collect();
        assert_eq!(
            &lines[..3],
            &["#separator:tab", "#html:true", "#columns:Front\tBack\tTags"]
        );
        let data_lines = &lines[3..];
        assert_eq!(data_lines.len(), bookmarks.len());
        assert!(data_lines.iter().all(|line| !line.starts_with('#')));
        for line in data_lines {
            let cells: Vec<&str> = line.split('\t').collect();
            assert_eq!(cells.len(), 3);
            assert_eq!(cells[2], BOOKMARK_EXPORT_TAG);
        }
        assert_eq!(
            data_lines[0].split('\t').collect::<Vec<_>>(),
            vec![
                "My<br>Movie<br>Title — 0:12",
                "Opening<br>Hook<br>First line<br>Second line",
                BOOKMARK_EXPORT_TAG,
            ]
        );
        assert_eq!(
            data_lines[1].split('\t').collect::<Vec<_>>(),
            vec![
                "My<br>Movie<br>Title — 1:05 - 1:30",
                "Chorus",
                BOOKMARK_EXPORT_TAG,
            ]
        );
        assert!(!tsv.lines().skip(3).any(|line| line == "Front\tBack\tTags"));
    }

    #[test]
    fn anki_tsv_escapes_html_and_protects_leading_hash_rows() {
        let bookmarks = vec![
            bookmark(
                12.0,
                None,
                "vector<int> & \"quotes\"",
                "a < b & c > d\tnext\nline",
            ),
            bookmark(65.0, Some(90.0), "plain", ""),
        ];
        let tsv = export_bookmarks(
            BookmarkExportFormat::AnkiTsv,
            "#1 Hit <Live> & More",
            &bookmarks,
        );
        assert_eq!(
            tsv,
            "#separator:tab\n\
             #html:true\n\
             #columns:Front\tBack\tTags\n\
             &#35;1 Hit &lt;Live&gt; &amp; More — 0:12\tvector&lt;int&gt; &amp; \"quotes\"<br>a &lt; b &amp; c &gt; d<br>next<br>line\tlumina-player\n\
             &#35;1 Hit &lt;Live&gt; &amp; More — 1:05 - 1:30\tplain\tlumina-player\n"
        );
        let lines: Vec<&str> = tsv.lines().collect();
        assert_eq!(lines.len(), 5);
        assert!(lines[3..].iter().all(|line| !line.starts_with('#')));
        for line in &lines[3..] {
            assert_eq!(line.split('\t').count(), 3);
        }
    }

    #[test]
    fn anki_tsv_empty_export_contains_only_directives() {
        assert_eq!(
            export_bookmarks(BookmarkExportFormat::AnkiTsv, "Movie", &[]),
            "#separator:tab\n#html:true\n#columns:Front\tBack\tTags\n"
        );
    }

    #[test]
    fn csv_is_rfc4180_with_header_and_quoting() {
        let bookmarks = vec![
            bookmark(
                12.5,
                None,
                "He said \"hi\", then left",
                "Line one\nLine two",
            ),
            bookmark(65.0, Some(90.0), "Plain", ""),
        ];
        let csv = export_bookmarks(BookmarkExportFormat::Csv, "Movie, Part 1", &bookmarks);
        assert_eq!(
            csv,
            "media_title,position_secs,end_secs,label,note\r\n\
             \"Movie, Part 1\",12.5,,\"He said \"\"hi\"\", then left\",\"Line one\nLine two\"\r\n\
             \"Movie, Part 1\",65,90,Plain,\r\n"
        );
    }

    #[test]
    fn markdown_lists_points_segments_labels_and_notes() {
        let bookmarks = vec![
            bookmark(12.0, None, "Opening", "Wait for the title card"),
            bookmark(65.0, Some(90.0), "Chorus", "First line\nSecond line"),
        ];
        let md = export_bookmarks(BookmarkExportFormat::Markdown, "Movie", &bookmarks);
        assert_eq!(
            md,
            "# Movie\n\n\
             - **0:12** — Opening\n  - Wait for the title card\n\
             - **1:05 - 1:30** — Chorus\n  - First line\n    Second line\n"
        );
    }

    #[test]
    fn save_bookmark_export_replaces_atomically_and_cleans_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bookmarks.csv");
        std::fs::write(&path, "old content").unwrap();
        let bookmarks = vec![bookmark(5.0, None, "Intro", "note")];
        save_bookmark_export(&path, BookmarkExportFormat::Csv, "Movie", &bookmarks).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.starts_with("media_title,position_secs,end_secs,label,note\r\n"));
        assert!(saved.contains("Movie,5,,Intro,note\r\n"));
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("bookmarks.csv")]);
    }

    #[test]
    fn save_bookmark_export_failure_preserves_target_and_leaves_no_temp() {
        let dir = tempfile::tempdir().unwrap();
        let target_dir = dir.path().join("target.tsv");
        std::fs::create_dir(&target_dir).unwrap();
        let bookmarks = vec![bookmark(5.0, None, "Intro", "")];
        assert!(
            save_bookmark_export(
                &target_dir,
                BookmarkExportFormat::AnkiTsv,
                "Movie",
                &bookmarks
            )
            .is_err()
        );
        assert!(target_dir.is_dir());
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("target.tsv")]);
    }

    #[test]
    fn default_file_name_and_empty_exports_are_stable() {
        assert_eq!(
            bookmark_export_file_name("Movie: Part 1", BookmarkExportFormat::Csv),
            "Movie-Part-1-bookmarks.csv"
        );
        assert_eq!(
            bookmark_export_file_name("   ", BookmarkExportFormat::Markdown),
            "bookmarks.md"
        );
        assert_eq!(
            export_bookmarks(BookmarkExportFormat::AnkiTsv, "", &[]),
            "#separator:tab\n#html:true\n#columns:Front\tBack\tTags\n"
        );
        assert_eq!(
            export_bookmarks(BookmarkExportFormat::Csv, "", &[]),
            "media_title,position_secs,end_secs,label,note\r\n"
        );
        assert_eq!(
            export_bookmarks(BookmarkExportFormat::Markdown, "", &[]),
            "# Untitled Media\n"
        );
    }
}
