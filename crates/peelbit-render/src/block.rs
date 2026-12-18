//! Lays out and draws blocks: icons, images, text, codes, tables, lines, rows and columns.
//!
//! Each block is drawn into the space its parent gives it. Icons, text and tables
//! keep their natural size. Images and codes grow to fill the space. A block
//! with a border or in reverse video fills the whole cell on its own, and in a row
//! or column it spans the other axis. A row or column draws its fixed blocks first
//! and splits what is left between the ones that grow.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use crate::bitmap::Bitmap;
use crate::codes::{self, BARCODE_QUIET, DATAMATRIX_QUIET, QR_QUIET};
use crate::config::{
    Align, Block, Config, Graphic, Kind, Label, Spec, TableCell, TableLines, TextPosition,
};
use crate::text::{Font, Text};

/// Warning emitted when a frame would clip its content.
const BORDER_OVERFLOW: &str = "some content is larger than the space inside its border";

/// Key of a rendered icon: its name and the bits of its size in millimeters.
pub type IconKey = (String, u64);

/// Returns the key for an icon at a size.
///
/// # Arguments
///
/// * `name` - Icon name as written in the config.
/// * `size_mm` - Icon box size.
pub fn icon_key(name: &str, size_mm: f64) -> IconKey {
    (name.to_string(), size_mm.to_bits())
}

/// Draws blocks for one run and collects what the summary reports.
pub struct Renderer<'a> {
    /// The config, for its defaults.
    pub cfg: &'a Config,
    /// The label, for converting millimeters to dots.
    pub label: &'a Label,
    /// Icons, rendered ahead at every size used.
    pub icons: &'a HashMap<IconKey, Bitmap>,
    /// The font, if any block has text.
    pub font: Option<&'a Font>,
    /// Folder that image paths are relative to.
    pub base: &'a Path,
    /// Images loaded so far, by path.
    images: HashMap<PathBuf, Bitmap>,
    /// Percentage of the requested text sizes for the current render attempt.
    text_percent: u32,
    /// Printer dots per pixel of the pixel font, once it was used.
    pub text_dots: Option<u32>,
    /// Problems worth reporting that do not stop the run.
    pub warnings: Vec<String>,
}

/// Output and diagnostics from one attempt at rendering an item.
struct RenderAttempt {
    /// The drawn item, or why it could not be drawn at this size.
    bitmap: Result<Bitmap>,
    /// Warnings from this attempt alone.
    warnings: Vec<String>,
    /// The first pixel font size used, if any.
    text_dots: Option<u32>,
}

/// A table cell's text in its final orientation.
struct CellBitmap {
    /// The ink bounds after any turn.
    bitmap: Bitmap,
    /// The row where the capitals start. Turned text is vertically centered.
    cap_top: Option<i64>,
}

impl RenderAttempt {
    /// Whether the item and any framed content fit at this size.
    fn fits(&self, w: u32, h: u32) -> bool {
        self.bitmap
            .as_ref()
            .is_ok_and(|bm| bm.width <= w && bm.height <= h)
            && !self
                .warnings
                .iter()
                .any(|warning| warning == BORDER_OVERFLOW)
    }
}

impl<'a> Renderer<'a> {
    /// Creates a renderer with the assets already loaded for the run.
    pub fn new(
        cfg: &'a Config,
        label: &'a Label,
        icons: &'a HashMap<IconKey, Bitmap>,
        font: Option<&'a Font>,
        base: &'a Path,
    ) -> Self {
        Self {
            cfg,
            label,
            icons,
            font,
            base,
            images: HashMap::new(),
            text_percent: 100,
            text_dots: None,
            warnings: Vec::new(),
        }
    }

    /// Draws a block into a space of `w` by `h` dots.
    ///
    /// # Arguments
    ///
    /// * `block` - The block.
    /// * `w` - Available width in dots.
    /// * `h` - Available height in dots.
    ///
    /// # Errors
    ///
    /// If a part of the block cannot be drawn or does not fit.
    pub fn render(&mut self, block: &Block, w: u32, h: u32) -> Result<Bitmap> {
        if !self.cfg.text.shrink || self.font.is_none() {
            return self.block(block, w, h, false, (true, true), self.cfg.grid.rotate);
        }

        let warnings = std::mem::take(&mut self.warnings);
        let text_dots = self.text_dots.take();
        let mut chosen = self.attempt(block, w, h, 100);
        if !chosen.fits(w, h) {
            let mut has_text = false;
            block.walk(&mut |part| {
                has_text |= matches!(
                    part.kind(),
                    Ok(Kind::Text(_) | Kind::Graphic(_, Some(_)) | Kind::Table(_))
                );
            });
            if has_text {
                // Redraw the whole item so captions and tables keep their layout,
                // and codes can use the room left by the smaller text.
                for percent in (0..100).step_by(10).rev() {
                    let attempt = self.attempt(block, w, h, percent);
                    if attempt.fits(w, h) {
                        chosen = attempt;
                        break;
                    }
                }
            }
        }
        self.text_percent = 100;
        self.text_dots = text_dots.or(chosen.text_dots);
        self.warnings = warnings;
        for warning in chosen.warnings {
            self.warn(&warning);
        }
        chosen.bitmap
    }

