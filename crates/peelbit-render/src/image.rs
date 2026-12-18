//! PNG images, scaled to printer dots and reduced to black and white.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::bitmap::Bitmap;

/// Ink below this level counts as background when cropping an image.
const BACKGROUND: u8 = 16;

/// Loads a PNG as ink coverage, flattened on white and cropped to its ink.
///
/// Dark and opaque pixels get the most ink. Colors count by their brightness.
///
/// # Arguments
///
/// * `path` - The PNG file.
///
/// # Errors
///
/// If the file cannot be read or decoded, or has nothing to print.
pub fn load(path: &Path) -> Result<Bitmap> {
    let bm = load_canvas(path)?;
    crop(&bm).ok_or_else(|| anyhow::anyhow!("{}: nothing to print", path.display()))
}

/// Loads PNG ink coverage, keeping the full canvas and any transparent margins.
///
/// # Errors
/// If the file cannot be read or decoded.
pub fn load_canvas(path: &Path) -> Result<Bitmap> {
    let file = File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .with_context(|| format!("{}: not a PNG", path.display()))?;
    let size = reader
        .output_buffer_size()
        .with_context(|| format!("{}: too large", path.display()))?;
    let mut buf = vec![0; size];
    let info = reader
        .next_frame(&mut buf)
        .with_context(|| format!("decoding {}", path.display()))?;
    let channels = info.color_type.samples();
    let mut bm = Bitmap::new(info.width, info.height);
    for (i, px) in buf[..info.buffer_size()].chunks_exact(channels).enumerate() {
        let (luma, alpha) = match px {
            [g] => (*g as f64, 255.0),
            [g, a] => (*g as f64, *a as f64),
            [r, g, b] => (luma(*r, *g, *b), 255.0),
            [r, g, b, a, ..] => (luma(*r, *g, *b), *a as f64),
            [] => (255.0, 0.0),
        };
        bm.data[i] = ((255.0 - luma) * alpha / 255.0).round() as u8;
    }
    Ok(bm)
}

/// Returns the brightness of a color, 0 to 255.
///
/// # Arguments
///
/// * `r` - Red.
/// * `g` - Green.
/// * `b` - Blue.
fn luma(r: u8, g: u8, b: u8) -> f64 {
    0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64
}

/// Returns the image cropped to pixels with more ink than the background level.
///
/// # Arguments
///
/// * `bm` - The image.
fn crop(bm: &Bitmap) -> Option<Bitmap> {
    let mut mask = bm.clone();
    for v in &mut mask.data {
        *v = if *v > BACKGROUND { 255 } else { 0 };
    }
    let (x, y, w, h) = mask.ink_box()?;
    Some(bm.crop(x, y, w, h))
}

/// Scales an image to fit a box and reduces it to black and white.
///
/// # Arguments
///
/// * `src` - The image, as loaded.
/// * `side` - Longest side in dots, or None to fit `w` by `h`.
/// * `w` - Available width in dots.
/// * `h` - Available height in dots.
/// * `dither` - Spread the grey levels as dot patterns instead of cutting at half.
///
/// # Errors
///
/// If there is no room for the image.
pub fn render(src: &Bitmap, side: Option<u32>, w: u32, h: u32, dither: bool) -> Result<Bitmap> {
    if src.width == 0 || src.height == 0 {
        bail!("the image has no pixels");
    }
    let (sw, sh) = (src.width as f64, src.height as f64);
    let k = match side {
        Some(side) => side as f64 / sw.max(sh),
        None => (w as f64 / sw).min(h as f64 / sh),
    };
    if k == 0.0 {
        bail!("no room for the image");
    }
    let tw = (sw * k).round().max(1.0) as u32;
    let th = (sh * k).round().max(1.0) as u32;
    let mut grey = resample(src, tw, th);
    if dither {
        floyd_steinberg(&mut grey);
    } else {
        grey.threshold();
    }
    Ok(grey)
}

