//! Pixel art drawn as text grids, where "#" prints and anything else is blank.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use crate::bitmap::Bitmap;

/// The pixel icons that ship with peelbit.
pub const BUILTIN_ICONS: &str = include_str!("../../../assets/pixel-icons.toml");

/// A pixel art image, one flag per pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Whether each pixel prints, row by row from the top left.
    cells: Vec<bool>,
}

impl Grid {
    /// Parses rows of text. Blank lines are skipped and short rows are padded.
    ///
    /// # Arguments
    ///
    /// * `art` - The grid, one row per line.
    ///
    /// # Errors
    ///
    /// If the grid has no rows.
    pub fn parse(art: &str) -> Result<Grid> {
        let rows: Vec<Vec<char>> = art
            .lines()
            .filter(|row| !row.trim().is_empty())
            .map(|row| row.chars().collect())
            .collect();
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            bail!("empty pixel grid");
        }
        let mut cells = vec![false; width * rows.len()];
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.iter().enumerate() {
                cells[y * width + x] = *c == '#';
            }
        }
        Ok(Grid {
            width: width as u32,
            height: rows.len() as u32,
            cells,
        })
    }

    /// Draws the grid with every pixel as a square block of dots.
    ///
    /// # Arguments
    ///
    /// * `dots` - Size of each pixel in printer dots.
    pub fn render(&self, dots: u32) -> Bitmap {
        let mut out = Bitmap::new(self.width * dots, self.height * dots);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.cells[(y * self.width + x) as usize] {
                    out.fill_rect(
                        (x * dots) as i64,
                        (y * dots) as i64,
                        dots as i64,
                        dots as i64,
                        255,
                    );
                }
            }
        }
        out
    }
}

/// Parses a TOML file of `name = '''grid'''` pairs.
///
/// # Arguments
///
/// * `text` - Contents of the file.
///
/// # Errors
///
/// If the TOML is invalid or a grid is empty.
pub fn parse_set(text: &str) -> Result<BTreeMap<String, Grid>> {
    let raw: BTreeMap<String, String> = toml::from_str(text)?;
    raw.into_iter()
        .map(|(name, art)| {
            let grid = Grid::parse(&art).with_context(|| format!("pixel art {name:?}"))?;
            Ok((name, grid))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_pads_rows_and_skips_blank_lines() {
        let grid = Grid::parse("\n#.\n###\n\n").unwrap();
        assert_eq!((grid.width, grid.height), (3, 2));
        assert_eq!(grid.render(1).data, vec![255, 0, 0, 255, 255, 255]);
    }

    #[test]
    fn render_uses_whole_dots() {
        let grid = Grid::parse("#").unwrap();
        let bm = grid.render(3);
        assert_eq!((bm.width, bm.height), (3, 3));
        assert!(bm.data.iter().all(|v| *v == 255));
    }

    #[test]
    fn builtin_icons_parse() {
        let set = parse_set(BUILTIN_ICONS).unwrap();
        assert!(set.contains_key("mic_off"));
        assert!(set.values().all(|g| g.width <= 9 && g.height <= 9));
    }
}
