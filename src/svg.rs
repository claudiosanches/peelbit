//! SVG icons: Material Symbols and Phosphor from jsDelivr, or local files.

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{ImageHrefResolver, Options, Resolvers, Tree};

use crate::bitmap::Bitmap;

/// Version of the `@material-symbols/svg-*` npm packages to download from.
const MATERIAL_VERSION: &str = "0.50.0";
/// Version of the `@phosphor-icons/core` npm package to download from.
const PHOSPHOR_VERSION: &str = "2.1.1";
/// Weights published by Phosphor.
const PHOSPHOR_WEIGHTS: [&str; 6] = ["thin", "light", "regular", "bold", "fill", "duotone"];

/// A region of an image as fractions of its size: x, y, width, height.
pub type Frac = [f64; 4];

/// A downloadable icon set.
#[derive(Clone, Debug, PartialEq)]
pub enum Remote {
    /// Material Symbols.
    Material {
        /// rounded, sharp or outlined.
        style: String,
        /// 100 to 700.
        weight: u32,
        /// The filled variant.
        filled: bool,
    },
    /// Phosphor Icons.
    Phosphor {
        /// thin, light, regular, bold, fill or duotone.
        weight: String,
    },
}

impl Remote {
    /// Builds a set from its config values.
    ///
    /// # Arguments
    ///
    /// * `source` - `material-rounded`, `material-sharp`, `material-outlined` or `phosphor`.
    /// * `weight` - A number for Material, a name for Phosphor. None for the default.
    /// * `filled` - Material only: the filled variant.
    ///
    /// # Errors
    ///
    /// If the source, style or weight is unknown.
    pub fn new(source: &str, weight: Option<&str>, filled: bool) -> Result<Remote> {
        if let Some(style) = source.strip_prefix("material-") {
            if !["rounded", "sharp", "outlined"].contains(&style) {
                bail!("unknown Material style {style:?}");
            }
            let weight: u32 = weight.unwrap_or("700").parse().unwrap_or(0);
            if !(100..=700).contains(&weight) || !weight.is_multiple_of(100) {
                bail!("Material weight must be 100 to 700 in steps of 100");
            }
            return Ok(Remote::Material {
                style: style.into(),
                weight,
                filled,
            });
        }
        if source == "phosphor" {
            let weight = weight.unwrap_or("fill");
            if !PHOSPHOR_WEIGHTS.contains(&weight) {
                bail!("Phosphor weight must be one of {PHOSPHOR_WEIGHTS:?}");
            }
            return Ok(Remote::Phosphor {
                weight: weight.into(),
            });
        }
        bail!("unknown icon source {source:?}")
    }

    /// Returns the cache folder name for this set.
    fn key(&self) -> String {
        match self {
            Remote::Material {
                style,
                weight,
                filled,
            } => format!(
                "material-{style}-{weight}{}",
                if *filled { "-fill" } else { "" }
            ),
            Remote::Phosphor { weight } => format!("phosphor-{weight}"),
        }
    }

    /// Returns the download URL of an icon.
    ///
    /// # Arguments
    ///
    /// * `name` - Icon name in the set.
    fn url(&self, name: &str) -> String {
        match self {
            Remote::Material {
                style,
                weight,
                filled,
            } => format!(
                "https://cdn.jsdelivr.net/npm/@material-symbols/svg-{weight}@{MATERIAL_VERSION}/{style}/{name}{}.svg",
                if *filled { "-fill" } else { "" }
            ),
            Remote::Phosphor { weight } => {
                let suffix = if weight == "regular" {
                    String::new()
                } else {
                    format!("-{weight}")
                };
                format!(
                    "https://cdn.jsdelivr.net/npm/@phosphor-icons/core@{PHOSPHOR_VERSION}/assets/{weight}/{name}{suffix}.svg"
                )
            }
        }
    }

    /// Reads an icon from the cache, downloading it first if needed.
    ///
    /// # Arguments
    ///
    /// * `name` - Icon name in the set.
    ///
    /// # Errors
    ///
    /// If the name is invalid, the icon does not exist, or the download or cache fails.
    pub fn fetch(&self, name: &str) -> Result<Vec<u8>> {
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        {
            bail!("{name:?} is not a valid icon name");
        }
        let cached = cache_dir()?.join(self.key()).join(format!("{name}.svg"));
        if let Ok(data) = std::fs::read(&cached) {
            return Ok(data);
        }
        let data = match ureq::get(&self.url(name)).call() {
            Ok(mut res) => res.body_mut().read_to_vec()?,
            Err(ureq::Error::StatusCode(code)) => {
                bail!("{name}: not found in {} (HTTP {code})", self.key())
            }
            Err(e) => return Err(e).with_context(|| format!("downloading {name}")),
        };
        std::fs::create_dir_all(cached.parent().unwrap())?;
        std::fs::write(&cached, &data)?;
        Ok(data)
    }
}

