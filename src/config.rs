//! Config schema, loading and label presets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;

/// The label presets that ship with peelbit.
pub const PRESETS: &str = include_str!("../assets/presets.toml");

/// A whole config file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Label size and printer resolution.
    pub label: LabelSpec,
    /// What goes in the cells, in order.
    pub items: Vec<Item>,
    /// How many times the item list repeats.
    #[serde(default = "one")]
    pub copies: usize,
    /// How the label is split into cells.
    #[serde(default)]
    pub grid: GridOptions,
    /// Where icons come from and how big they are.
    #[serde(default)]
    pub icons: IconOptions,
    /// Font, size and placement of text.
    #[serde(default)]
    pub text: TextOptions,
    /// What gets written.
    #[serde(default)]
    pub output: OutputOptions,
}

/// A label given as a preset name, or as a table that may start from a preset.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum LabelSpec {
    /// A preset name, as in `label = "niimbot-d110-30x12"`.
    Preset(String),
    /// A `[label]` table.
    Table(LabelTable),
}

/// Label fields as written in a config or preset. Unset fields come from the preset.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelTable {
    /// Preset to start from.
    pub preset: Option<String>,
    /// Printer resolution.
    pub dpi: Option<f64>,
    /// Print head width, used only to warn about labels wider than it.
    pub print_width_mm: Option<f64>,
    /// Label width.
    pub width_mm: Option<f64>,
    /// Label height.
    pub height_mm: Option<f64>,
    /// Blank border kept on every side.
    pub margin_mm: Option<f64>,
}

/// A label with every field resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// Printer resolution.
    pub dpi: f64,
    /// Print head width, if known.
    pub print_width_mm: Option<f64>,
    /// Label width.
    pub width_mm: f64,
    /// Label height.
    pub height_mm: f64,
    /// Blank border kept on every side.
    pub margin_mm: f64,
}

impl Label {
    /// Converts millimeters to whole printer dots.
    ///
    /// # Arguments
    ///
    /// * `mm` - Length in millimeters.
    pub fn dots(&self, mm: f64) -> u32 {
        (mm * self.dpi / 25.4).round().max(0.0) as u32
    }

    /// Converts printer dots to millimeters.
    ///
    /// # Arguments
    ///
    /// * `dots` - Length in dots.
    pub fn mm(&self, dots: f64) -> f64 {
        dots * 25.4 / self.dpi
    }
}

impl LabelSpec {
    /// Merges the preset, if any, with the fields set here.
    ///
    /// # Errors
    ///
    /// If the preset is unknown or dpi, width_mm or height_mm is missing.
    pub fn resolve(&self) -> Result<Label> {
        let table = match self {
            LabelSpec::Preset(name) => LabelTable {
                preset: Some(name.clone()),
                ..LabelTable::default()
            },
            LabelSpec::Table(table) => table.clone(),
        };
        let base = match &table.preset {
            Some(name) => presets()?
                .remove(name)
                .ok_or_else(|| anyhow!("unknown label preset {name:?}, see --list"))?,
            None => LabelTable::default(),
        };
        let pick = |own: Option<f64>, preset: Option<f64>, field: &str| {
            own.or(preset)
                .ok_or_else(|| anyhow!("label needs {field}, or a preset that sets it"))
        };
        Ok(Label {
            dpi: pick(table.dpi, base.dpi, "dpi")?,
            print_width_mm: table.print_width_mm.or(base.print_width_mm),
            width_mm: pick(table.width_mm, base.width_mm, "width_mm")?,
            height_mm: pick(table.height_mm, base.height_mm, "height_mm")?,
            margin_mm: table.margin_mm.or(base.margin_mm).unwrap_or(0.0),
        })
    }
}

/// Returns the built-in presets by name.
///
/// # Errors
///
/// If the built-in presets file is invalid.
pub fn presets() -> Result<BTreeMap<String, LabelTable>> {
    toml::from_str(PRESETS).context("built-in presets")
}