/// Resizes an image, each output dot averaging the source area it covers.
///
/// # Arguments
///
/// * `src` - The image.
/// * `tw` - Output width.
/// * `th` - Output height.
fn resample(src: &Bitmap, tw: u32, th: u32) -> Bitmap {
    let sx = src.width as f64 / tw as f64;
    let sy = src.height as f64 / th as f64;
    let mut out = Bitmap::new(tw, th);
    for ty in 0..th {
        let (y0, y1) = (ty as f64 * sy, (ty + 1) as f64 * sy);
        for tx in 0..tw {
            let (x0, x1) = (tx as f64 * sx, (tx + 1) as f64 * sx);
            let (mut sum, mut area) = (0.0, 0.0);
            for y in y0.floor() as u32..(y1.ceil() as u32).min(src.height) {
                let wy = (y1.min(y as f64 + 1.0) - y0.max(y as f64)).max(0.0);
                for x in x0.floor() as u32..(x1.ceil() as u32).min(src.width) {
                    let wx = (x1.min(x as f64 + 1.0) - x0.max(x as f64)).max(0.0);
                    sum += src.get(x, y) as f64 * wx * wy;
                    area += wx * wy;
                }
            }
            out.data[(ty * tw + tx) as usize] = (sum / area.max(f64::EPSILON)).round() as u8;
        }
    }
    out
}

/// Reduces grey levels to black and white, pushing each dot's error onto its neighbors.
///
/// # Arguments
///
/// * `bm` - The image, changed in place.
fn floyd_steinberg(bm: &mut Bitmap) {
    let (w, h) = (bm.width as usize, bm.height as usize);
    let mut level: Vec<f64> = bm.data.iter().map(|&v| v as f64).collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let new = if level[i] >= 128.0 { 255.0 } else { 0.0 };
            let err = level[i] - new;
            level[i] = new;
            let mut push = |dx: isize, dy: usize, share: f64| {
                let nx = x as isize + dx;
                if nx >= 0 && (nx as usize) < w && y + dy < h {
                    level[(y + dy) * w + nx as usize] += err * share;
                }
            };
            push(1, 0, 7.0 / 16.0);
            push(-1, 1, 3.0 / 16.0);
            push(0, 1, 5.0 / 16.0);
            push(1, 1, 1.0 / 16.0);
        }
    }
    for (v, l) in bm.data.iter_mut().zip(level) {
        *v = l as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_averages_the_area() {
        let mut src = Bitmap::new(4, 2);
        src.fill_rect(0, 0, 2, 2, 255);
        let out = resample(&src, 2, 1);
        assert_eq!(out.data, vec![255, 0]);
        let half = resample(&src, 1, 1);
        assert_eq!(half.data, vec![128]);
    }

    #[test]
    fn render_fits_and_keeps_the_aspect() {
        let mut src = Bitmap::new(40, 20);
        src.fill_rect(0, 0, 40, 20, 200);
        let out = render(&src, None, 100, 30, false).unwrap();
        assert_eq!((out.width, out.height), (60, 30));
        assert!(out.data.iter().all(|&v| v == 255));
        let fixed = render(&src, Some(10), 100, 30, false).unwrap();
        assert_eq!((fixed.width, fixed.height), (10, 5));
        let narrow = render(&Bitmap::new(1, 600), None, 100, 30, false).unwrap();
        assert_eq!((narrow.width, narrow.height), (1, 30));
    }

    #[test]
    fn dither_keeps_the_grey_level() {
        let mut src = Bitmap::new(32, 32);
        src.fill_rect(0, 0, 32, 32, 64);
        let out = render(&src, None, 32, 32, true).unwrap();
        let inked = out.data.iter().filter(|&&v| v == 255).count();
        // A quarter grey becomes about a quarter of the dots.
        assert!((200..=312).contains(&inked), "{inked}");
        assert!(out.data.iter().all(|&v| v == 0 || v == 255));
    }

    #[test]
    fn png_loads_as_ink_and_crops() {
        let dir = std::env::temp_dir().join(format!("peelbit-image-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dot.png");
        let mut bm = Bitmap::new(8, 8);
        bm.fill_rect(2, 3, 3, 2, 255);
        crate::output::write_label(&bm, 203.0, &path).unwrap();
        let loaded = load(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((loaded.width, loaded.height), (3, 2));
        assert!(loaded.data.iter().all(|&v| v == 255));
    }
}
