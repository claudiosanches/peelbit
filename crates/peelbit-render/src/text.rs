//! Text, drawn with the pixel font or an outline font (TTF, OTF).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::fontdb::Database;
use resvg::usvg::{FontdbResolver, Options, Resolvers, Tree};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{canonical_combining_class, is_combining_mark};

use crate::bitmap::Bitmap;
use crate::pixel::{self, Grid};

/// The pixel font that ships with peelbit.
pub const BUILTIN_FONT: &str = include_str!("../assets/pixel-font.toml");

/// Pixel rows from the top of a capital letter to the baseline.
const CAP_ROWS: u32 = 7;
/// Pixel rows from the top of one line to the top of the next.
const LINE_ROWS: u32 = 10;
/// Pixel columns between glyphs.
const GLYPH_GAP: u32 = 1;
/// Blank pixel rows between a letter and an accent above it.
const MARK_GAP: i32 = 1;

/// Rendered text.
pub struct Text {
    /// The text, cropped to its ink.
    pub bitmap: Bitmap,
    /// Row of the bitmap where the first line's capitals start. Below zero when
    /// the first line has no capitals or tall letters, above when accents rise.
    pub cap_top: i32,
    /// Printer dots per pixel, for a pixel font.
    pub dots: Option<u32>,
}

/// A loaded font.
pub enum Font {
    /// A pixel font: one grid per character.
    Pixel(HashMap<char, Grid>),
    /// An installed or file-based outline font, rendered through SVG text.
    Outline {
        /// Font family name.
        family: String,
        /// Gives the SVG renderer access to the font.
        resolver: Box<FontdbResolver>,
        /// Capital letter height as a fraction of the font size.
        cap_ratio: f64,
        /// Descender depth as a fraction of the font size.
        descent_ratio: f64,
    },
}

impl Font {
    /// The smallest capital height to try when shrinking text.
    pub(crate) fn min_cap(&self) -> u32 {
        match self {
            Font::Pixel(_) => CAP_ROWS,
            Font::Outline { .. } => 1,
        }
    }

    /// Returns the file path for a pixel or outline font specified by filename.
    pub fn file_path(spec: &str) -> Option<&Path> {
        let lower = spec.to_ascii_lowercase();
        [".toml", ".ttf", ".otf", ".ttc"]
            .iter()
            .any(|ext| lower.ends_with(ext))
            .then(|| Path::new(spec))
    }

