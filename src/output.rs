//! Writes bitmaps as PNG files.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use anyhow::{Context, Result};

use crate::bitmap::Bitmap;

/// Writes black ink on a transparent background, tagged with the printer's dpi.
///
/// # Arguments
///
/// * `bitmap` - The label or item.
/// * `dpi` - Resolution recorded in the PNG.
/// * `path` - Output file.
///
/// # Errors
///
/// If the file cannot be written.
pub fn write_label(bitmap: &Bitmap, dpi: f64, path: &Path) -> Result<()> {
    let rgba: Vec<u8> = bitmap.data.iter().flat_map(|&a| [0, 0, 0, a]).collect();
    let ppm = (dpi / 0.0254).round() as u32;
    write(
        path,
        bitmap.width,
        bitmap.height,
        png::ColorType::Rgba,
        Some(ppm),
        &rgba,
    )
}

/// Writes the labels zoomed in, stacked, on white with a grey outline each.
///
/// # Arguments
///
/// * `labels` - The label bitmaps, top to bottom.
/// * `scale` - Zoom factor.
/// * `path` - Output file.
///
/// # Errors
///
/// If the file cannot be written.
pub fn write_preview(labels: &[Bitmap], scale: u32, path: &Path) -> Result<()> {
    /// White space around each label, in preview pixels.
    const PAD: u32 = 16;
    /// Width of the grey outline, in preview pixels.
    const BORDER: u32 = 2;
    let scaled: Vec<Bitmap> = labels.iter().map(|l| l.scale(scale.max(1))).collect();
    let width = scaled.iter().map(|s| s.width).max().unwrap_or(0) + 2 * (PAD + BORDER);
    let height: u32 = scaled.iter().map(|s| s.height + 2 * (PAD + BORDER)).sum();
    let mut grey = vec![255u8; (width * height) as usize];
    let mut top = 0;
    for s in &scaled {
        let (x0, y0) = (PAD, top + PAD);
        let (ow, oh) = (s.width + 2 * BORDER, s.height + 2 * BORDER);
        for y in 0..oh {
            for x in 0..ow {
                let inside = x >= BORDER && y >= BORDER && x < ow - BORDER && y < oh - BORDER;
                let v = if inside {
                    255 - s.get(x - BORDER, y - BORDER)
                } else {
                    0xbb
                };
                grey[((y0 + y) * width + x0 + x) as usize] = v;
            }
        }
        top += oh + 2 * PAD;
    }
    write(path, width, height, png::ColorType::Grayscale, None, &grey)
}

/// Encodes 8-bit PNG data.
///
/// # Arguments
///
/// * `path` - Output file.
/// * `width` - Image width.
/// * `height` - Image height.
/// * `color` - Color type of `data`.
/// * `ppm` - Resolution in pixels per meter, if known.
/// * `data` - Pixel bytes, row by row.
///
/// # Errors
///
/// If the file cannot be written.
fn write(
    path: &Path,
    width: u32,
    height: u32,
    color: png::ColorType,
    ppm: Option<u32>,
    data: &[u8],
) -> Result<()> {
    let file = File::create(path).with_context(|| format!("writing {}", path.display()))?;
    let mut enc = png::Encoder::new(BufWriter::new(file), width, height);
    enc.set_color(color);
    enc.set_depth(png::BitDepth::Eight);
    if let Some(ppm) = ppm {
        enc.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
    }
    enc.write_header()?.write_image_data(data)?;
    Ok(())
}