    /// Draws one candidate with fresh warning and text-size diagnostics.
    fn attempt(&mut self, block: &Block, w: u32, h: u32, percent: u32) -> RenderAttempt {
        self.text_percent = percent;
        let bitmap = self.block(block, w, h, false, (true, true), self.cfg.grid.rotate);
        RenderAttempt {
            bitmap,
            warnings: std::mem::take(&mut self.warnings),
            text_dots: self.text_dots.take(),
        }
    }

    /// Converts millimeters to whole printer dots.
    ///
    /// # Arguments
    ///
    /// * `mm` - Length in millimeters.
    fn dots(&self, mm: f64) -> u32 {
        self.label.dots(mm)
    }

    /// Gets the scaled capital height while preserving the font's minimum size.
    fn text_cap(&self, font: &Font, size_mm: f64) -> u32 {
        let size = self.dots(size_mm);
        let scaled = (u64::from(size) * u64::from(self.text_percent) / 100) as u32;
        scaled.max(size.min(font.min_cap()))
    }

    /// Draws a block, turned if it asks to be.
    ///
    /// A block turned a quarter is drawn into the space with its sides swapped,
    /// then turned, so it ends up the size the space allows.
    ///
    /// # Arguments
    ///
    /// * `block` - The block.
    /// * `w` - Available width in dots.
    /// * `h` - Available height in dots.
    /// * `in_row` - Whether the parent is a row, which makes a line vertical.
    /// * `fill` - Whether a border or reverse video spans the whole width and height.
    /// * `default_rotation` - Grid rotation in degrees for items, zero for their children.
    ///
    /// # Errors
    ///
    /// If the content cannot be drawn.
    fn block(
        &mut self,
        block: &Block,
        w: u32,
        h: u32,
        in_row: bool,
        fill: (bool, bool),
        default_rotation: u16,
    ) -> Result<Bitmap> {
        let quarters = u32::from(block.spec().rotate.unwrap_or(default_rotation) / 90);
        if quarters % 2 == 1 {
            let bm = self.framed(block, h, w, in_row, (fill.1, fill.0))?;
            return Ok(bm.turn(quarters));
        }
        let bm = self.framed(block, w, h, in_row, fill)?;
        Ok(if quarters == 2 { bm.turn(2) } else { bm })
    }

    /// Draws a block with its border, reverse video or padding.
    ///
    /// # Arguments
    ///
    /// * `block` - The block.
    /// * `w` - Available width in dots.
    /// * `h` - Available height in dots.
    /// * `in_row` - Whether the parent is a row, which makes a line vertical.
    /// * `fill` - Whether a border or reverse video spans the whole width and height.
    ///   Otherwise it wraps the content on that axis.
    ///
    /// # Errors
    ///
    /// If the content cannot be drawn.
    fn framed(
        &mut self,
        block: &Block,
        w: u32,
        h: u32,
        in_row: bool,
        fill: (bool, bool),
    ) -> Result<Bitmap> {
        let spec = block.spec();
        let style = &self.cfg.style;
        if spec.border || spec.invert {
            let line = match spec.border {
                true => self.dots(spec.line_mm.unwrap_or(style.line_mm)),
                false => 0,
            };
            let pad = self.dots(spec.padding_mm.unwrap_or(style.padding_mm));
            let radius = self.dots(spec.radius_mm.unwrap_or(style.radius_mm)) as i64;
            let inset = 2 * (line + pad);
            let (iw, ih) = (w.saturating_sub(inset), h.saturating_sub(inset));
            let content = self.content(block, &spec, iw, ih, in_row, fill)?;
            if content.width > iw || content.height > ih {
                self.warn(BORDER_OVERFLOW);
            }
            let w = if fill.0 { w } else { content.width + inset };
            let h = if fill.1 { h } else { content.height + inset };
            let (x, y) = (center(w, content.width), center(h, content.height));
            let mut bm = Bitmap::new(w, h);
            if spec.invert {
                bm.fill_round_rect(0, 0, w as i64, h as i64, radius, 255);
                bm.knock_out(&content, x, y);
            } else {
                bm.draw(&content, x, y);
                bm.frame(0, 0, w as i64, h as i64, line as i64, radius);
            }
            return Ok(bm);
        }
        // A table spends its padding inside its cells.
        let pad = match (spec.padding_mm, block.kind()?) {
            (_, Kind::Table(_)) | (None, _) => 0,
            (Some(mm), _) => self.dots(mm),
        };
        let content = self.content(
            block,
            &spec,
            w.saturating_sub(2 * pad),
            h.saturating_sub(2 * pad),
            in_row,
            fill,
        )?;
        if pad == 0 {
            return Ok(content);
        }
        let mut bm = Bitmap::new(content.width + 2 * pad, content.height + 2 * pad);
        bm.draw(&content, pad as i64, pad as i64);
        Ok(bm)
    }

