//! Text, drawn with the pixel font or an outline font (TTF, OTF).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::fontdb::Database;
use resvg::usvg::{FontdbResolver, Options, Resolvers, Tree};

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
    },
}

impl Font {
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
        let family = if [".ttf", ".otf", ".ttc"]
            .iter()
            .any(|ext| lower.ends_with(ext))
        {
            let path = base.join(spec);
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
        };
        let probe = font.render_outline("H", 100.0)?;
        if let Font::Outline { cap_ratio, .. } = &mut font {
            *cap_ratio = probe.height as f64 / 100.0;
        }
        Ok(font)
    }

    /// Renders text, one line per `\n`, each line centered, trimmed to its ink.
    ///
    /// Returns the bitmap, and the dots per pixel for a pixel font.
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
    pub fn render(&self, text: &str, cap: u32) -> Result<(Bitmap, Option<u32>)> {
        match self {
            Font::Pixel(glyphs) => {
                let dots = cap / CAP_ROWS;
                if dots == 0 {
                    bail!("text.size_mm is too small for the pixel font");
                }
                Ok((render_pixel(glyphs, text, dots)?, Some(dots)))
            }
            Font::Outline { cap_ratio, .. } => {
                let bm = self.render_outline(text, cap as f64 / cap_ratio)?;
                Ok((bm, None))
            }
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
    fn render_outline(&self, text: &str, size: f64) -> Result<Bitmap> {
        let Font::Outline {
            family, resolver, ..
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
            data: pixmap.data().chunks_exact(4).map(|px| px[3]).collect(),
        };
        trim(&bm).ok_or_else(|| anyhow!("{text:?} has nothing to print"))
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

/// Renders text with a pixel font, one line per `\n`, each line centered.
///
/// # Arguments
///
/// * `glyphs` - The font.
/// * `text` - The text.
/// * `dots` - Printer dots per pixel.
///
/// # Errors
///
/// If a character is missing from the font or nothing would print.
fn render_pixel(glyphs: &HashMap<char, Grid>, text: &str, dots: u32) -> Result<Bitmap> {
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let grids: Vec<&Grid> = line
            .chars()
            .map(|c| {
                glyphs
                    .get(&c)
                    .ok_or_else(|| anyhow!("{c:?} is not in the pixel font"))
            })
            .collect::<Result<_>>()?;
        let width: u32 = grids.iter().map(|g| g.width + GLYPH_GAP).sum();
        let height = grids.iter().map(|g| g.height).max().unwrap_or(0);
        let mut bm = Bitmap::new(width.saturating_sub(GLYPH_GAP), height);
        let mut x = 0;
        for g in grids {
            bm.draw(&g.render(1), x as i64, 0);
            x += g.width + GLYPH_GAP;
        }
        lines.push(bm);
    }
    let width = lines.iter().map(|l| l.width).max().unwrap_or(0);
    let last = lines.last().map_or(0, |l| l.height);
    let mut block = Bitmap::new(width, (lines.len() as u32 - 1) * LINE_ROWS + last);
    for (i, line) in lines.iter().enumerate() {
        let x = (width - line.width) / 2;
        block.draw(line, x as i64, (i as u32 * LINE_ROWS) as i64);
    }
    trim(&block.scale(dots)).ok_or_else(|| anyhow!("{text:?} has nothing to print"))
}

/// Returns the bitmap cropped to its ink, or None if it is blank.
///
/// # Arguments
///
/// * `bm` - The bitmap to crop.
fn trim(bm: &Bitmap) -> Option<Bitmap> {
    let (x, y, w, h) = bm.ink_box()?;
    Some(bm.crop(x, y, w, h))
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
        let (bm, dots) = font.render("HI", 14).unwrap();
        assert_eq!(dots, Some(2));
        // H is 5 wide, I is 3 wide, 1 pixel apart: 9 pixels of 2 dots.
        assert_eq!((bm.width, bm.height), (18, 14));
    }

    #[test]
    fn lines_are_stacked_and_centered() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        let (bm, _) = font.render("HH\nI", 7).unwrap();
        assert_eq!((bm.width, bm.height), (11, 17));
        assert_eq!(bm.ink_box(), Some((0, 0, 11, 17)));
    }

    #[test]
    fn missing_glyph_is_an_error() {
        let font = Font::load("pixel", Path::new("")).unwrap();
        assert!(font.render("é", 7).is_err());
    }
}