    /// Loads a font.
    ///
    /// # Arguments
    ///
    /// * `spec` - `pixel` for the built-in pixel font, a path to a .toml pixel font or a
    ///   .ttf, .otf or .ttc file, or the family name of an installed font.
    /// * `base` - Folder that font paths are relative to.
    ///
    /// # Errors
    ///
    /// If the file cannot be read or parsed, or no installed font has that family name.
    pub fn load(spec: &str, base: &Path) -> Result<Font> {
        if spec == "pixel" {
            return pixel_font(BUILTIN_FONT).context("built-in pixel font");
        }
        let lower = spec.to_ascii_lowercase();
        if lower.ends_with(".toml") {
            let path = base.join(spec);
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            return pixel_font(&text).with_context(|| format!("in {}", path.display()));
        }
        let mut db = Database::new();
        let family = if let Some(file) = Self::file_path(spec) {
            let path = base.join(file);
            db.load_font_file(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            db.faces()
                .next()
                .and_then(|face| face.families.first())
                .map(|(name, _)| name.clone())
                .ok_or_else(|| anyhow!("{}: no font in the file", path.display()))?
        } else {
            db.load_system_fonts();
            let found = db.faces().any(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(spec))
            });
            if !found {
                bail!("no installed font named {spec:?}");
            }
            spec.to_string()
        };
        let resolver = Box::new(FontdbResolver::new(move || db));
        let mut font = Font::Outline {
            family,
            resolver,
            cap_ratio: 1.0,
            descent_ratio: 0.0,
        };
        let (cap, _) = font.render_outline("H", 100.0)?;
        let (deep, top) = font.render_outline("Hg", 100.0)?;
        if let Font::Outline {
            cap_ratio,
            descent_ratio,
            ..
        } = &mut font
        {
            *cap_ratio = cap.height as f64 / 100.0;
            *descent_ratio = (deep.height as f64 - top as f64 - cap.height as f64).max(0.0) / 100.0;
        }
        Ok(font)
    }

    /// Renders text, one line per `\n`, each line centered, trimmed to its ink.
    ///
    /// # Arguments
    ///
    /// * `text` - The text.
    /// * `cap` - Height of a capital letter in dots. A pixel font rounds this down to
    ///   whole dots per pixel.
    ///
    /// # Errors
    ///
    /// If a character is missing from a pixel font, the size is too small, or nothing
    /// would print.
    pub fn render(&self, text: &str, cap: u32) -> Result<Text> {
        match self {
            Font::Pixel(glyphs) => {
                let dots = cap / CAP_ROWS;
                if dots == 0 {
                    bail!("the text size is too small for the pixel font");
                }
                let (bitmap, cap_top) = render_pixel(glyphs, text, dots)?;
                Ok(Text {
                    bitmap,
                    cap_top,
                    dots: Some(dots),
                })
            }
            Font::Outline { cap_ratio, .. } => {
                let (bitmap, cap_top) = self.render_outline(text, cap as f64 / cap_ratio)?;
                Ok(Text {
                    bitmap,
                    cap_top,
                    dots: None,
                })
            }
        }
    }

    /// Returns the capital height and the descender depth in dots for a size.
    ///
    /// # Arguments
    ///
    /// * `cap` - Height of a capital letter in dots, as passed to [`Font::render`].
    pub fn metrics(&self, cap: u32) -> (u32, u32) {
        match self {
            Font::Pixel(_) => {
                let dots = cap / CAP_ROWS;
                (dots * CAP_ROWS, dots * (LINE_ROWS - CAP_ROWS - 1))
            }
            Font::Outline {
                cap_ratio,
                descent_ratio,
                ..
            } => (cap, (cap as f64 / cap_ratio * descent_ratio).round() as u32),
        }
    }

    /// Renders text with an outline font through an SVG `<text>` element.
    ///
    /// # Arguments
    ///
    /// * `text` - The text, one line per `\n`.
    /// * `size` - Font size in dots.
    ///
    /// # Errors
    ///
    /// If called on a pixel font, the SVG cannot be built, or nothing would print.
    fn render_outline(&self, text: &str, size: f64) -> Result<(Bitmap, i32)> {
        let Font::Outline {
            family,
            resolver,
            cap_ratio,
            ..
        } = self
        else {
            bail!("not an outline font");
        };
        let lines: Vec<&str> = text.split('\n').collect();
        let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let line_h = size * 1.25;
        let w = (size * (longest as f64 + 2.0)).ceil().max(1.0) as u32;
        let h = (line_h * lines.len() as f64 + size).ceil().max(1.0) as u32;
        let spans: String = lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                format!(
                    r#"<tspan x="{}" y="{}">{}</tspan>"#,
                    w as f64 / 2.0,
                    size * 1.2 + i as f64 * line_h,
                    escape(line)
                )
            })
            .collect();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><text font-family="{}" font-size="{size}" text-anchor="middle" xml:space="preserve">{spans}</text></svg>"#,
            escape(family)
        );
        let resolvers = Resolvers {
            font: resolver.as_ref(),
            ..Resolvers::default()
        };
        let tree = Tree::from_str(&svg, &Options::default(), &resolvers)?;
        let mut pixmap = Pixmap::new(w, h).expect("non-zero size");
        resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
        let bm = Bitmap {
            width: w,
            height: h,
            data: pixmap
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| px[3])
                .collect(),
        };
        let cap_top = (size * 1.2 - size * cap_ratio).round() as i32;
        trim(&bm, cap_top).ok_or_else(|| anyhow!("{text:?} has nothing to print"))
    }
}

/// Builds a pixel font from a TOML file of `"A" = '''grid'''` pairs.
///
/// # Arguments
///
/// * `text` - Contents of the file.
///
/// # Errors
///
/// If the TOML is invalid, a grid is empty, or a key is not a single character.
fn pixel_font(text: &str) -> Result<Font> {
    let mut glyphs = HashMap::new();
    for (key, grid) in pixel::parse_set(text)? {
        let mut chars = key.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            bail!("glyph key {key:?} must be a single character");
        };
        glyphs.insert(c, grid);
    }
    Ok(Font::Pixel(glyphs))
}

/// A pixel font glyph at one dot per pixel.
struct Glyph {
    /// The glyph. Its width is how far the pen moves, before the gap.
    bitmap: Bitmap,
    /// Row of the bitmap's top edge, counted from the top of a capital letter.
    /// Negative when an accent rises above it.
    top: i32,
}

