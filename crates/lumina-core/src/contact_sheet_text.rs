//! Unicode-aware text rendering for contact-sheet headers and labels.
//!
//! System fonts are discovered lazily through `fontdb` and rasterized with
//! `swash`. When no usable system font is available (for example in a minimal
//! headless container) rendering degrades to the legacy ASCII 5x7 bitmap font.

use std::collections::{HashMap, HashSet};
#[cfg(any(target_os = "android", test))]
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use fontdb::{Database, FaceInfo, Family, ID, Query, Style, Weight};
use image::{Rgba, RgbaImage};
use swash::FontRef;
use swash::scale::image::{Content, Image};
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::Format;

/// Font size in pixels for a scale factor of 1. Scale 2 (header/labels) uses 20px.
const FONT_PX_PER_SCALE: f32 = 10.0;

/// Preferred families in priority order: widely available UI/Latin faces first,
/// then common CJK families used as fallback for non-ASCII glyphs.
const PREFERRED_FAMILIES: &[&str] = &[
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Inter",
    "Segoe UI",
    "SF Pro Text",
    "Helvetica Neue",
    "Arial",
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK JP",
    "Noto Sans CJK KR",
    "Noto Sans SC",
    "Noto Sans TC",
    "Noto Sans JP",
    "Source Han Sans SC",
    "Source Han Sans CN",
    "WenQuanYi Micro Hei",
    "WenQuanYi Zen Hei",
    "PingFang SC",
    "Hiragino Sans GB",
    "Microsoft YaHei",
    "SimHei",
    "Arial Unicode MS",
];

static SYSTEM_FONT_SET: OnceLock<Mutex<FontSet>> = OnceLock::new();

struct FontSet {
    db: Database,
    /// Deterministic candidate order; the first valid face is the primary font.
    order: Vec<ID>,
    loaded: HashMap<ID, Option<Arc<[u8]>>>,
    selection: HashMap<char, Option<usize>>,
    primary_checked: bool,
    primary_index: Option<usize>,
}

