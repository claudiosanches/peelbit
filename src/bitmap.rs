//! Single-channel images with one value per printer dot.

/// Ink coverage per printer dot: 0 is blank, 255 is full ink.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    /// Width in dots.
    pub width: u32,
    /// Height in dots.
    pub height: u32,
    /// Coverage values, row by row from the top left.
    pub data: Vec<u8>,
}

impl Bitmap {
    /// Creates a blank bitmap.
    ///
    /// # Arguments
    ///
    /// * `width` - Width in dots.
    /// * `height` - Height in dots.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0; width as usize * height as usize],
        }
    }

    /// Returns the coverage at a dot.
    ///
    /// # Arguments
    ///
    /// * `x` - Column, from the left.
    /// * `y` - Row, from the top.
    ///
    /// # Panics
    ///
    /// If the dot is outside the bitmap.
    pub fn get(&self, x: u32, y: u32) -> u8 {
        self.data[(y * self.width + x) as usize]
    }

    /// Fills a rectangle, clipped to the bitmap.
    ///
    /// # Arguments
    ///
    /// * `x` - Left edge in dots. May be negative.
    /// * `y` - Top edge in dots. May be negative.
    /// * `w` - Width in dots.
    /// * `h` - Height in dots.
    /// * `value` - Coverage to set.
    pub fn fill_rect(&mut self, x: i64, y: i64, w: i64, h: i64, value: u8) {
        let (x0, y0) = (x.max(0), y.max(0));
        let x1 = (x + w).min(self.width as i64);
        let y1 = (y + h).min(self.height as i64);
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.data[(yy * self.width as i64 + xx) as usize] = value;
            }
        }
    }

    /// Draws another bitmap on top, keeping the darker value at each dot.
    ///
    /// # Arguments
    ///
    /// * `src` - Bitmap to draw.
    /// * `x` - Where the left edge of `src` goes. May be negative.
    /// * `y` - Where the top edge of `src` goes. May be negative.
    pub fn draw(&mut self, src: &Bitmap, x: i64, y: i64) {
        self.blend(src, x, y, |dst, ink| dst.max(ink));
    }

    /// Clears the ink of another bitmap out of this one.
    ///
    /// # Arguments
    ///
    /// * `src` - Bitmap whose ink is removed.
    /// * `x` - Where the left edge of `src` goes. May be negative.
    /// * `y` - Where the top edge of `src` goes. May be negative.
    pub fn knock_out(&mut self, src: &Bitmap, x: i64, y: i64) {
        self.blend(src, x, y, |dst, ink| dst.min(255 - ink));
    }

    /// Combines another bitmap into this one dot by dot, clipped to this bitmap.
    ///
    /// # Arguments
    ///
    /// * `src` - Bitmap to combine.
    /// * `x` - Where the left edge of `src` goes. May be negative.
    /// * `y` - Where the top edge of `src` goes. May be negative.
    /// * `f` - Takes this bitmap's value and the value of `src`, returns the new value.
    fn blend(&mut self, src: &Bitmap, x: i64, y: i64, f: impl Fn(u8, u8) -> u8) {
        for sy in 0..src.height {
            let dy = y + sy as i64;
            if dy < 0 || dy >= self.height as i64 {
                continue;
            }
            for sx in 0..src.width {
                let dx = x + sx as i64;
                if dx < 0 || dx >= self.width as i64 {
                    continue;
                }
                let i = (dy * self.width as i64 + dx) as usize;
                self.data[i] = f(self.data[i], src.get(sx, sy));
            }
        }
    }

    /// Returns the bounding box of all ink as (x, y, width, height), or None if blank.
    pub fn ink_box(&self) -> Option<(u32, u32, u32, u32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.get(x, y) > 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        (x0 < x1).then(|| (x0, y0, x1 - x0, y1 - y0))
    }

    /// Returns a copy of a region.
    ///
    /// # Arguments
    ///
    /// * `x` - Left edge of the region.
    /// * `y` - Top edge of the region.
    /// * `w` - Width of the region.
    /// * `h` - Height of the region.
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Bitmap {
        let mut out = Bitmap::new(w, h);
        out.draw(self, -(x as i64), -(y as i64));
        out
    }

    /// Sets every dot to 0 or 255, splitting at half coverage.
    pub fn threshold(&mut self) {
        for v in &mut self.data {
            *v = if *v >= 128 { 255 } else { 0 };
        }
    }

    /// Returns a copy scaled up by a whole factor, each dot becoming a square block.
    ///
    /// # Arguments
    ///
    /// * `factor` - Size of each block in dots.
    pub fn scale(&self, factor: u32) -> Bitmap {
        let mut out = Bitmap::new(self.width * factor, self.height * factor);
        for y in 0..self.height {
            for x in 0..self.width {
                let v = self.get(x, y);
                if v > 0 {
                    out.fill_rect(
                        (x * factor) as i64,
                        (y * factor) as i64,
                        factor as i64,
                        factor as i64,
                        v,
                    );
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_clips_and_keeps_darker() {
        let mut dst = Bitmap::new(3, 3);
        dst.fill_rect(0, 0, 3, 1, 100);
        let mut src = Bitmap::new(2, 2);
        src.fill_rect(0, 0, 2, 2, 200);
        dst.draw(&src, 2, -1);
        assert_eq!(dst.get(2, 0), 200);
        assert_eq!(dst.get(1, 0), 100);
        assert_eq!(dst.get(2, 1), 0);
    }

    #[test]
    fn knock_out_clears_ink() {
        let mut dst = Bitmap::new(2, 1);
        dst.fill_rect(0, 0, 2, 1, 255);
        let mut src = Bitmap::new(1, 1);
        src.fill_rect(0, 0, 1, 1, 255);
        dst.knock_out(&src, 1, 0);
        assert_eq!(dst.data, vec![255, 0]);
    }

    #[test]
    fn ink_box_finds_the_ink() {
        let mut bm = Bitmap::new(5, 4);
        assert_eq!(bm.ink_box(), None);
        bm.fill_rect(1, 2, 3, 1, 255);
        assert_eq!(bm.ink_box(), Some((1, 2, 3, 1)));
        assert_eq!(bm.crop(1, 2, 3, 1).data, vec![255; 3]);
    }

    #[test]
    fn scale_makes_blocks() {
        let mut bm = Bitmap::new(2, 1);
        bm.fill_rect(1, 0, 1, 1, 255);
        let big = bm.scale(2);
        assert_eq!((big.width, big.height), (4, 2));
        assert_eq!(big.data, vec![0, 0, 255, 255, 0, 0, 255, 255]);
    }
}
