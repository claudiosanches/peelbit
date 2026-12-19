//! SVG icons: Material Symbols and Phosphor from npm, or local files.

use std::path::PathBuf;

use anyhow::{Result, anyhow, bail};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{ImageHrefResolver, Options, Resolvers, Tree};

use crate::bitmap::Bitmap;
use crate::npm::{self, Package};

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

    /// Returns the npm package of the set, the folder its icons are in, and the
    /// suffix of their file names.
    fn place(&self) -> (&'static Package, String, String) {
        let (package, dir, suffix) = match self {
            Remote::Material {
                style,
                weight,
                filled,
            } => (
                format!("@material-symbols/svg-{weight}"),
                style.clone(),
                if *filled { "-fill" } else { "" }.to_string(),
            ),
            Remote::Phosphor { weight } => (
                "@phosphor-icons/core".to_string(),
                format!("assets/{weight}"),
                match weight.as_str() {
                    "regular" => String::new(),
                    w => format!("-{w}"),
                },
            ),
        };
        let package = npm::package(&package).expect("every set's package is pinned");
        (package, dir, suffix)
    }

    /// Reads an icon from the set's npm package, downloading the package on first use.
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
        let cache = cache_dir()?;
        let (package, dir, suffix) = self.place();
        if let Some(data) = package.read(&format!("{dir}/{name}{suffix}.svg"), &cache)? {
            return Ok(data);
        }
        let names: Vec<String> = package
            .list(&dir, &cache)?
            .iter()
            .filter_map(|file| file.strip_suffix(".svg")?.strip_suffix(suffix.as_str()))
            .filter(|n| !suffix.is_empty() || !n.ends_with("-fill"))
            .map(str::to_string)
            .collect();
        let close = similar(name, &names);
        match close.is_empty() {
            true => bail!("{name}: not in {}", self.key()),
            false => bail!("{name}: not in {}, try {}", self.key(), close.join(", ")),
        }
    }
}

/// Returns up to five names close to a misspelled one: those that contain it,
/// then those a few edits away, closest first.
///
/// # Arguments
///
/// * `name` - The name given.
/// * `names` - The names that exist.
fn similar(name: &str, names: &[String]) -> Vec<String> {
    let limit = (name.len() / 3).max(2);
    let mut close: Vec<(bool, usize, &String)> = names
        .iter()
        .map(|n| (!n.contains(name), edits(name, n), n))
        .filter(|(apart, d, _)| !apart || *d <= limit)
        .collect();
    close.sort();
    close
        .into_iter()
        .take(5)
        .map(|(_, _, n)| n.clone())
        .collect()
}

/// Counts the single-character insertions, deletions and substitutions that turn
/// one string into another.
///
/// # Arguments
///
/// * `a` - One string.
/// * `b` - The other.
fn edits(a: &str, b: &str) -> usize {
    let b = b.as_bytes();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.bytes().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(diag + usize::from(ca != cb));
            diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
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
            data: pixmap
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| px[3])
                .collect(),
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
    fn sets_match_their_package_layout() {
        let place = |source, weight, filled| {
            let (package, dir, suffix) = Remote::new(source, weight, filled).unwrap().place();
            (package.name, dir, suffix)
        };
        assert_eq!(
            place("material-rounded", None, true),
            (
                "@material-symbols/svg-700",
                "rounded".into(),
                "-fill".into()
            )
        );
        assert_eq!(
            place("material-sharp", Some("100"), false),
            ("@material-symbols/svg-100", "sharp".into(), "".into())
        );
        assert_eq!(
            place("phosphor", Some("regular"), true),
            ("@phosphor-icons/core", "assets/regular".into(), "".into())
        );
        assert_eq!(place("phosphor", None, true).2, "-fill");
        assert!(Remote::new("material-rounded", Some("750"), true).is_err());
    }

    #[test]
    fn misspelled_names_get_suggestions() {
        let names: Vec<String> = ["home", "house", "lightbulb", "light_mode", "mic", "bolt"]
            .map(String::from)
            .to_vec();
        assert_eq!(similar("hone", &names), ["home", "house"]);
        assert_eq!(similar("bulb", &names), ["lightbulb", "bolt"]);
        assert!(similar("zzzzzzzz", &names).is_empty());
        assert_eq!(edits("kitten", "sitting"), 3);
    }
}