    /// Draws what a block holds, without its border or padding.
    ///
    /// # Arguments
    ///
    /// * `block` - The block.
    /// * `spec` - Its fields.
    /// * `w` - Available width in dots.
    /// * `h` - Available height in dots.
    /// * `in_row` - Whether the parent is a row, which makes a line vertical.
    /// * `fill` - Whether the block is stretched to the whole width and height.
    ///
    /// # Errors
    ///
    /// If the content cannot be drawn.
    fn content(
        &mut self,
        block: &Block,
        spec: &Spec,
        w: u32,
        h: u32,
        in_row: bool,
        fill: (bool, bool),
    ) -> Result<Bitmap> {
        match block.kind()? {
            Kind::Graphic(graphic, text) => self.graphic(spec, graphic, text, w, h),
            Kind::Text(text) => {
                let size = spec
                    .text_size_mm
                    .or(spec.size_mm)
                    .unwrap_or(self.cfg.text.size_mm);
                Ok(self.text(text, size)?.bitmap)
            }
            Kind::Table(rows) => self.table(spec, rows),
            Kind::Row(blocks) => self.stack(spec, blocks, true, w, h, fill),
            Kind::Column(blocks) => self.stack(spec, blocks, false, w, h, fill),
            Kind::Line => {
                let t = self
                    .dots(spec.line_mm.unwrap_or(self.cfg.style.line_mm))
                    .max(1);
                let (lw, lh) = if in_row { (t, h) } else { (w, t) };
                let mut bm = Bitmap::new(lw, lh);
                bm.fill_rect(0, 0, lw as i64, lh as i64, 255);
                Ok(bm)
            }
        }
    }

    /// Renders text with the run's font.
    ///
    /// # Arguments
    ///
    /// * `text` - The text.
    /// * `size_mm` - Height of a capital letter.
    ///
    /// # Errors
    ///
    /// If no font is loaded or the text cannot be drawn.
    fn text(&mut self, text: &str, size_mm: f64) -> Result<Text> {
        let font = self.font.ok_or_else(|| anyhow!("no font loaded"))?;
        let rendered = font
            .render(text, self.text_cap(font, size_mm))
            .with_context(|| format!("text {text:?}"))?;
        self.text_dots = self.text_dots.or(rendered.dots);
        Ok(rendered)
    }