/// Android has no `fontdb` system-font scanner branch; load the ROM font
/// directories explicitly. Non-Android targets keep `load_system_fonts()`.
fn load_platform_fonts(db: &mut Database) {
    #[cfg(target_os = "android")]
    {
        let dirs: Vec<&Path> = ANDROID_FONT_DIRS.iter().map(Path::new).collect();
        if load_fonts_from_dirs(db, &dirs) == 0 {
            // Future fontdb versions or custom ROM layouts may expose fonts
            // through a system scanner; keep it as a last resort.
            db.load_system_fonts();
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        db.load_system_fonts();
    }
}

#[cfg(any(target_os = "android", test))]
const ANDROID_FONT_DIRS: &[&str] = &[
    "/system/fonts",
    "/product/fonts",
    "/apex/com.android.runtime/fonts",
];

/// Load every existing font directory in order, returning the number of
/// directories scanned. Kept separate from `cfg(target_os = "android")` so
/// host tests can exercise directory filtering/degradation without Android.
#[cfg(any(target_os = "android", test))]
fn load_fonts_from_dirs(db: &mut Database, dirs: &[&Path]) -> usize {
    let mut scanned = 0;
    for dir in dirs {
        if dir.is_dir() {
            db.load_fonts_dir(dir);
            scanned += 1;
        }
    }
    scanned
}

impl FontSet {
    fn system() -> Self {
        let mut db = Database::new();
        load_platform_fonts(&mut db);
        Self::from_database(db)
    }

    fn from_database(db: Database) -> Self {
        let mut order = Vec::new();
        let mut seen = HashSet::new();

        if let Some(id) = query_family(&db, Family::SansSerif)
            && seen.insert(id)
        {
            order.push(id);
        }
        for name in PREFERRED_FAMILIES {
            if let Some(id) = query_family(&db, Family::Name(name))
                && seen.insert(id)
            {
                order.push(id);
            }
        }
        for generic in [Family::Serif, Family::Monospace] {
            if let Some(id) = query_family(&db, generic)
                && seen.insert(id)
            {
                order.push(id);
            }
        }

        let mut rest: Vec<&FaceInfo> = db.faces().filter(|face| !seen.contains(&face.id)).collect();
        rest.sort_by_key(|face| fallback_sort_key(face));
        for face in rest {
            order.push(face.id);
        }

        Self {
            db,
            order,
            loaded: HashMap::new(),
            selection: HashMap::new(),
            primary_checked: false,
            primary_index: None,
        }
    }

    fn primary_index(&mut self) -> Option<usize> {
        if self.primary_checked {
            return self.primary_index;
        }
        self.primary_checked = true;
        self.primary_index = (0..self.order.len()).find(|&index| {
            let id = self.order[index];
            self.db
                .with_face_data(id, |data, face_index| {
                    FontRef::from_index(data, face_index as usize).is_some()
                })
                .unwrap_or(false)
        });
        self.primary_index
    }

    fn find_face(&mut self, ch: char) -> Option<usize> {
        if let Some(cached) = self.selection.get(&ch) {
            return *cached;
        }
        let mut found = None;
        for (index, &id) in self.order.iter().enumerate() {
            let supports = self
                .db
                .with_face_data(id, |data, face_index| {
                    FontRef::from_index(data, face_index as usize)
                        .is_some_and(|font| font.charmap().map(ch) != 0)
                })
                .unwrap_or(false);
            if supports {
                found = Some(index);
                break;
            }
        }
        self.selection.insert(ch, found);
        found
    }

    fn face_bytes(&mut self, index: usize) -> Option<Arc<[u8]>> {
        let id = *self.order.get(index)?;
        if let Some(cached) = self.loaded.get(&id) {
            return cached.clone();
        }
        let loaded = self
            .db
            .with_face_data(id, |data, _| Arc::<[u8]>::from(data));
        self.loaded.insert(id, loaded.clone());
        loaded
    }

    fn face_index(&self, index: usize) -> usize {
        self.order
            .get(index)
            .and_then(|id| self.db.face(*id))
            .map(|face| face.index as usize)
            .unwrap_or(0)
    }

    #[cfg(test)]
    fn supports_char(&mut self, ch: char) -> bool {
        self.find_face(ch).is_some()
    }

    /// Draws `text` with vector system fonts. Returns `false` when no usable
    /// system font exists so the caller can fall back to the bitmap font.
    fn draw_text(
        &mut self,
        image: &mut RgbaImage,
        start_x: i64,
        start_y: i64,
        text: &str,
        scale: u32,
        color: Rgba<u8>,
    ) -> bool {
        let Some(primary_index) = self.primary_index() else {
            return false;
        };
        if text.is_empty() || scale == 0 {
            return true;
        }
        let size = FONT_PX_PER_SCALE * scale as f32;
        let Some(primary_bytes) = self.face_bytes(primary_index) else {
            return false;
        };
        let Some(primary_font) =
            FontRef::from_index(&primary_bytes, self.face_index(primary_index))
        else {
            return false;
        };
        let primary_metrics = primary_font.metrics(&[]).scale(size);
        let cap_height = if primary_metrics.cap_height > 0.0 {
            primary_metrics.cap_height
        } else if primary_metrics.ascent > 0.0 {
            primary_metrics.ascent * 0.72
        } else {
            size * 0.7
        };
        let baseline_y = start_y + cap_height.round().max(1.0) as i64;
        let mut context = ScaleContext::new();
        let mut pen_x = start_x as f32;

        for ch in text.chars() {
            if ch == '\n' || ch == '\r' {
                break;
            }
            if ch.is_whitespace() {
                let space_id = primary_font.charmap().map(' ');
                let advance = if space_id != 0 {
                    primary_font
                        .glyph_metrics(&[])
                        .scale(size)
                        .advance_width(space_id)
                } else {
                    0.0
                };
                pen_x += if advance.is_finite() && advance > 0.0 {
                    advance
                } else {
                    size * 0.35
                };
                continue;
            }

            let Some(selected_index) = self.find_face(ch).or_else(|| self.primary_index()) else {
                continue;
            };
            let Some(bytes) = self.face_bytes(selected_index) else {
                continue;
            };
            let Some(font) = FontRef::from_index(&bytes, self.face_index(selected_index)) else {
                continue;
            };
            let charmap = font.charmap();
            let glyph_id = match charmap.map(ch) {
                0 => charmap.map('?'),
                id => id,
            };
            if glyph_id == 0 {
                pen_x += size * 0.55;
                continue;
            }
            let glyph_metrics = font.glyph_metrics(&[]).scale(size);
            let advance = glyph_metrics.advance_width(glyph_id);
            let mut scaler = context.builder(font).size(size).hint(true).build();
            let rendered = Render::new(&[
                Source::ColorOutline(0),
                Source::ColorBitmap(StrikeWith::BestFit),
                Source::Outline,
            ])
            .format(Format::Alpha)
            .render(&mut scaler, glyph_id);
            if let Some(glyph_image) = rendered {
                let glyph_x = pen_x.round() as i64 + i64::from(glyph_image.placement.left);
                let glyph_y = baseline_y - i64::from(glyph_image.placement.top);
                blend_glyph(image, glyph_x, glyph_y, &glyph_image, color);
            }
            pen_x += if advance.is_finite() && advance > 0.0 {
                advance
            } else {
                size * 0.55
            };
        }
        true
    }
}

fn query_family(db: &Database, family: Family<'_>) -> Option<ID> {
    let families = [family];
    db.query(&Query {
        families: &families,
        weight: Weight::NORMAL,
        style: Style::Normal,
        ..Query::default()
    })
}

fn source_sort_key(source: &fontdb::Source) -> String {
    match source {
        fontdb::Source::File(path) => path.to_string_lossy().into_owned(),
        fontdb::Source::SharedFile(path, _) => path.to_string_lossy().into_owned(),
        fontdb::Source::Binary(_) => String::new(),
    }
}

fn fallback_sort_key(face: &FaceInfo) -> (u8, u16, String, u32, String) {
    (
        u8::from(face.style != Style::Normal),
        face.weight.0.abs_diff(Weight::NORMAL.0),
        face.post_script_name.clone(),
        face.index,
        source_sort_key(&face.source),
    )
}

/// Default entry point used by `export.rs`.
pub(crate) fn draw_text(
    image: &mut RgbaImage,
    start_x: i64,
    start_y: i64,
    text: &str,
    scale: u32,
    color: Rgba<u8>,
) {
    let mutex = SYSTEM_FONT_SET.get_or_init(|| Mutex::new(FontSet::system()));
    let mut font_set = mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    draw_text_with_font_set(image, start_x, start_y, text, scale, color, &mut font_set);
}

fn draw_text_with_font_set(
    image: &mut RgbaImage,
    start_x: i64,
    start_y: i64,
    text: &str,
    scale: u32,
    color: Rgba<u8>,
    font_set: &mut FontSet,
) {
    if !font_set.draw_text(image, start_x, start_y, text, scale, color) {
        draw_bitmap_text(image, start_x, start_y, text, scale, color);
    }
}

fn blend_glyph(
    image: &mut RgbaImage,
    origin_x: i64,
    origin_y: i64,
    glyph: &Image,
    color: Rgba<u8>,
) {
    let width = i64::from(glyph.placement.width);
    let height = i64::from(glyph.placement.height);
    if width == 0 || height == 0 {
        return;
    }
    match glyph.content {
        Content::Mask => {
            let mut index = 0usize;
            for row in 0..height {
                let y = origin_y + row;
                for col in 0..width {
                    let x = origin_x + col;
                    let coverage = glyph.data.get(index).copied().unwrap_or(0);
                    index += 1;
                    if coverage == 0 {
                        continue;
                    }
                    let alpha = (u16::from(coverage) * u16::from(color[3]) / 255).min(255) as u8;
                    blend_pixel(image, x, y, [color[0], color[1], color[2], alpha]);
                }
            }
        }
        Content::Color => {
            let mut index = 0usize;
            for row in 0..height {
                let y = origin_y + row;
                for col in 0..width {
                    let x = origin_x + col;
                    let Some(pixel) = glyph.data.get(index..index + 4) else {
                        return;
                    };
                    index += 4;
                    if pixel[3] == 0 {
                        continue;
                    }
                    blend_pixel(image, x, y, [pixel[0], pixel[1], pixel[2], pixel[3]]);
                }
            }
        }
        Content::SubpixelMask => {}
    }
}

fn blend_pixel(image: &mut RgbaImage, x: i64, y: i64, source: [u8; 4]) {
    if x < 0
        || y < 0
        || x >= i64::from(image.width())
        || y >= i64::from(image.height())
        || source[3] == 0
    {
        return;
    }
    let destination = *image.get_pixel(x as u32, y as u32);
    let source_alpha = f32::from(source[3]) / 255.0;
    let destination_alpha = f32::from(destination[3]) / 255.0;
    let output_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
    if output_alpha <= f32::EPSILON {
        return;
    }
    let mut output = Rgba([0u8; 4]);
    for channel in 0..3 {
        let source_channel = f32::from(source[channel]) / 255.0;
        let destination_channel = f32::from(destination[channel]) / 255.0;
        let value = (source_channel * source_alpha
            + destination_channel * destination_alpha * (1.0 - source_alpha))
            / output_alpha;
        output[channel] = (value * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    output[3] = (output_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
    image.put_pixel(x as u32, y as u32, output);
}

fn draw_bitmap_text(
    image: &mut RgbaImage,
    start_x: i64,
    start_y: i64,
    text: &str,
    scale: u32,
    color: Rgba<u8>,
) {
    let mut cursor_x = start_x;
    for ch in text.chars() {
        let rows = glyph(ch);
        for (row_index, bits) in rows.iter().enumerate() {
            for col in 0..5u32 {
                if bits & (1 << (4 - col)) == 0 {
                    continue;
                }
                let px_x = cursor_x + i64::from(col * scale);
                let px_y = start_y + row_index as i64 * i64::from(scale);
                for dy in 0..i64::from(scale) {
                    for dx in 0..i64::from(scale) {
                        let x = px_x + dx;
                        let y = px_y + dy;
                        if x >= 0
                            && y >= 0
                            && (x as u32) < image.width()
                            && (y as u32) < image.height()
                        {
                            image.put_pixel(x as u32, y as u32, color);
                        }
                    }
                }
            }
        }
        cursor_x += i64::from((5 + 1) * scale);
    }
}

pub(crate) fn glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        ' ' => [0x00; 7],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x06, 0x04, 0x08],
        _ => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([12, 15, 22, 255]))
    }

    fn non_background_pixels(image: &RgbaImage) -> usize {
        let background = Rgba([12, 15, 22, 255]);
        image.pixels().filter(|pixel| **pixel != background).count()
    }

    #[test]
    fn bitmap_fallback_handles_cjk_without_panicking() {
        let mut font_set = FontSet::from_database(Database::new());
        assert!(font_set.primary_index().is_none());

        let mut rendered = canvas(180, 32);
        draw_text_with_font_set(
            &mut rendered,
            4,
            4,
            "中文标题",
            2,
            Rgba([245, 247, 252, 255]),
            &mut font_set,
        );
        assert!(non_background_pixels(&rendered) > 0);

        let mut expected = canvas(180, 32);
        draw_bitmap_text(&mut expected, 4, 4, "????", 2, Rgba([245, 247, 252, 255]));
        assert_eq!(rendered.as_raw(), expected.as_raw());
    }

    #[test]
    fn font_dir_loader_skips_missing_dirs_and_degrades_to_bitmap() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing-fonts");
        let mut empty_db = Database::new();
        let scanned = load_fonts_from_dirs(&mut empty_db, &[missing.as_path()]);
        assert_eq!(scanned, 0);

        let mut db = Database::new();
        let scanned = load_fonts_from_dirs(&mut db, &[dir.path()]);
        assert_eq!(scanned, 1);
        let mut font_set = FontSet::from_database(db);
        assert!(font_set.primary_index().is_none());

        let mut rendered = canvas(120, 24);
        draw_text_with_font_set(
            &mut rendered,
            2,
            2,
            "中文AB",
            1,
            Rgba([245, 247, 252, 255]),
            &mut font_set,
        );
        let mut expected = canvas(120, 24);
        draw_bitmap_text(&mut expected, 2, 2, "??AB", 1, Rgba([245, 247, 252, 255]));
        assert_eq!(rendered.as_raw(), expected.as_raw());
    }

    #[test]
    fn android_font_dir_list_prefers_system_fonts() {
        assert_eq!(ANDROID_FONT_DIRS.first().copied(), Some("/system/fonts"));
        assert!(ANDROID_FONT_DIRS.contains(&"/product/fonts"));
    }

    #[test]
    fn system_font_renders_distinct_cjk_glyphs_when_available() {
        let mut font_set = FontSet::from_database({
            let mut db = Database::new();
            db.load_system_fonts();
            db
        });
        let color = Rgba([245, 247, 252, 255]);
        if font_set.primary_index().is_none() {
            let mut fallback = canvas(160, 40);
            draw_text_with_font_set(&mut fallback, 4, 4, "测试", 2, color, &mut font_set);
            assert!(non_background_pixels(&fallback) > 0);
            return;
        }

        let mut title = canvas(220, 40);
        draw_text_with_font_set(&mut title, 4, 4, "测试标题", 2, color, &mut font_set);
        assert!(non_background_pixels(&title) > 0);

        if font_set.supports_char('测') && font_set.supports_char('试') {
            let mut first = canvas(120, 40);
            let mut second = canvas(120, 40);
            draw_text_with_font_set(&mut first, 4, 4, "中", 2, color, &mut font_set);
            draw_text_with_font_set(&mut second, 4, 4, "文", 2, color, &mut font_set);
            assert!(non_background_pixels(&first) > 0);
            assert!(non_background_pixels(&second) > 0);
            assert_ne!(first.as_raw(), second.as_raw());

            let mut latin_and_cjk = canvas(240, 40);
            draw_text_with_font_set(
                &mut latin_and_cjk,
                4,
                4,
                "Movie 电影",
                2,
                color,
                &mut font_set,
            );
            assert!(non_background_pixels(&latin_and_cjk) > 0);
        }
    }
}