/// Returns the folder for downloaded icons: `$XDG_CACHE_HOME/peelbit`, else
/// `%LOCALAPPDATA%\peelbit` on Windows and `~/.cache/peelbit` elsewhere.
///
/// # Errors
///
/// If none of those variables is set.
fn cache_dir() -> Result<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("{name} is not set"))
    };
    let base = match var("XDG_CACHE_HOME") {
        Ok(dir) => dir,
        Err(_) if cfg!(windows) => var("LOCALAPPDATA")?,
        Err(_) => var("HOME")?.join(".cache"),
    };
    Ok(base.join("peelbit"))
}

/// A parsed SVG icon.
pub struct SvgIcon {
    /// The parsed document.
    tree: Tree,
}

impl SvgIcon {
    /// Parses SVG data. Images linked from the file are ignored.
    ///
    /// # Arguments
    ///
    /// * `data` - The SVG file contents.
    ///
    /// # Errors
    ///
    /// If the data is not a valid SVG.
    pub fn parse(data: &[u8]) -> Result<SvgIcon> {
        let resolvers = Resolvers {
            image_href: ImageHrefResolver {
                resolve_data: Box::new(|_, _, _, _| None),
                resolve_string: Box::new(|_, _, _| None),
            },
            ..Resolvers::default()
        };
        let tree = Tree::from_data(data, &Options::default(), &resolvers)?;
        Ok(SvgIcon { tree })
    }

    /// Returns the width and height of the image in its own units.
    pub fn size(&self) -> (f64, f64) {
        let size = self.tree.size();
        (size.width() as f64, size.height() as f64)
    }

    /// Returns the inked area as fractions of the image, or None if nothing is drawn.
    pub fn ink_box(&self) -> Option<Frac> {
        let (w, h) = self.size();
        let k = 512.0 / w.max(h);
        let (pw, ph) = (
            (w * k).round().max(1.0) as u32,
            (h * k).round().max(1.0) as u32,
        );
        let bm = self.render([0.0, 0.0, 1.0, 1.0], pw, ph);
        let (x, y, bw, bh) = bm.ink_box()?;
        let (pw, ph) = (pw as f64, ph as f64);
        Some([x as f64 / pw, y as f64 / ph, bw as f64 / pw, bh as f64 / ph])
    }

    /// Renders part of the image into a bitmap. Every color counts as ink.
    ///
    /// # Arguments
    ///
    /// * `crop` - Region to show, as fractions of the image.
    /// * `w` - Bitmap width in dots.
    /// * `h` - Bitmap height in dots.
    ///
    /// # Panics
    ///
    /// If `w` or `h` is zero.
    pub fn render(&self, crop: Frac, w: u32, h: u32) -> Bitmap {
        let (sw, sh) = self.size();
        let (cx, cy, cw, ch) = (crop[0] * sw, crop[1] * sh, crop[2] * sw, crop[3] * sh);
        let (kx, ky) = (w as f64 / cw, h as f64 / ch);
        let mut pixmap = Pixmap::new(w, h).expect("non-zero size");
        let ts = Transform::from_row(
            kx as f32,
            0.0,
            0.0,
            ky as f32,
            (-cx * kx) as f32,
            (-cy * ky) as f32,
        );
        resvg::render(&self.tree, ts, &mut pixmap.as_mut());
        Bitmap {
            width: w,
            height: h,
            data: pixmap.data().chunks_exact(4).map(|px| px[3]).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect x="2" y="2" width="6" height="6"/></svg>"#;

    #[test]
    fn ink_box_finds_the_shape() {
        let icon = SvgIcon::parse(SQUARE).unwrap();
        let b = icon.ink_box().unwrap();
        assert!((b[0] - 0.2).abs() < 0.01 && (b[2] - 0.6).abs() < 0.01);
    }

    #[test]
    fn render_crop_fills_the_bitmap() {
        let icon = SvgIcon::parse(SQUARE).unwrap();
        let bm = icon.render([0.2, 0.2, 0.6, 0.6], 12, 12);
        assert!(bm.data.iter().all(|v| *v == 255));
    }

    #[test]
    fn urls_match_the_cdn_layout() {
        let m = Remote::new("material-rounded", None, true).unwrap();
        assert!(
            m.url("mic_off")
                .ends_with("/svg-700@0.50.0/rounded/mic_off-fill.svg")
        );
        let p = Remote::new("phosphor", Some("regular"), true).unwrap();
        assert!(p.url("play").ends_with("/assets/regular/play.svg"));
        assert!(Remote::new("material-rounded", Some("750"), true).is_err());
    }
}