    /// Draws an icon, QR code or barcode, with its text if it has some.
    ///
    /// # Arguments
    ///
    /// * `spec` - The block's fields.
    /// * `graphic` - What to draw.
    /// * `text` - Text below or right of it.
    /// * `w` - Available width in dots.
    /// * `h` - Available height in dots.
    ///
    /// # Errors
    ///
    /// If the icon is missing, the code is invalid or does not fit, or the text fails.
    fn graphic(
        &mut self,
        spec: &Spec,
        graphic: Graphic,
        text: Option<&str>,
        w: u32,
        h: u32,
    ) -> Result<Bitmap> {
        let spacing = self.dots(self.cfg.text.spacing_mm);
        let position = spec.position.unwrap_or(self.cfg.text.position);
        let caption = match text {
            Some(text) => {
                let size = spec.text_size_mm.unwrap_or(self.cfg.text.size_mm);
                Some(self.text(text, size)?.bitmap)
            }
            None => None,
        };
        let (gw, gh) = match (&caption, position) {
            (Some(c), TextPosition::Below) => (w, h.saturating_sub(c.height + spacing)),
            (Some(c), TextPosition::Right) => (w.saturating_sub(c.width + spacing), h),
            (None, _) => (w, h),
        };
        let size = spec.size_mm.map(|mm| self.dots(mm));
        let bitmap = match graphic {
            Graphic::Icon(name) => {
                let size_mm = spec.size_mm.unwrap_or(self.cfg.icons.size_mm);
                self.icons
                    .get(&icon_key(name, size_mm))
                    .ok_or_else(|| anyhow!("icon {name} was not loaded"))?
                    .clone()
            }
            Graphic::Qr(data) => {
                let quiet = spec.quiet.unwrap_or(QR_QUIET);
                let code = codes::qr(data, spec.ecc.unwrap_or_default(), quiet, size, gw, gh)?;
                self.check_module(code.module, "QR code");
                code.bitmap
            }
            Graphic::DataMatrix(data) => {
                let quiet = spec.quiet.unwrap_or(DATAMATRIX_QUIET);
                let code = codes::datamatrix(data, quiet, size, gw, gh)?;
                self.check_module(code.module, "Data Matrix code");
                code.bitmap
            }
            Graphic::Image(file) => {
                let path = self.base.join(file);
                if !self.images.contains_key(&path) {
                    let loaded = crate::image::load(&path)?;
                    self.images.insert(path.clone(), loaded);
                }
                crate::image::render(&self.images[&path], size, gw, gh, spec.dither)
                    .with_context(|| format!("image {}", file.display()))?
            }
            Graphic::Barcode(data) => {
                let quiet = spec.quiet.unwrap_or(BARCODE_QUIET);
                let symbology = spec.symbology.unwrap_or_default();
                let code = codes::barcode(data, symbology, quiet, size, gw, gh)?;
                self.check_module(code.module, "barcode");
                code.bitmap
            }
        };
        Ok(match caption {
            Some(caption) => combine(&bitmap, &caption, position, spacing),
            None => bitmap,
        })
    }

    /// Warns when a code has 1 dot per module, which thermal printers blur.
    ///
    /// # Arguments
    ///
    /// * `module` - Printer dots per module.
    /// * `what` - Name of the code, for the message.
    fn check_module(&mut self, module: u32, what: &str) {
        if module < 2 {
            self.warn(&format!(
                "a {what} got 1 dot per module and may not scan: give it more room"
            ));
        }
    }

    /// Records a warning once.
    ///
    /// # Arguments
    ///
    /// * `message` - The warning.
    fn warn(&mut self, message: &str) {
        if !self.warnings.iter().any(|w| w == message) {
            self.warnings.push(message.to_string());
        }
    }

