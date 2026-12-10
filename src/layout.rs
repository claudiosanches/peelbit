//! Splits a label into a grid of cells and draws content and cut marks.

use anyhow::{Result, bail};

use crate::bitmap::Bitmap;
use crate::config::{GridOptions, Guides, Label};

/// Label and cell geometry in printer dots.
#[derive(Clone, Debug)]
pub struct Layout {
    /// Label width.
    pub width: u32,
    /// Label height.
    pub height: u32,
    /// Blank border on every side.
    pub margin: u32,
    /// Space between cells.
    pub gap: u32,
    /// Cells per row.
    pub columns: u32,
    /// Cells per column.
    pub rows: u32,
    /// Cell width, before rounding to dots.
    pub cell_w: f64,
    /// Cell height, before rounding to dots.
    pub cell_h: f64,
}

/// A cell as (x0, y0, x1, y1) in dots, end exclusive.
pub type Cell = (i64, i64, i64, i64);

impl Layout {
    /// Computes the grid for a label.
    ///
    /// # Arguments
    ///
    /// * `label` - Label size and resolution.
    /// * `grid` - Grid options from the config.
    ///
    /// # Errors
    ///
    /// If the grid is empty or does not fit the label.
    pub fn new(label: &Label, grid: &GridOptions) -> Result<Layout> {
        if grid.columns == 0 || grid.rows == 0 {
            bail!("grid needs at least one column and one row");
        }
        let (width, height) = (label.dots(label.width_mm), label.dots(label.height_mm));
        let (margin, gap) = (label.dots(label.margin_mm), label.dots(grid.gap_mm));
        let span = |total: u32, n: u32| {
            (total as f64 - 2.0 * margin as f64 - (n - 1) as f64 * gap as f64) / n as f64
        };
        let (cell_w, cell_h) = (span(width, grid.columns), span(height, grid.rows));
        if cell_w <= 0.0 || cell_h <= 0.0 {
            bail!("the grid does not fit the label");
        }
        Ok(Layout {
            width,
            height,
            margin,
            gap,
            columns: grid.columns,
            rows: grid.rows,
            cell_w,
            cell_h,
        })
    }

    /// Returns the number of cells on one label.
    pub fn cells(&self) -> usize {
        (self.columns * self.rows) as usize
    }

    /// Returns a cell's bounds.
    ///
    /// # Arguments
    ///
    /// * `k` - Cell index, counting left to right, then top to bottom.
    pub fn cell(&self, k: usize) -> Cell {
        let (r, c) = (k as u32 / self.columns, k as u32 % self.columns);
        let x = self.margin as f64 + c as f64 * (self.cell_w + self.gap as f64);
        let y = self.margin as f64 + r as f64 * (self.cell_h + self.gap as f64);
        (
            x.round() as i64,
            y.round() as i64,
            (x + self.cell_w).round() as i64,
            (y + self.cell_h).round() as i64,
        )
    }

    /// Draws content centered in a cell, or cut out of a black block filling it.
    ///
    /// # Arguments
    ///
    /// * `target` - Bitmap to draw on.
    /// * `content` - What goes in the cell.
    /// * `cell` - The cell's bounds.
    /// * `invert` - Draw in reverse video.
    pub fn place(target: &mut Bitmap, content: &Bitmap, cell: Cell, invert: bool) {
        let (x0, y0, x1, y1) = cell;
        let x = ((x0 + x1 - content.width as i64) as f64 / 2.0).round() as i64;
        let y = ((y0 + y1 - content.height as i64) as f64 / 2.0).round() as i64;
        if invert {
            target.fill_rect(x0, y0, x1 - x0, y1 - y0, 255);
            target.knock_out(content, x, y);
        } else {
            target.draw(content, x, y);
        }
    }

    /// Draws cut marks centered in the gaps between cells.
    ///
    /// # Arguments
    ///
    /// * `target` - The label bitmap.
    /// * `mode` - Which marks to draw.
    pub fn guides(&self, target: &mut Bitmap, mode: Guides) {
        let at = |i: u32, cell: f64| {
            (self.margin as f64 + i as f64 * (cell + self.gap as f64) - self.gap as f64 / 2.0)
                .floor() as i64
        };
        let xs: Vec<i64> = (1..self.columns).map(|c| at(c, self.cell_w)).collect();
        let ys: Vec<i64> = (1..self.rows).map(|r| at(r, self.cell_h)).collect();
        let (w, h, m) = (self.width as i64, self.height as i64, self.margin as i64);
        match mode {
            Guides::None => {}
            Guides::Ticks => {
                for &x in &xs {
                    target.fill_rect(x, 0, 1, m, 255);
                    target.fill_rect(x, h - m, 1, m, 255);
                }
                for &y in &ys {
                    target.fill_rect(0, y, m, 1, 255);
                    target.fill_rect(w - m, y, m, 1, 255);
                }
            }
            Guides::Lines => {
                for &x in &xs {
                    for y in (0..h).step_by(2) {
                        target.fill_rect(x, y, 1, 1, 255);
                    }
                }
                for &y in &ys {
                    for x in (0..w).step_by(2) {
                        target.fill_rect(x, y, 1, 1, 255);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LabelSpec;

    fn layout(columns: u32, rows: u32) -> Layout {
        let label = LabelSpec::Preset("niimbot-d110-30x12".into())
            .resolve()
            .unwrap();
        let grid = GridOptions {
            columns,
            rows,
            ..GridOptions::default()
        };
        Layout::new(&label, &grid).unwrap()
    }

    #[test]
    fn cells_fill_the_label_inside_the_margin() {
        let l = layout(7, 2);
        assert_eq!((l.width, l.height, l.margin, l.gap), (240, 96, 4, 4));
        assert_eq!(l.cell(0).0, 4);
        assert_eq!(l.cell(6).2, 236);
        assert_eq!(l.cell(13).3, 92);
    }

    #[test]
    fn place_centers_content() {
        let mut target = Bitmap::new(10, 10);
        let mut dot = Bitmap::new(2, 2);
        dot.fill_rect(0, 0, 2, 2, 255);
        Layout::place(&mut target, &dot, (0, 0, 10, 10), false);
        assert_eq!(target.ink_box(), Some((4, 4, 2, 2)));
    }

    #[test]
    fn too_many_cells_fail() {
        let label = LabelSpec::Preset("niimbot-d110-30x12".into())
            .resolve()
            .unwrap();
        let grid = GridOptions {
            rows: 100,
            ..GridOptions::default()
        };
        assert!(Layout::new(&label, &grid).is_err());
    }
}