/// Renders text with a pixel font, one line per `\n`, each line centered.
///
/// # Arguments
///
/// * `glyphs` - The font.
/// * `text` - The text.
/// * `dots` - Printer dots per pixel.
///
/// Returns the bitmap and the row where the first line's capitals start.
///
/// # Errors
///
/// If a character is missing from the font or nothing would print.
fn render_pixel(glyphs: &HashMap<char, Grid>, text: &str, dots: u32) -> Result<(Bitmap, i32)> {
    // Each line with how many rows its accents rise above the capitals.
    let mut lines: Vec<(Bitmap, u32)> = Vec::new();
    for line in text.split('\n') {
        let line: Vec<Glyph> = clusters(line)
            .iter()
            .map(|c| glyph(glyphs, c))
            .collect::<Result<_>>()?;
        let ascent = line.iter().map(|g| -g.top).max().unwrap_or(0).max(0);
        let depth = line
            .iter()
            .map(|g| g.top + g.bitmap.height as i32)
            .max()
            .unwrap_or(0)
            .max(0);
        let width: u32 = line.iter().map(|g| g.bitmap.width + GLYPH_GAP).sum();
        let mut bm = Bitmap::new(width.saturating_sub(GLYPH_GAP), (ascent + depth) as u32);
        let mut x = 0;
        for g in &line {
            bm.draw(&g.bitmap, x as i64, (ascent + g.top) as i64);
            x += g.bitmap.width + GLYPH_GAP;
        }
        lines.push((bm, ascent as u32));
    }
    // Capitals of each line start LINE_ROWS below the last, plus room for its accents.
    let mut tops = Vec::new();
    let mut cap = 0;
    for (i, (_, ascent)) in lines.iter().enumerate() {
        if i > 0 {
            cap += LINE_ROWS;
        }
        cap += ascent;
        tops.push(cap - ascent);
    }
    let width = lines.iter().map(|(l, _)| l.width).max().unwrap_or(0);
    let height = tops.last().unwrap_or(&0) + lines.last().map_or(0, |(l, _)| l.height);
    let mut block = Bitmap::new(width, height);
    for ((line, _), top) in lines.iter().zip(tops) {
        let x = (width - line.width) / 2;
        block.draw(line, x as i64, top as i64);
    }
    let cap_top = lines.first().map_or(0, |(_, ascent)| ascent * dots) as i32;
    trim(&block.scale(dots), cap_top).ok_or_else(|| anyhow!("{text:?} has nothing to print"))
}

/// Splits text into characters, each with the combining marks that follow it.
///
/// # Arguments
///
/// * `text` - The text.
fn clusters(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in text.nfd() {
        match out.last_mut() {
            Some(last) if is_combining_mark(c) => last.push(c),
            _ => out.push(c.to_string()),
        }
    }
    out
}

/// Finds the glyph for a character and its marks, or builds it from the font's marks.
///
/// # Arguments
///
/// * `glyphs` - The font.
/// * `cluster` - A character followed by its combining marks, decomposed.
///
/// # Errors
///
/// If the font has neither the character nor its base letter and every mark.
fn glyph(glyphs: &HashMap<char, Grid>, cluster: &str) -> Result<Glyph> {
    let composed: String = cluster.nfc().collect();
    let mut chars = composed.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && let Some(grid) = glyphs.get(&c)
    {
        return Ok(Glyph {
            bitmap: grid.render(1),
            top: 0,
        });
    }
    let missing = || anyhow!("{composed:?} is not in the pixel font");
    let mut chars = cluster.chars();
    let mut base = chars.next().ok_or_else(missing)?;
    let marks: Vec<char> = chars.collect();
    if base == 'i' && marks.iter().any(|&m| !is_below(m)) && glyphs.contains_key(&'ı') {
        base = 'ı';
    }
    let base = glyphs.get(&base).ok_or_else(missing)?;
    let base_bm = base.render(1);
    let (_, ink_top, _, ink_h) = base_bm.ink_box().unwrap_or((0, 0, 0, 0));
    let mut top = ink_top as i32;
    let mut bottom = (ink_top + ink_h) as i32;
    // The glyph's extent: the base's full cell plus each mark's ink.
    let (mut x0, mut y0, mut x1, mut y1) = (0, 0, base.width as i32, base.height as i32);
    let mut placed = Vec::new();
    for m in marks {
        let grid = glyphs.get(&m).ok_or_else(missing)?;
        let bm = grid.render(1);
        let Some((ix, iy, iw, ih)) = bm.ink_box() else {
            continue;
        };
        let x = (base.width as i32 - grid.width as i32) / 2;
        let ink_y = if is_below(m) {
            bottom += ih as i32;
            bottom - ih as i32
        } else {
            top -= MARK_GAP + ih as i32;
            top
        };
        let y = ink_y - iy as i32;
        x0 = x0.min(x + ix as i32);
        x1 = x1.max(x + (ix + iw) as i32);
        y0 = y0.min(ink_y);
        y1 = y1.max(ink_y + ih as i32);
        placed.push((bm, x, y));
    }
    let mut bitmap = Bitmap::new((x1 - x0) as u32, (y1 - y0) as u32);
    bitmap.draw(&base_bm, -x0 as i64, -y0 as i64);
    for (bm, x, y) in placed {
        bitmap.draw(&bm, (x - x0) as i64, (y - y0) as i64);
    }
    Ok(Glyph { bitmap, top: y0 })
}