    /// Lays blocks out side by side or stacked.
    ///
    /// # Arguments
    ///
    /// * `spec` - The row or column's fields.
    /// * `blocks` - The blocks inside.
    /// * `horizontal` - True for a row, false for a column.
    /// * `w` - Available width in dots.
    /// * `h` - Available height in dots.
    ///
    /// # Errors
    ///
    /// If a block inside cannot be drawn.
    fn stack(
        &mut self,
        spec: &Spec,
        blocks: &[Block],
        horizontal: bool,
        w: u32,
        h: u32,
        fill: (bool, bool),
    ) -> Result<Bitmap> {
        let gap = self.dots(spec.gap_mm.unwrap_or(self.cfg.style.gap_mm));
        let along = |bm: &Bitmap| if horizontal { bm.width } else { bm.height };
        let across = |bm: &Bitmap| if horizontal { bm.height } else { bm.width };
        let (main, cross) = if horizontal { (w, h) } else { (h, w) };
        let line_t = self.dots(self.cfg.style.line_mm).max(1);
        let span_across = (!horizontal, horizontal);
        // A stack that is not stretched across is as thick as its widest block, so
        // borders and reverse video inside it span that instead of the whole space.
        let stretched = if horizontal { fill.1 } else { fill.0 };
        let first = if stretched {
            span_across
        } else {
            (false, false)
        };

        let mut drawn: Vec<Option<Bitmap>> = vec![None; blocks.len()];
        let mut used = gap * (blocks.len() as u32 - 1);
        let mut growing = Vec::new();
        for (i, block) in blocks.iter().enumerate() {
            if is_line(block) {
                let t = block
                    .spec()
                    .line_mm
                    .map_or(line_t, |mm| self.dots(mm).max(1));
                used += t;
            } else if grows(block) {
                growing.push(i);
            } else {
                let bm = self.block(block, w, h, horizontal, first, 0)?;
                used += along(&bm);
                drawn[i] = Some(bm);
            }
        }
        let left = main.saturating_sub(used);
        let count = growing.len() as u32;
        for (k, &i) in growing.iter().enumerate() {
            let share = left / count + u32::from((k as u32) < left % count);
            let (bw, bh) = if horizontal {
                (share, cross)
            } else {
                (cross, share)
            };
            let mut bm = self.block(&blocks[i], bw, bh, horizontal, (true, true), 0)?;
            // An explicit grow keeps its whole share, with the content centered.
            if blocks[i].spec().grow && along(&bm) < share {
                let mut wide = if horizontal {
                    Bitmap::new(share, bm.height)
                } else {
                    Bitmap::new(bm.width, share)
                };
                let off = center(share, along(&bm));
                match horizontal {
                    true => wide.draw(&bm, off, 0),
                    false => wide.draw(&bm, 0, off),
                }
                bm = wide;
            }
            drawn[i] = Some(bm);
        }
        if !stretched {
            let thick = drawn.iter().flatten().map(across).max().unwrap_or(0);
            let (bw, bh) = if horizontal { (w, thick) } else { (thick, h) };
            for (i, block) in blocks.iter().enumerate() {
                if drawn[i].is_some() && !grows(block) && spans(block) {
                    drawn[i] = Some(self.block(block, bw, bh, horizontal, span_across, 0)?);
                }
            }
        }
        // Lines run across the other blocks, or the whole space if there are none.
        let span = drawn.iter().flatten().map(across).max().unwrap_or(cross);
        for (i, block) in blocks.iter().enumerate() {
            if is_line(block) {
                let (bw, bh) = if horizontal { (w, span) } else { (span, h) };
                drawn[i] = Some(self.block(block, bw, bh, horizontal, (true, true), 0)?);
            }
        }

        let drawn: Vec<Bitmap> = drawn.into_iter().flatten().collect();
        let length = drawn.iter().map(along).sum::<u32>() + gap * (drawn.len() as u32 - 1);
        let thick = drawn.iter().map(across).max().unwrap_or(0);
        let mut bm = if horizontal {
            Bitmap::new(length, thick)
        } else {
            Bitmap::new(thick, length)
        };
        let align = spec.align.unwrap_or_default();
        let mut pos = 0;
        for part in &drawn {
            let off = match align {
                Align::Start => 0,
                Align::Center => (thick - across(part)) / 2,
                Align::End => thick - across(part),
            } as i64;
            if horizontal {
                bm.draw(part, pos, off);
            } else {
                bm.draw(part, off, pos);
            }
            pos += (along(part) + gap) as i64;
        }
        Ok(bm)
    }

    /// Draws a table of text cells with the lines it asks for.
    ///
    /// Upright cells share a baseline and leave room for descenders. Turned cells
    /// use their rotated ink bounds and are centered vertically in the row.
    ///
    /// # Arguments
    ///
    /// * `spec` - The table's fields.
    /// * `rows` - Rows of cell text. Short rows get empty cells.
    ///
    /// # Errors
    ///
    /// If a cell's text cannot be drawn.
    fn table(&mut self, spec: &Spec, rows: &[Vec<TableCell>]) -> Result<Bitmap> {
        let style = &self.cfg.style;
        let size_mm = spec.text_size_mm.unwrap_or(self.cfg.text.size_mm);
        let t = self.dots(spec.line_mm.unwrap_or(style.line_mm)) as i64;
        let pad = self.dots(spec.padding_mm.unwrap_or(style.padding_mm)) as i64;
        let lines = spec.lines.unwrap_or_default();
        let align = spec.align.unwrap_or(Align::Start);
        let font = self.font.ok_or_else(|| anyhow!("no font loaded"))?;
        let (cap, descent) = font.metrics(self.text_cap(font, size_mm));
        let (cap, descent) = (cap as i64, descent as i64);

        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut cells = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            let mut out = Vec::with_capacity(columns);
            for j in 0..columns {
                let drawn = match row.get(j) {
                    Some(cell) if !cell.text().trim().is_empty() => {
                        let text = self
                            .text(cell.text(), size_mm)
                            .with_context(|| format!("table[{i}][{j}]"))?;
                        let quarters = cell.quarters();
                        Some(if quarters == 0 {
                            CellBitmap {
                                bitmap: text.bitmap,
                                cap_top: Some(i64::from(text.cap_top)),
                            }
                        } else {
                            CellBitmap {
                                bitmap: text.bitmap.turn(quarters),
                                cap_top: None,
                            }
                        })
                    }
                    _ => None,
                };
                out.push(drawn);
            }
            cells.push(out);
        }

