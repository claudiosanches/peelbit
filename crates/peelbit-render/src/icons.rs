//! Turns icon names into bitmaps sized for the label.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

use crate::bitmap::Bitmap;
use crate::config::{IconOptions, Label, Trim};
use crate::pixel::{self, Grid};
use crate::svg::{Frac, Remote, SvgIcon};

/// Icons rendered for one run.
pub struct Icons {
    /// Bitmap per icon name, as written in the config.
    pub bitmaps: HashMap<String, Bitmap>,
    /// Printer dots per pixel of the pixel icons, if any were used.
    pub dots: Option<u32>,
}

/// Where one icon comes from.
enum Source {
    /// A pixel icon.
    Pixel(Grid),
    /// A downloaded or local SVG.
    Svg(Box<SvgIcon>),
}

/// Returns the built-in pixel icons, plus the ones in `pixel_file` if set.
///
/// # Arguments
///
/// * `opts` - Icon options from the config.
/// * `base` - Folder that `pixel_file` is relative to.
///
/// # Errors
///
/// If a pixel icon file cannot be read or parsed.
pub fn pixel_set(opts: &IconOptions, base: &Path) -> Result<BTreeMap<String, Grid>> {
    let mut set = pixel::parse_set(pixel::BUILTIN_ICONS).context("built-in pixel icons")?;
    if let Some(file) = &opts.pixel_file {
        let path = base.join(file);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        set.extend(pixel::parse_set(&text).with_context(|| format!("in {}", path.display()))?);
    }
    Ok(set)
}

/// Resolves an icon name to its source.
///
/// A name ending in .svg is a file relative to `base`. A name like
/// `material-rounded:home` picks a source for that icon only.
///
/// # Arguments
///
/// * `name` - Icon name as written in the config.
/// * `opts` - Icon options from the config.
/// * `base` - Folder that local files are relative to.
/// * `pixels` - Available pixel icons.
///
/// # Errors
///
/// If the icon cannot be found, downloaded or parsed.
fn resolve(
    name: &str,
    opts: &IconOptions,
    base: &Path,
    pixels: &BTreeMap<String, Grid>,
) -> Result<Source> {
    if name.ends_with(".svg") {
        let path = base.join(name);
        let data = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        return Ok(Source::Svg(Box::new(
            SvgIcon::parse(&data).with_context(|| name.to_string())?,
        )));
    }
    let (source, icon) = name.split_once(':').unwrap_or((&opts.source, name));
    if source == "pixel" {
        let grid = pixels.get(icon).ok_or_else(|| {
            let names: Vec<&str> = pixels.keys().map(String::as_str).collect();
            anyhow!("{icon}: not a pixel icon, which are {}", names.join(", "))
        })?;
        return Ok(Source::Pixel(grid.clone()));
    }
    // weight and filled belong to the default source; other sources use their own defaults.
    let own = source == opts.source;
    let weight = opts
        .weight
        .as_ref()
        .filter(|_| own)
        .map(ToString::to_string);
    let remote = Remote::new(source, weight.as_deref(), opts.filled || !own)?;
    let data = remote.fetch(icon)?;
    Ok(Source::Svg(Box::new(
        SvgIcon::parse(&data).with_context(|| icon.to_string())?,
    )))
}

/// Loads and renders every named icon at the size set in `opts`.
///
/// # Arguments
///
/// * `names` - Icon names as written in the config, without duplicates.
/// * `opts` - Icon options from the config.
/// * `base` - Folder that local files are relative to.
/// * `label` - The label, for converting millimeters to dots.
///
/// # Errors
///
/// If an icon cannot be loaded or the size is too small to draw it.
pub fn build(names: &[&str], opts: &IconOptions, base: &Path, label: &Label) -> Result<Icons> {
    let size = label.dots(opts.size_mm);
    if size == 0 {
        bail!("icons.size_mm is too small for {} dpi", label.dpi);
    }
    let pixels = pixel_set(opts, base)?;
    let mut sources = Vec::new();
    for name in names {
        sources.push((*name, resolve(name, opts, base, &pixels)?));
    }

    // Crop boxes for SVG icons, as fractions of each image.
    let mut boxes: HashMap<&str, Frac> = HashMap::new();
    for (name, source) in &sources {
        if let Source::Svg(icon) = source {
            let full = [0.0, 0.0, 1.0, 1.0];
            let b = match opts.trim {
                Trim::None => full,
                _ => icon
                    .ink_box()
                    .ok_or_else(|| anyhow!("{name}: nothing visible"))?,
            };
            boxes.insert(name, b);
        }
    }
    if opts.trim == Trim::Set && !boxes.is_empty() {
        let x0 = boxes.values().map(|b| b[0]).fold(f64::MAX, f64::min);
        let y0 = boxes.values().map(|b| b[1]).fold(f64::MAX, f64::min);
        let x1 = boxes.values().map(|b| b[0] + b[2]).fold(0.0, f64::max);
        let y1 = boxes.values().map(|b| b[1] + b[3]).fold(0.0, f64::max);
        for b in boxes.values_mut() {
            *b = [x0, y0, x1 - x0, y1 - y0];
        }
    }

    // Pixel icons share one whole number of dots per pixel.
    let largest = sources
        .iter()
        .filter_map(|(_, s)| match s {
            Source::Pixel(g) => Some(g.width.max(g.height)),
            Source::Svg(_) => None,
        })
        .max();
    let dots = largest.map(|px| size / px);
    if dots == Some(0) {
        bail!("icons.size_mm is too small for the pixel icons");
    }

    let mut bitmaps = HashMap::new();
    for (name, source) in &sources {
        let bm = match source {
            Source::Pixel(grid) => grid.render(dots.unwrap()),
            Source::Svg(icon) => {
                let crop = boxes[name];
                let (sw, sh) = icon.size();
                let (cw, ch) = (crop[2] * sw, crop[3] * sh);
                let k = size as f64 / cw.max(ch);
                let w = ((cw * k).round() as u32).max(1);
                let h = ((ch * k).round() as u32).max(1);
                icon.render(crop, w, h)
            }
        };
        bitmaps.insert(name.to_string(), bm);
    }
    Ok(Icons { bitmaps, dots })
}