/// Whether a combining mark goes under its letter, like a cedilla.
///
/// # Arguments
///
/// * `mark` - The combining mark.
fn is_below(mark: char) -> bool {
    matches!(
        canonical_combining_class(mark),
        200 | 202 | 218 | 220 | 222 | 233
    )
}

/// Returns the bitmap cropped to its ink and where a row ends up, or None if it is blank.
///
/// # Arguments
///
/// * `bm` - The bitmap to crop.
/// * `row` - A row of `bm`, returned as a row of the cropped bitmap.
fn trim(bm: &Bitmap, row: i32) -> Option<(Bitmap, i32)> {
    let (x, y, w, h) = bm.ink_box()?;
    Some((bm.crop(x, y, w, h), row - y as i32))
}

/// Escapes text for an XML attribute or element.
///
/// # Arguments
///
/// * `s` - The text.
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_font_covers_printable_basics() {
        let Font::Pixel(glyphs) = Font::load("pixel", Path::new("")).unwrap() else {
            panic!("expected a pixel font");
        };
        for c in ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .chain(" .,:-+/#()".chars())
        {
            assert!(glyphs.contains_key(&c), "missing {c:?}");
        }
    }

    #[test]
    fn pixel_text_uses_whole_dots() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        let text = font.render("HI", 14).unwrap();
        let (bm, dots) = (text.bitmap, text.dots);
        assert_eq!(dots, Some(2));
        // H is 5 wide, I is 3 wide, 1 pixel apart: 9 pixels of 2 dots.
        assert_eq!((bm.width, bm.height), (18, 14));
    }

    #[test]
    fn lines_are_stacked_and_centered() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        let bm = font.render("HH\nI", 7).unwrap().bitmap;
        assert_eq!((bm.width, bm.height), (11, 17));
        assert_eq!(bm.ink_box(), Some((0, 0, 11, 17)));
    }

    #[test]
    fn missing_glyph_is_an_error() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        assert!(font.render("€", 7).is_err());
    }

    #[test]
    fn accents_are_composed() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        for c in "áàâãäéèêëíìîïóòôõöúùûüçñÁÀÂÃÄÉÈÊËÍÌÎÏÓÒÔÕÖÚÙÛÜÇÑ".chars()
        {
            assert!(font.render(&c.to_string(), 7).is_ok(), "{c:?}");
        }
        // A 2 row acute, a blank row, then the 5 rows of e.
        let e = font.render("é", 7).unwrap().bitmap;
        assert_eq!((e.width, e.height), (5, 8));
        assert!((0..5).all(|x| e.get(x, 2) == 0));
        // Over a capital, the acute rises above the cap line.
        let cap = font.render("É", 7).unwrap().bitmap;
        assert_eq!((cap.width, cap.height), (5, 10));
        // A cedilla hangs into the descender rows.
        let c = font.render("ç", 7).unwrap().bitmap;
        assert_eq!((c.width, c.height), (4, 7));
    }

    #[test]
    fn accented_i_drops_its_dot() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        let i = font.render("í", 7).unwrap().bitmap;
        assert_eq!((i.width, i.height), (2, 8));
        assert!((0..2).all(|x| i.get(x, 2) == 0));
    }

    #[test]
    fn decomposed_text_matches_composed() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        let nfc = font.render("Ação", 7).unwrap().bitmap;
        let nfd = font.render("Ac\u{327}a\u{303}o", 7).unwrap().bitmap;
        assert_eq!(nfc, nfd);
    }

    #[test]
    fn accented_lines_get_room_above() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        // The Á line starts 3 rows lower: a 2 row acute and a blank row.
        let bm = font.render("A\nÁ", 7).unwrap().bitmap;
        assert_eq!(bm.height, 10 + 3 + 7);
    }

    #[test]
    fn cap_top_follows_the_first_line() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        assert_eq!(font.render("H", 7).unwrap().cap_top, 0);
        // Lowercase starts 2 rows below the cap line, an acute on a capital 3 above.
        assert_eq!(font.render("ace", 7).unwrap().cap_top, -2);
        assert_eq!(font.render("Á", 14).unwrap().cap_top, 6);
        assert_eq!(font.metrics(16), (14, 4));
    }
}