        let outer = matches!(lines, TableLines::All | TableLines::Outer) as i64 * t;
        let inner_v = matches!(lines, TableLines::All | TableLines::Inner) as i64 * t;
        let inner_h = matches!(
            lines,
            TableLines::All | TableLines::Inner | TableLines::Rows
        ) as i64
            * t;
        let col_w: Vec<i64> = (0..columns)
            .map(|j| {
                cells
                    .iter()
                    .filter_map(|row| row[j].as_ref())
                    .map(|c| c.bitmap.width as i64)
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        // Keep upright text on a common capital line. A taller turned cell
        // increases the row height around the upright text.
        let extents: Vec<(i64, i64)> = cells
            .iter()
            .map(|row| {
                let (mut above, mut below, mut turned_height) = (0, cap + descent, 0);
                for cell in row.iter().flatten() {
                    let height = i64::from(cell.bitmap.height);
                    if let Some(top) = cell.cap_top {
                        above = above.max(top);
                        below = below.max(height - top);
                    } else {
                        turned_height = turned_height.max(height);
                    }
                }
                let upright_height = above + below;
                let height = upright_height.max(turned_height);
                (above + (height - upright_height) / 2, height)
            })
            .collect();

        let width = 2 * outer
            + col_w.iter().map(|w| w + 2 * pad).sum::<i64>()
            + inner_v * (columns as i64 - 1);
        let height = 2 * outer
            + extents.iter().map(|(_, h)| h + 2 * pad).sum::<i64>()
            + inner_h * (rows.len() as i64 - 1);
        let mut bm = Bitmap::new(width as u32, height as u32);
        bm.frame(0, 0, width, height, outer, 0);

        let mut y = outer;
        for (i, row) in cells.iter().enumerate() {
            let (cap_line, height) = extents[i];
            if i > 0 {
                bm.fill_rect(0, y, width, inner_h, 255);
                y += inner_h;
            }
            let mut x = outer;
            for (j, cell) in row.iter().enumerate() {
                if j > 0 {
                    bm.fill_rect(x, y, inner_v, height + 2 * pad, 255);
                    x += inner_v;
                }
                if let Some(cell) = cell {
                    let room = col_w[j] - i64::from(cell.bitmap.width);
                    let dx = match align {
                        Align::Start => 0,
                        Align::Center => room / 2,
                        Align::End => room,
                    };
                    let dy = match cell.cap_top {
                        Some(top) => cap_line - top,
                        None => (height - i64::from(cell.bitmap.height)) / 2,
                    };
                    bm.draw(&cell.bitmap, x + pad + dx, y + pad + dy);
                }
                x += col_w[j] + 2 * pad;
            }
            y += height + 2 * pad;
        }
        Ok(bm)
    }
}

/// Returns the offset that centers `inner` in `outer`, negative if it overflows.
///
/// # Arguments
///
/// * `outer` - Size of the space.
/// * `inner` - Size of what goes in it.
fn center(outer: u32, inner: u32) -> i64 {
    (outer as i64 - inner as i64) / 2
}

/// Whether a block is a line.
///
/// # Arguments
///
/// * `block` - The block.
fn is_line(block: &Block) -> bool {
    matches!(block.kind(), Ok(Kind::Line)) && !block.spec().border && !block.spec().invert
}

/// Whether a block's drawing depends on being stretched across its stack: a border,
/// reverse video, or a row or column that may hold them.
///
/// # Arguments
///
/// * `block` - The block.
fn spans(block: &Block) -> bool {
    let spec = block.spec();
    spec.border || spec.invert || matches!(block.kind(), Ok(Kind::Row(_) | Kind::Column(_)))
}

/// Whether a block grows to fill the space it is given.
///
/// # Arguments
///
/// * `block` - The block.
fn grows(block: &Block) -> bool {
    let spec = block.spec();
    if spec.grow {
        return true;
    }
    match block.kind() {
        Ok(Kind::Graphic(Graphic::Qr(_) | Graphic::DataMatrix(_) | Graphic::Image(_), _)) => {
            spec.size_mm.is_none()
        }
        Ok(Kind::Graphic(Graphic::Barcode(_), _)) => true,
        Ok(Kind::Row(blocks) | Kind::Column(blocks)) => blocks.iter().any(grows),
        _ => false,
    }
}

/// Puts text below or right of a graphic, centered on the other axis.
///
/// # Arguments
///
/// * `graphic` - The icon, QR code or barcode.
/// * `text` - The rendered text.
/// * `position` - Where the text goes.
/// * `spacing` - Dots between graphic and text.
pub fn combine(graphic: &Bitmap, text: &Bitmap, position: TextPosition, spacing: u32) -> Bitmap {
    match position {
        TextPosition::Below => {
            let w = graphic.width.max(text.width);
            let mut bm = Bitmap::new(w, graphic.height + spacing + text.height);
            bm.draw(graphic, center(w, graphic.width), 0);
            bm.draw(
                text,
                center(w, text.width),
                (graphic.height + spacing) as i64,
            );
            bm
        }
        TextPosition::Right => {
            let h = graphic.height.max(text.height);
            let mut bm = Bitmap::new(graphic.width + spacing + text.width, h);
            bm.draw(graphic, 0, center(h, graphic.height));
            bm.draw(
                text,
                (graphic.width + spacing) as i64,
                center(h, text.height),
            );
            bm
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Renders one block from a TOML item into a space of `w` by `h` dots.
    ///
    /// # Arguments
    ///
    /// * `item` - The block as a TOML inline table.
    /// * `w` - Available width in dots.
    /// * `h` - Available height in dots.
    fn draw(item: &str, w: u32, h: u32) -> Bitmap {
        draw_with_grid_rotation(item, w, h, 0)
    }

    /// Draws one item with the given default grid rotation in degrees.
    fn draw_with_grid_rotation(item: &str, w: u32, h: u32, rotate: u16) -> Bitmap {
        let cfg: Config = toml::from_str(&format!(
            "label = 'niimbot-d110-30x12'\nitems = [{item}]\n[grid]\nrotate = {rotate}"
        ))
        .unwrap();
        cfg.items[0].validate("items[0]", false).unwrap();
        let label = cfg.label.as_ref().unwrap().resolve().unwrap();
        let font = Font::load("pixel", Path::new("")).unwrap();
        let icons = HashMap::new();
        let mut renderer = Renderer::new(&cfg, &label, &icons, Some(&font), Path::new(""));
        renderer.render(&cfg.items[0], w, h).unwrap()
    }

    #[test]
    fn border_fills_the_cell_on_its_own() {
        let bm = draw("{ text = 'A', border = true }", 100, 50);
        assert_eq!((bm.width, bm.height), (100, 50));
        assert_eq!((bm.get(0, 0), bm.get(99, 49), bm.get(50, 3)), (255, 255, 0));
    }

    #[test]
    fn shrink_fits_a_row_and_preserves_whole_pixel_dots() {
        let item = "{ row = [{ text = 'LEFT' }, { text = 'RIGHT' }], border = true }";
        let mut cfg: Config = toml::from_str(&format!(
            "label = 'niimbot-d110-30x12'\nitems = [{item}]\n[text]\nshrink = true"
        ))
        .unwrap();
        let label = cfg.label.as_ref().unwrap().resolve().unwrap();
        let font = Font::load("pixel", Path::new("")).unwrap();
        let icons = HashMap::new();
        let mut renderer = Renderer::new(&cfg, &label, &icons, Some(&font), Path::new(""));
        let shrunk = renderer.render(&cfg.items[0], 84, 43).unwrap();
        assert!(renderer.warnings.is_empty(), "{:?}", renderer.warnings);
        assert_eq!(renderer.text_dots, Some(1));

        cfg.text.shrink = false;
        cfg.text.size_mm = 0.9;
        let mut renderer = Renderer::new(&cfg, &label, &icons, Some(&font), Path::new(""));
        assert_eq!(shrunk, renderer.render(&cfg.items[0], 84, 43).unwrap());
    }

    #[test]
    fn border_in_a_column_spans_its_width_only() {
        let bm = draw(
            "{ column = [{ text = 'A', border = true }, { text = 'B' }] }",
            100,
            80,
        );
        // A is 14 dots tall, inside 2 dots of line and 4 of padding per side.
        let gap = 8;
        assert_eq!((bm.width, bm.height), (100, 14 + 12 + gap + 14));
    }

    #[test]
    fn column_in_a_row_keeps_its_own_width() {
        let bm = draw(
            "{ row = [{ qr = 'HI' }, { column = [{ text = 'A', invert = true }, { text = 'BBB' }] }] }",
            240,
            88,
        );
        // The QR code keeps 3 dots per module. The header spans BBB, 34 dots, and
        // the column, 44 dots tall, is centered.
        assert_eq!(bm.height, 75);
        assert_eq!(bm.width, 75 + 8 + 34);
        let (x, y) = (75 + 8, (75 - 44) / 2);
        assert_eq!((bm.get(x, y), bm.get(x + 33, y)), (255, 255));
    }

    #[test]
    fn qr_takes_what_the_text_leaves() {
        let bm = draw("{ row = [{ qr = 'HI' }, { text = 'WIFI' }] }", 240, 88);
        // Version 1 is 25 modules with the quiet zone: 3 dots each in 88.
        assert_eq!(bm.height, 75);
        assert!(bm.width > 75);
    }

    #[test]
    fn grow_keeps_its_share() {
        let bm = draw(
            "{ row = [{ text = 'A', grow = true }, { text = 'B' }] }",
            100,
            20,
        );
        assert_eq!(bm.width, 100);
    }

    #[test]
    fn table_rows_share_a_height() {
        let bm = draw("{ table = [['A', 'B'], ['C', 'g']] }", 200, 96);
        // Cells are 10 x 14 dots with room for 4 dots of descender, 4 of padding
        // per side, and 2 dot lines around and between them.
        assert_eq!(
            (bm.width, bm.height),
            (2 + 18 + 2 + 18 + 2, 2 + 26 + 2 + 26 + 2)
        );
    }

    #[test]
    fn turned_table_cell_sets_the_row_height_and_keeps_other_text_upright() {
        let table = draw(
            "{ table = [[{ text = 'ABC', rotate = 90 }, 'B']], padding_mm = 0, lines = 'none' }",
            120,
            70,
        );
        let turned = draw("{ text = 'ABC', rotate = 90 }", 120, 70);
        let upright = draw("{ text = 'B' }", 120, 70);
        let mut expected = Bitmap::new(turned.width + upright.width, turned.height);
        expected.draw(&turned, 0, 0);
        // Center the upright cell's 14-dot capital height and 4-dot descender room.
        expected.draw(
            &upright,
            turned.width as i64,
            (turned.height as i64 - 18) / 2,
        );
        assert_eq!(table, expected);
    }

    #[test]
    fn turned_blocks_swap_their_sides() {
        let plain = draw("{ text = 'AB' }", 100, 50);
        for rotate in [90, 270] {
            let bm = draw(&format!("{{ text = 'AB', rotate = {rotate} }}"), 100, 50);
            assert_eq!((bm.width, bm.height), (plain.height, plain.width));
        }
        let bm = draw("{ text = 'AB', rotate = 180 }", 100, 50);
        assert_eq!(bm, plain.turn(2));
        assert_eq!(draw("{ text = 'AB', rotate = 90 }", 100, 50), plain.turn(1));
    }

    #[test]
    fn grid_rotation_turns_the_item_with_its_children_and_allows_an_override() {
        let item = "{ border = true, row = [{ text = 'AB', rotate = 180 }, { text = 'C' }] }";
        let turned = draw_with_grid_rotation(item, 120, 70, 90);
        assert_eq!(turned, draw(item, 70, 120).turn(1));

        let upright = item.replacen("{", "{ rotate = 0,", 1);
        assert_eq!(
            draw_with_grid_rotation(&upright, 120, 70, 90),
            draw(item, 120, 70)
        );
    }

    #[test]
    fn turned_barcodes_run_along_a_tall_space() {
        let bm = draw("{ barcode = 'A', rotate = 90 }", 80, 200);
        // 66 modules with the quiet zones get 3 dots each in 200, and the bars
        // span the 80 dots across.
        assert_eq!((bm.width, bm.height), (80, 198));
    }

    #[test]
    fn turned_borders_span_the_row() {
        let bm = draw(
            "{ row = [{ text = 'AB', border = true, rotate = 270 }, { text = 'CDEFG' }] }",
            200,
            60,
        );
        // Turned, the frame spans the row's 60 dots and wraps the text's 14 dots
        // tall line, inside 2 dots of line and 4 of padding per side.
        assert_eq!(bm.height, 60);
        assert_eq!((bm.get(25, 30), bm.get(26, 30)), (255, 0));
    }

    #[test]
    fn line_spans_the_row() {
        let bm = draw(
            "{ row = [{ text = 'A' }, { line = true }, { text = 'B' }] }",
            100,
            50,
        );
        assert_eq!(bm.height, 14);
        assert_eq!(bm.get(10 + 8, 0), 255);
    }
}