/// One cell's content: an icon name, or a table.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(untagged)]
pub enum Item {
    /// An icon name, as in `items = ["mic_off"]`.
    Icon(String),
    /// A table, as in `items = [{ icon = "mic_off", text = "MIC" }]`.
    Table(ItemTable),
}

/// One cell's content written as a table.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct ItemTable {
    /// Icon name, as for a plain string item.
    pub icon: Option<String>,
    /// Text, one line per `\n`.
    pub text: Option<String>,
}

impl Item {
    /// Returns the icon name, if the item has one.
    pub fn icon(&self) -> Option<&str> {
        match self {
            Item::Icon(name) => Some(name),
            Item::Table(t) => t.icon.as_deref(),
        }
    }

    /// Returns the text, if the item has any.
    pub fn text(&self) -> Option<&str> {
        match self {
            Item::Icon(_) => None,
            Item::Table(t) => t.text.as_deref(),
        }
    }
}

/// Where cut marks go.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Guides {
    /// No marks.
    None,
    /// Short marks in the margin, in line with the gaps.
    #[default]
    Ticks,
    /// Dotted lines through the gaps.
    Lines,
}

/// How the label is split into cells.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GridOptions {
    /// Cells per row.
    pub columns: u32,
    /// Cells per column.
    pub rows: u32,
    /// Space between cells.
    pub gap_mm: f64,
    /// Cut marks.
    pub guides: Guides,
    /// Reverse video: a black block per cell with the content cut out.
    pub invert: bool,
}

impl Default for GridOptions {
    fn default() -> Self {
        Self {
            columns: 1,
            rows: 1,
            gap_mm: 0.5,
            guides: Guides::Ticks,
            invert: false,
        }
    }
}

/// How much padding is cropped from SVG icons.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Trim {
    /// Crop the padding shared by all icons, keeping their relative sizes.
    #[default]
    Set,
    /// Crop every icon to its own ink.
    Each,
    /// Keep the icon set's padding.
    None,
}

/// An icon weight: a number for Material, a name for Phosphor.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Weight {
    /// A Material weight, 100 to 700.
    Number(u32),
    /// A Phosphor weight, such as fill.
    Name(String),
}

impl std::fmt::Display for Weight {
    /// Writes the weight as it appears in icon URLs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Weight::Number(n) => write!(f, "{n}"),
            Weight::Name(s) => f.write_str(s),
        }
    }
}

/// Where icons come from and how big they are.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct IconOptions {
    /// pixel, material-rounded, material-sharp, material-outlined or phosphor.
    pub source: String,
    /// Icon weight for `source`. None for the set's default.
    pub weight: Option<Weight>,
    /// Material only: the filled variant.
    pub filled: bool,
    /// How much padding is cropped from SVG icons.
    pub trim: Trim,
    /// Longest side of the icon box.
    pub size_mm: f64,
    /// Extra pixel icons, added to or replacing the built-in ones.
    pub pixel_file: Option<PathBuf>,
}

impl Default for IconOptions {
    fn default() -> Self {
        Self {
            source: "pixel".into(),
            weight: None,
            filled: true,
            trim: Trim::Set,
            size_mm: 3.5,
            pixel_file: None,
        }
    }
}

/// Where text goes when an item has both an icon and text.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum TextPosition {
    /// Under the icon.
    #[default]
    Below,
    /// Right of the icon.
    Right,
}

/// Font, size and placement of text.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TextOptions {
    /// `pixel`, a .toml pixel font, a .ttf, .otf or .ttc file, or an installed font name.
    pub font: String,
    /// Height of a capital letter.
    pub size_mm: f64,
    /// Where text goes next to an icon.
    pub position: TextPosition,
    /// Space between icon and text.
    pub spacing_mm: f64,
}

impl Default for TextOptions {
    fn default() -> Self {
        Self {
            font: "pixel".into(),
            size_mm: 2.0,
            position: TextPosition::Below,
            spacing_mm: 0.5,
        }
    }
}

/// What gets written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct OutputOptions {
    /// Output folder, relative to the current directory.
    pub dir: PathBuf,
    /// Pure black or transparent dots, no grey edges for the printer to dither.
    pub threshold: bool,
    /// Zoom factor of preview.png.
    pub preview_scale: u32,
}

impl Default for OutputOptions {
    fn default() -> Self {
        Self {
            dir: "out".into(),
            threshold: true,
            preview_scale: 8,
        }
    }
}

/// Serde default for counts that start at one.
fn one() -> usize {
    1
}

/// Reads a config file: a .lua script, or TOML for any other extension.
///
/// # Arguments
///
/// * `path` - The config file.
///
/// # Errors
///
/// If the file cannot be read, the script fails, the result does not match the
/// schema, or it lists no items.
pub fn load(path: &Path) -> Result<Config> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let cfg: Config = if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lua"))
    {
        from_lua(&text, path)
    } else {
        toml::from_str(&text).map_err(Into::into)
    }
    .with_context(|| format!("in {}", path.display()))?;
    if cfg.items.is_empty() {
        bail!("{}: no items listed", path.display());
    }
    Ok(cfg)
}

/// Runs a Lua config and reads the table it returns.
///
/// # Arguments
///
/// * `source` - The script.
/// * `path` - Its file, for error messages.
///
/// # Errors
///
/// If the script fails or does not return a table matching the schema.
fn from_lua(source: &str, path: &Path) -> Result<Config> {
    use mlua::{Lua, LuaSerdeExt, Value};
    let lua = Lua::new();
    let value: Value = lua
        .load(source)
        .set_name(format!("@{}", path.display()))
        .eval()
        .map_err(|e| anyhow!("{e}"))?;
    if !value.is_table() {
        bail!("the script must return a table");
    }
    lua.from_value(value).map_err(|e| anyhow!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_by_name() {
        let label = LabelSpec::Preset("niimbot-d110-30x12".into())
            .resolve()
            .unwrap();
        assert_eq!(
            (label.width_mm, label.height_mm, label.dpi),
            (30.0, 12.0, 203.0)
        );
        assert_eq!((label.dots(30.0), label.dots(12.0)), (240, 96));
    }

    #[test]
    fn table_overrides_preset() {
        let cfg: Config = toml::from_str(
            "items = ['a']\n[label]\npreset = 'niimbot-d110-30x12'\nmargin_mm = 1\n",
        )
        .unwrap();
        let label = cfg.label.resolve().unwrap();
        assert_eq!((label.width_mm, label.margin_mm), (30.0, 1.0));
    }

    #[test]
    fn custom_label_needs_size() {
        let spec = LabelSpec::Table(LabelTable {
            dpi: Some(300.0),
            ..LabelTable::default()
        });
        assert!(spec.resolve().is_err());
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let res: Result<Config, _> = toml::from_str("label = 'x'\nitems = []\ncolumns = 3\n");
        assert!(res.is_err());
    }

    #[test]
    fn lua_matches_toml() {
        let toml_cfg: Config = toml::from_str(
            "label = 'niimbot-d110-30x12'\nitems = ['a', { text = 'B' }]\n[grid]\ncolumns = 2\n",
        )
        .unwrap();
        let lua_cfg = from_lua(
            "return { label = 'niimbot-d110-30x12', items = { 'a', { text = 'B' } }, grid = { columns = 2 } }",
            Path::new("test.lua"),
        )
        .unwrap();
        assert_eq!(lua_cfg.items, toml_cfg.items);
        assert_eq!(lua_cfg.grid.columns, 2);
        assert_eq!(
            lua_cfg.label.resolve().unwrap(),
            toml_cfg.label.resolve().unwrap()
        );
    }

    #[test]
    fn lua_must_return_a_table() {
        assert!(from_lua("return 1", Path::new("test.lua")).is_err());
        assert!(from_lua("error('boom')", Path::new("test.lua")).is_err());
    }

    #[test]
    fn example_configs_load() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "toml" || e == "lua") {
                load(&path).unwrap().label.resolve().unwrap();
            }
        }
    }
}
