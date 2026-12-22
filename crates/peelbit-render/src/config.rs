//! Config schema, loading and label presets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The label presets that ship with peelbit.
pub const PRESETS: &str = include_str!("../assets/presets.toml");

/// A whole config file.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "peelbit label config")]
pub struct Config {
    /// Label size and printer resolution, or None to use the user config default.
    pub label: Option<LabelSpec>,
    /// What goes in the cells, in order.
    #[schemars(length(min = 1))]
    pub items: Vec<Block>,
    /// How many times the item list repeats.
    #[serde(default = "one")]
    pub copies: usize,
    /// Flip the finished label left to right, for viewing through glass.
    #[serde(default)]
    pub mirror: bool,
    /// How the label is split into cells.
    #[serde(default)]
    pub grid: GridOptions,
    /// Where icons come from and how big they are.
    #[serde(default)]
    pub icons: IconOptions,
    /// Font, size and placement of text.
    #[serde(default)]
    pub text: TextOptions,
    /// Defaults for borders, lines, padding and gaps.
    #[serde(default)]
    pub style: StyleOptions,
    /// What gets written.
    #[serde(default)]
    pub output: OutputOptions,
}

/// Returns the JSON Schema for the data in a TOML config or the table returned by Lua.
pub fn schema() -> schemars::Schema {
    schemars::generate::SchemaSettings::draft07()
        .for_deserialize()
        .into_generator()
        .into_root_schema_for::<Config>()
}

/// A label given as a preset name, or as a table that may start from a preset.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum LabelSpec {
    /// A preset name, as in `label = "niimbot-d110-30x12"`.
    Preset(String),
    /// A `[label]` table.
    Table(LabelTable),
}

pub use peelbit_protocol::{Feed, Paper};

/// Label fields as written in a config or preset. Unset fields come from the preset.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LabelTable {
    /// Preset to start from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// Printer resolution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dpi: Option<f64>,
    /// Print head width, to warn about labels that print wider than it, and for --print.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_width_mm: Option<f64>,
    /// Label width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
    /// Label height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_mm: Option<f64>,
    /// Blank border kept on every side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_mm: Option<f64>,
    /// Kind of label roll.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper: Option<Paper>,
    /// How the printer's head meets the label: `left` across its short side, as
    /// on the D110, or `top` across its width, as on the B1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feed: Option<Feed>,
    /// Whether a resolved preset swaps its parent's sides. Not read from configs.
    #[serde(skip)]
    #[schemars(skip)]
    pub turned: bool,
}

impl LabelTable {
    /// Whether this table's width and height are its parent's, swapped.
    ///
    /// # Arguments
    ///
    /// * `parent` - The resolved preset this table starts from.
    /// * `width_mm` - This table's resolved width.
    /// * `height_mm` - This table's resolved height.
    fn turned_from(parent: &LabelTable, width_mm: f64, height_mm: f64) -> bool {
        let swapped = match (parent.width_mm, parent.height_mm) {
            (Some(w), Some(h)) => w != h && (width_mm, height_mm) == (h, w),
            _ => false,
        };
        parent.turned != swapped
    }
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
    /// Kind of label roll.
    pub paper: Paper,
    /// How the printer's head meets the label, if the preset says.
    pub feed: Option<Feed>,
    /// Whether the width and height are the preset's, swapped, as for a portrait label.
    pub turned: bool,
}

impl Label {
    /// Whether the print head runs across the label's height rather than its
    /// width, so the label turns a quarter to print.
    ///
    /// A `left` printer spans the short side. A `top` printer spans the roll's
    /// width, which is the label's height when the preset's sides are swapped.
    ///
    /// # Arguments
    ///
    /// * `feed` - The printer's feed, for a label whose preset does not set one.
    ///   Without either, the head is taken to span the short side.
    pub fn head_across_height(&self, feed: Option<Feed>) -> bool {
        match self.feed.or(feed) {
            Some(Feed::Top) => self.turned,
            Some(Feed::Left) | None => self.width_mm > self.height_mm,
        }
    }

    /// Returns the label's side that runs across the print head, in millimeters.
    ///
    /// # Arguments
    ///
    /// * `feed` - The printer's feed, for a label whose preset does not set one.
    pub fn across_mm(&self, feed: Option<Feed>) -> f64 {
        match self.head_across_height(feed) {
            true => self.height_mm,
            false => self.width_mm,
        }
    }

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
    /// Merges the preset, if any, with the fields set here, using only built-in presets.
    ///
    /// # Errors
    ///
    /// If the preset is unknown or dpi, width_mm or height_mm is missing.
    #[cfg(test)]
    pub fn resolve(&self) -> Result<Label> {
        self.resolve_with(&presets()?)
    }

    /// Merges the preset, if any, with the fields set here.
    ///
    /// # Arguments
    ///
    /// * `presets` - Available presets by name (built-in plus user-defined).
    ///
    /// # Errors
    ///
    /// If the preset is unknown or dpi, width_mm or height_mm is missing.
    pub fn resolve_with(&self, presets: &BTreeMap<String, LabelTable>) -> Result<Label> {
        let table = match self {
            LabelSpec::Preset(name) => LabelTable {
                preset: Some(name.clone()),
                ..LabelTable::default()
            },
            LabelSpec::Table(table) => table.clone(),
        };
        let base = match &table.preset {
            Some(name) => presets
                .get(name)
                .cloned()
                .ok_or_else(|| anyhow!("unknown label preset {name:?}, see --list"))?,
            None => LabelTable::default(),
        };
        let pick = |own: Option<f64>, preset: Option<f64>, field: &str| {
            own.or(preset)
                .ok_or_else(|| anyhow!("label needs {field}, or a preset that sets it"))
        };
        let width_mm = pick(table.width_mm, base.width_mm, "width_mm")?;
        let height_mm = pick(table.height_mm, base.height_mm, "height_mm")?;
        let turned = LabelTable::turned_from(&base, width_mm, height_mm);
        Ok(Label {
            dpi: pick(table.dpi, base.dpi, "dpi")?,
            print_width_mm: table.print_width_mm.or(base.print_width_mm),
            width_mm,
            height_mm,
            margin_mm: table.margin_mm.or(base.margin_mm).unwrap_or(0.0),
            paper: table.paper.or(base.paper).unwrap_or_default(),
            feed: table.feed.or(base.feed),
            turned,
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

/// Returns built-in presets merged with user-defined presets.
///
/// A user preset may set `preset` to start from a built-in preset (or another
/// user preset) and override individual fields.
///
/// # Arguments
///
/// * `extra` - Custom presets from the user config file.
///
/// # Errors
///
/// If a built-in preset is invalid, or a custom preset references an unknown
/// preset, forms a cycle, or misses required fields.
pub fn presets_with(extra: &BTreeMap<String, LabelTable>) -> Result<BTreeMap<String, LabelTable>> {
    let mut merged = presets()?;
    if extra.is_empty() {
        return Ok(merged);
    }
    let raw: BTreeMap<String, LabelTable> = merged
        .iter()
        .chain(extra.iter())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for name in extra.keys() {
        let resolved = resolve_preset(name, &raw, &mut Vec::new())
            .with_context(|| format!("presets.{name}"))?;
        merged.insert(name.clone(), resolved);
    }
    Ok(merged)
}

/// Resolves one preset entry, expanding any `preset` parent chain and checking required fields.
///
/// # Arguments
///
/// * `name` - Preset name to resolve.
/// * `all` - Unresolved preset definitions.
/// * `stack` - Active chain, to detect cycles.
///
/// # Errors
///
/// If the chain loops, references an unknown preset, or omits required fields.
fn resolve_preset(
    name: &str,
    all: &BTreeMap<String, LabelTable>,
    stack: &mut Vec<String>,
) -> Result<LabelTable> {
    if stack.iter().any(|seen| seen == name) {
        bail!("preset cycle involving {name:?}");
    }
    let table = all
        .get(name)
        .ok_or_else(|| anyhow!("unknown label preset {name:?}"))?;
    stack.push(name.to_owned());
    let base = match &table.preset {
        Some(parent) => resolve_preset(parent, all, stack)?,
        None => LabelTable::default(),
    };
    stack.pop();
    let (width_mm, height_mm) = (
        table.width_mm.or(base.width_mm),
        table.height_mm.or(base.height_mm),
    );
    let merged = LabelTable {
        preset: None,
        dpi: table.dpi.or(base.dpi),
        print_width_mm: table.print_width_mm.or(base.print_width_mm),
        width_mm,
        height_mm,
        margin_mm: table.margin_mm.or(base.margin_mm),
        paper: table.paper.or(base.paper),
        feed: table.feed.or(base.feed),
        turned: match (width_mm, height_mm) {
            (Some(w), Some(h)) => LabelTable::turned_from(&base, w, h),
            _ => false,
        },
    };
    for (field, value) in [
        ("dpi", merged.dpi),
        ("width_mm", merged.width_mm),
        ("height_mm", merged.height_mm),
    ] {
        match value {
            Some(v) if v > 0.0 => {}
            Some(_) => bail!("{field} must be positive"),
            None => bail!("preset needs {field}, or a parent preset that sets it"),
        }
    }
    if let Some(m) = merged.margin_mm
        && m < 0.0
    {
        bail!("margin_mm cannot be negative");
    }
    if let Some(w) = merged.print_width_mm
        && w <= 0.0
    {
        bail!("print_width_mm must be positive");
    }
    Ok(merged)
}

/// One block of content: an icon name, or a table of fields.
///
/// A block is one cell's content. Rows and columns hold more blocks, so a cell can
/// be laid out as a tree.
#[derive(Clone, Debug, PartialEq, JsonSchema)]
#[schemars(untagged)]
pub enum Block {
    /// An icon name, as in `items = ["mic_off"]`.
    Icon(String),
    /// A table of fields, as in `{ icon = "mic_off", text = "MIC" }`.
    Spec(Box<Spec>),
}

impl<'de> Deserialize<'de> for Block {
    /// Reads a string as an icon name and a table as a [`Spec`], keeping the
    /// table's own error messages, which an untagged enum would replace.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        /// Visits the two shapes a block can have.
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Block;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an icon name or a table of block fields")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Block, E> {
                Ok(Block::Icon(v.to_string()))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Block, A::Error> {
                let de = serde::de::value::MapAccessDeserializer::new(map);
                Spec::deserialize(de).map(|spec| Block::Spec(Box::new(spec)))
            }
        }
        d.deserialize_any(Visitor)
    }
}

/// A block written as a table. Choose one of `icon`, `image`, `qr`, `barcode`,
/// `datamatrix`, `table`, `row`, `column`, `line = true`, or `text` on its own.
/// An icon, image or code can also include `text` as a caption.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Spec {
    /// Icon name.
    pub icon: Option<String>,
    /// Data for a QR code.
    pub qr: Option<String>,
    /// Data for a barcode.
    pub barcode: Option<String>,
    /// Data for a Data Matrix code.
    pub datamatrix: Option<String>,
    /// A PNG file.
    pub image: Option<PathBuf>,
    /// Text, one line per `\n`. Alone, or as a caption of an icon, image or code.
    pub text: Option<String>,
    /// Rows of text cells.
    pub table: Option<Vec<Vec<TableCell>>>,
    /// Blocks side by side.
    #[schemars(length(min = 1))]
    pub row: Option<Vec<Block>>,
    /// Blocks stacked top to bottom.
    #[schemars(length(min = 1))]
    pub column: Option<Vec<Block>>,
    /// A straight line: vertical in a row, horizontal anywhere else.
    pub line: bool,
    /// Icon box, longest side of an image, QR or Data Matrix code, or barcode
    /// height. Text size for a text-only block.
    pub size_mm: Option<f64>,
    /// Height of a capital letter, overriding `text.size_mm`.
    pub text_size_mm: Option<f64>,
    /// Where text goes next to an icon, image or code.
    pub position: Option<TextPosition>,
    /// Spread an image's grey levels as dot patterns instead of cutting at half.
    pub dither: bool,
    /// Barcode type.
    pub symbology: Option<Symbology>,
    /// QR code error correction.
    pub ecc: Option<Ecc>,
    /// Blank modules kept around a QR code, Data Matrix code or barcode.
    pub quiet: Option<u32>,
    /// Which table lines are drawn.
    pub lines: Option<TableLines>,
    /// Space between the blocks of a row or column.
    pub gap_mm: Option<f64>,
    /// Cross-axis alignment in a row or column, or text alignment in table cells.
    pub align: Option<Align>,
    /// Frame the block. On its own it frames the cell; in a row it spans the
    /// row's height, in a column the column's width.
    pub border: bool,
    /// Reverse video: fill the block's box, sized like a border, and cut the content out.
    pub invert: bool,
    /// In a row or column, take a share of the space the fixed blocks leave.
    pub grow: bool,
    /// Thickness of borders, table lines and lines.
    pub line_mm: Option<f64>,
    /// Corner radius of a border or inverted block.
    pub radius_mm: Option<f64>,
    /// Space inside a border, inverted block or table cell, or around a plain block.
    pub padding_mm: Option<f64>,
    /// Clockwise turn in degrees: 0, 90, 180 or 270.
    #[schemars(range(max = 270), extend("multipleOf" = 90))]
    pub rotate: Option<u16>,
}

/// What a block draws, worked out from its fields.
pub enum Kind<'a> {
    /// An icon, image or code, with optional text.
    Graphic(Graphic<'a>, Option<&'a str>),
    /// Text alone.
    Text(&'a str),
    /// A table of text cells.
    Table(&'a [Vec<TableCell>]),
    /// Blocks side by side.
    Row(&'a [Block]),
    /// Blocks stacked.
    Column(&'a [Block]),
    /// A straight line.
    Line,
}

/// A table cell written as a string or as text with rotation options.
#[derive(Clone, Debug, Deserialize, PartialEq, JsonSchema)]
#[serde(untagged)]
pub enum TableCell {
    /// Upright text.
    Text(String),
    /// Text with an optional clockwise turn.
    Spec(TableCellSpec),
}

/// The fields of a table cell written as an inline table.
#[derive(Clone, Debug, Deserialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TableCellSpec {
    /// Text, with one line per `\n`.
    pub text: String,
    /// Clockwise turn in degrees: 0, 90, 180 or 270.
    #[serde(default)]
    #[schemars(range(max = 270), extend("multipleOf" = 90))]
    pub rotate: u16,
}

impl TableCell {
    /// The cell's text in either config form.
    pub fn text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Spec(cell) => &cell.text,
        }
    }

    /// The cell's clockwise rotation in quarter turns.
    pub(crate) fn quarters(&self) -> u32 {
        match self {
            Self::Text(_) => 0,
            Self::Spec(cell) => u32::from(cell.rotate / 90),
        }
    }
}

/// The graphic part of a block.
#[derive(Clone, Copy)]
pub enum Graphic<'a> {
    /// An icon name.
    Icon(&'a str),
    /// QR code data.
    Qr(&'a str),
    /// Barcode data.
    Barcode(&'a str),
    /// Data Matrix data.
    DataMatrix(&'a str),
    /// A PNG file.
    Image(&'a Path),
}

impl Block {
    /// Returns the block's fields, defaults for a plain icon name.
    pub fn spec(&self) -> std::borrow::Cow<'_, Spec> {
        match self {
            Block::Icon(name) => std::borrow::Cow::Owned(Spec {
                icon: Some(name.clone()),
                ..Spec::default()
            }),
            Block::Spec(spec) => std::borrow::Cow::Borrowed(spec),
        }
    }

    /// Works out what the block draws.
    ///
    /// # Errors
    ///
    /// If it sets no content field, or two that do not go together.
    pub fn kind(&self) -> Result<Kind<'_>> {
        let spec = match self {
            Block::Icon(name) => return Ok(Kind::Graphic(Graphic::Icon(name), None)),
            Block::Spec(spec) => spec,
        };
        let mut found: Vec<(&str, Kind)> = Vec::new();
        let text = spec.text.as_deref();
        if let Some(v) = &spec.icon {
            found.push(("icon", Kind::Graphic(Graphic::Icon(v), text)));
        }
        if let Some(v) = &spec.qr {
            found.push(("qr", Kind::Graphic(Graphic::Qr(v), text)));
        }
        if let Some(v) = &spec.barcode {
            found.push(("barcode", Kind::Graphic(Graphic::Barcode(v), text)));
        }
        if let Some(v) = &spec.datamatrix {
            found.push(("datamatrix", Kind::Graphic(Graphic::DataMatrix(v), text)));
        }
        if let Some(v) = &spec.image {
            found.push(("image", Kind::Graphic(Graphic::Image(v), text)));
        }
        if let Some(v) = &spec.table {
            found.push(("table", Kind::Table(v)));
        }
        if let Some(v) = &spec.row {
            found.push(("row", Kind::Row(v)));
        }
        if let Some(v) = &spec.column {
            found.push(("column", Kind::Column(v)));
        }
        if spec.line {
            found.push(("line", Kind::Line));
        }
        if found.len() > 1 {
            let names: Vec<&str> = found.iter().map(|(n, _)| *n).collect();
            bail!(
                "a block takes one of icon, image, qr, datamatrix, barcode, table, row, column or line, this one has {}",
                names.join(" and ")
            );
        }
        match (found.pop(), text) {
            (Some((_, kind @ Kind::Graphic(..))), _) => Ok(kind),
            (Some((name, _)), Some(_)) => {
                bail!(
                    "text goes alone or with icon, image, qr, datamatrix or barcode, not with {name}"
                )
            }
            (Some((_, kind)), None) => Ok(kind),
            (None, Some(text)) => Ok(Kind::Text(text)),
            (None, None) => {
                bail!(
                    "a block needs one of icon, image, text, qr, datamatrix, barcode, table, row, column or line"
                )
            }
        }
    }

    /// Returns the blocks inside a row or column.
    pub fn children(&self) -> &[Block] {
        match self {
            Block::Spec(spec) => spec
                .row
                .as_deref()
                .or(spec.column.as_deref())
                .unwrap_or(&[]),
            Block::Icon(_) => &[],
        }
    }

    /// Calls `f` on this block and every block inside it.
    ///
    /// # Arguments
    ///
    /// * `f` - Called once per block, parents before children.
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Block)) {
        f(self);
        for child in self.children() {
            child.walk(f);
        }
    }

    /// Checks that every field fits the block's kind, here and in nested blocks.
    ///
    /// # Arguments
    ///
    /// * `path` - Where the block is, as in `items[2].row[0]`, for error messages.
    /// * `in_stack` - Whether the block is inside a row or column.
    ///
    /// # Errors
    ///
    /// If the block has no content, conflicting content, a field its kind does
    /// not use, or a size below zero.
    pub fn validate(&self, path: &str, in_stack: bool) -> Result<()> {
        let kind = self.kind().with_context(|| path.to_string())?;
        let spec = self.spec();
        let (name, has_text) = match kind {
            Kind::Graphic(Graphic::Icon(_), text) => ("icon", text.is_some()),
            Kind::Graphic(Graphic::Qr(_), text) => ("qr", text.is_some()),
            Kind::Graphic(Graphic::Barcode(_), text) => ("barcode", text.is_some()),
            Kind::Graphic(Graphic::DataMatrix(_), text) => ("datamatrix", text.is_some()),
            Kind::Graphic(Graphic::Image(_), text) => ("image", text.is_some()),
            Kind::Text(_) => ("text", true),
            Kind::Table(_) => ("table", false),
            Kind::Row(_) => ("row", false),
            Kind::Column(_) => ("column", false),
            Kind::Line => ("line", false),
        };
        let graphic = matches!(kind, Kind::Graphic(..));
        let container = matches!(kind, Kind::Row(_) | Kind::Column(_));
        let is = |kinds: &[&str]| kinds.contains(&name);
        let decorated = spec.border || spec.invert;
        let rules: [(&str, bool, bool); 13] = [
            ("dither", spec.dither, is(&["image"])),
            ("symbology", spec.symbology.is_some(), is(&["barcode"])),
            ("ecc", spec.ecc.is_some(), is(&["qr"])),
            (
                "quiet",
                spec.quiet.is_some(),
                is(&["qr", "datamatrix", "barcode"]),
            ),
            ("lines", spec.lines.is_some(), is(&["table"])),
            ("gap_mm", spec.gap_mm.is_some(), container),
            ("align", spec.align.is_some(), container || is(&["table"])),
            ("position", spec.position.is_some(), graphic && has_text),
            ("size_mm", spec.size_mm.is_some(), graphic || is(&["text"])),
            (
                "text_size_mm",
                spec.text_size_mm.is_some(),
                has_text || is(&["table"]),
            ),
            (
                "line_mm",
                spec.line_mm.is_some(),
                spec.border || is(&["table", "line"]),
            ),
            ("radius_mm", spec.radius_mm.is_some(), decorated),
            ("rotate", spec.rotate.is_some(), !is(&["line"])),
        ];
        for (field, set, allowed) in rules {
            if set && !allowed {
                bail!("{path}: {field} does not apply to a {name} block");
            }
        }
        if spec.grow && !in_stack {
            bail!("{path}: grow only works inside a row or column");
        }
        validate_rotation(spec.rotate.unwrap_or_default(), path)?;
        let sizes = [
            ("size_mm", spec.size_mm),
            ("text_size_mm", spec.text_size_mm),
            ("gap_mm", spec.gap_mm),
            ("line_mm", spec.line_mm),
            ("radius_mm", spec.radius_mm),
            ("padding_mm", spec.padding_mm),
        ];
        for (field, value) in sizes {
            if value.is_some_and(|v| !v.is_finite() || v < 0.0) {
                bail!("{path}: {field} must be zero or more");
            }
        }
        match kind {
            Kind::Table(rows) => {
                if rows.iter().all(Vec::is_empty) {
                    bail!("{path}: the table has no cells");
                }
                for (r, row) in rows.iter().enumerate() {
                    for (c, cell) in row.iter().enumerate() {
                        if let TableCell::Spec(cell) = cell {
                            validate_rotation(cell.rotate, &format!("{path}.table[{r}][{c}]"))?;
                        }
                    }
                }
            }
            Kind::Row(blocks) | Kind::Column(blocks) if blocks.is_empty() => {
                bail!("{path}: no blocks inside")
            }
            _ => {}
        }
        for (i, child) in self.children().iter().enumerate() {
            child.validate(&format!("{path}.{name}[{i}]"), true)?;
        }
        Ok(())
    }
}

/// Checks a configured angle, preserving its location in error messages.
fn validate_rotation(degrees: u16, path: &str) -> Result<()> {
    if !matches!(degrees, 0 | 90 | 180 | 270) {
        bail!("{path}: rotate must be 0, 90, 180 or 270");
    }
    Ok(())
}

/// Barcode types.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Symbology {
    /// Code 128: any printable ASCII. Digits are packed two per symbol.
    #[default]
    Code128,
    /// Code 39: A to Z, 0 to 9, space and `- . $ / + %`.
    Code39,
    /// Code 93: like Code 39, denser.
    Code93,
    /// EAN-13: 12 digits, or 13 with the check digit.
    Ean13,
    /// EAN-8: 7 digits, or 8 with the check digit.
    Ean8,
    /// UPC-A: 11 digits, or 12 with the check digit.
    Upca,
    /// Interleaved 2 of 5: digits. An odd count gets a check digit.
    Itf,
    /// Codabar: digits and `- $ : / . +`, between start and stop letters A to D.
    Codabar,
}

impl Symbology {
    /// Returns the name used in configs.
    pub fn name(self) -> &'static str {
        match self {
            Symbology::Code128 => "code128",
            Symbology::Code39 => "code39",
            Symbology::Code93 => "code93",
            Symbology::Ean13 => "ean13",
            Symbology::Ean8 => "ean8",
            Symbology::Upca => "upca",
            Symbology::Itf => "itf",
            Symbology::Codabar => "codabar",
        }
    }

    /// Describes the data the symbology accepts, for error messages.
    pub fn accepts(self) -> &'static str {
        match self {
            Symbology::Code128 => "printable ASCII",
            Symbology::Code39 => "A to Z, 0 to 9, space and - . $ / + %",
            Symbology::Code93 => "A to Z, 0 to 9, space and - . $ / + %",
            Symbology::Ean13 => "12 digits, or 13 with the check digit",
            Symbology::Ean8 => "7 digits, or 8 with the check digit",
            Symbology::Upca => "11 digits, or 12 with the check digit",
            Symbology::Itf => "digits",
            Symbology::Codabar => "digits and - $ : / . + between start and stop letters A to D",
        }
    }
}

/// QR code error correction: how much damage the code survives, against its size.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Ecc {
    /// About 7%.
    Low,
    /// About 15%.
    #[default]
    Medium,
    /// About 25%.
    Quartile,
    /// About 30%.
    High,
}

/// Which lines a table draws.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TableLines {
    /// A frame and lines between every cell.
    #[default]
    All,
    /// Lines between cells, no frame.
    Inner,
    /// A frame only.
    Outer,
    /// Lines between rows only.
    Rows,
    /// No lines.
    None,
}

/// Alignment across a row or column, or of text in table cells.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    /// Top in a row, left in a column or table.
    Start,
    /// Centered.
    #[default]
    Center,
    /// Bottom in a row, right in a column or table.
    End,
}

/// Defaults for borders, lines, padding and gaps.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct StyleOptions {
    /// Thickness of borders, table lines and lines.
    pub line_mm: f64,
    /// Corner radius of borders and inverted blocks.
    pub radius_mm: f64,
    /// Space inside borders, inverted blocks and table cells.
    pub padding_mm: f64,
    /// Space between the blocks of a row or column.
    pub gap_mm: f64,
}

impl Default for StyleOptions {
    fn default() -> Self {
        Self {
            line_mm: 0.25,
            radius_mm: 0.0,
            padding_mm: 0.5,
            gap_mm: 1.0,
        }
    }
}

/// Where cut marks go.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, JsonSchema)]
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
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct GridOptions {
    /// Cells per row.
    #[schemars(range(min = 1))]
    pub columns: u32,
    /// Cells per column.
    #[schemars(range(min = 1))]
    pub rows: u32,
    /// Space between cells.
    pub gap_mm: f64,
    /// Cut marks.
    pub guides: Guides,
    /// Reverse video: a black block per cell with the content cut out.
    pub invert: bool,
    /// Default clockwise turn for each item, in degrees: 0, 90, 180 or 270.
    #[schemars(range(max = 270), extend("multipleOf" = 90))]
    pub rotate: u16,
}

impl Default for GridOptions {
    fn default() -> Self {
        Self {
            columns: 1,
            rows: 1,
            gap_mm: 0.5,
            guides: Guides::Ticks,
            invert: false,
            rotate: 0,
        }
    }
}

/// How much padding is cropped from SVG icons.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, JsonSchema)]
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
#[derive(Clone, Debug, Deserialize, JsonSchema)]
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
#[derive(Clone, Debug, Deserialize, JsonSchema)]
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
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TextPosition {
    /// Under the icon.
    #[default]
    Below,
    /// Right of the icon.
    Right,
}

/// Font, size and placement of text.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct TextOptions {
    /// `pixel`, a .toml pixel font, a .ttf, .otf or .ttc file, or an installed font name.
    pub font: String,
    /// Height of a capital letter.
    pub size_mm: f64,
    /// Reduce text size when the item overflows its cell or a border.
    pub shrink: bool,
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
            shrink: false,
            position: TextPosition::Below,
            spacing_mm: 0.5,
        }
    }
}

/// What gets written.
#[derive(Debug, Deserialize, JsonSchema)]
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
/// * `data` - A data file for a Lua script, which reads it as the global `data`.
///
/// # Errors
///
/// If a file cannot be read, data is given for a TOML config, the script fails,
/// the result does not match the schema, or it lists no items.
pub fn load(path: &Path, data: Option<&Path>) -> Result<Config> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let is_lua = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lua"));
    let data = match data {
        Some(_) if !is_lua => bail!("--data works with Lua configs only"),
        Some(file) => Some(read_data(file).with_context(|| format!("reading {}", file.display()))?),
        None => None,
    };
    let cfg: Config = if is_lua {
        from_lua(&text, path, data.as_ref())
    } else {
        toml::from_str(&text).map_err(Into::into)
    }
    .with_context(|| format!("in {}", path.display()))?;
    if cfg.items.is_empty() {
        bail!("{}: no items listed", path.display());
    }
    validate_rotation(cfg.grid.rotate, "grid").with_context(|| format!("in {}", path.display()))?;
    for (i, item) in cfg.items.iter().enumerate() {
        item.validate(&format!("items[{i}]"), false)
            .with_context(|| format!("in {}", path.display()))?;
    }
    Ok(cfg)
}

/// Reads a data file: CSV or TSV with a header row, as a list of rows that map
/// each column name to its text, or JSON as it is.
///
/// # Arguments
///
/// * `path` - The file, ending in .csv, .tsv or .json.
///
/// # Errors
///
/// If the file cannot be read or parsed, or has another extension.
pub fn read_data(path: &Path) -> Result<serde_json::Value> {
    use serde_json::{Map, Value};
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let delimiter = match ext.as_str() {
        "json" => return Ok(serde_json::from_slice(&std::fs::read(path)?)?),
        "csv" => b',',
        "tsv" => b'\t',
        _ => bail!("data must be a .csv, .tsv or .json file"),
    };
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .from_path(path)?;
    let header = reader.headers()?.clone();
    let mut rows = Vec::new();
    for record in reader.records() {
        let row: Map<String, Value> = header
            .iter()
            .zip(record?.iter())
            .map(|(name, cell)| (name.to_string(), Value::String(cell.to_string())))
            .collect();
        rows.push(Value::Object(row));
    }
    Ok(Value::Array(rows))
}

/// Most memory a Lua config may use.
const LUA_MEMORY: usize = 64 << 20;

/// Longest a Lua config may run.
const LUA_TIME: std::time::Duration = std::time::Duration::from_secs(10);

/// Builds a Lua state that can compute but cannot reach the system: no `os`, `io`
/// or `package`, no loading other files or code, and limits on memory and time.
///
/// # Arguments
///
/// * `time` - How long scripts in it may run.
///
/// # Errors
///
/// If the state cannot be set up.
fn sandbox(time: std::time::Duration) -> mlua::Result<mlua::Lua> {
    use mlua::{HookTriggers, Lua, LuaOptions, StdLib, VmState};
    let libs = StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8 | StdLib::COROUTINE;
    let lua = Lua::new_with(libs, LuaOptions::default())?;
    let globals = lua.globals();
    for name in ["dofile", "loadfile", "load"] {
        globals.raw_set(name, mlua::Nil)?;
    }
    // print goes to stderr, so it cannot break --json on stdout.
    let print = lua.create_function(|_, args: mlua::Variadic<mlua::Value>| {
        let parts: Vec<String> = args
            .iter()
            .map(|v| v.to_string().unwrap_or_else(|_| v.type_name().into()))
            .collect();
        eprintln!("{}", parts.join("\t"));
        Ok(())
    })?;
    globals.raw_set("print", print)?;
    lua.set_memory_limit(LUA_MEMORY)?;
    let start = std::time::Instant::now();
    lua.set_global_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        move |_, _| {
            if start.elapsed() > time {
                return Err(mlua::Error::runtime(format!(
                    "the script ran longer than {} seconds",
                    time.as_secs_f64()
                )));
            }
            Ok(VmState::Continue)
        },
    )?;
    Ok(lua)
}

/// Runs a Lua config and reads the table it returns.
///
/// # Arguments
///
/// * `source` - The script.
/// * `path` - Its file, for error messages.
/// * `data` - What the script reads as the global `data`, if anything.
///
/// # Errors
///
/// If the script fails or does not return a table matching the schema.
fn from_lua(source: &str, path: &Path, data: Option<&serde_json::Value>) -> Result<Config> {
    use mlua::{LuaSerdeExt, Value, chunk::ChunkMode, serde::SerializeOptions};
    let lua = sandbox(LUA_TIME).map_err(|e| anyhow!("{e}"))?;
    if let Some(data) = data {
        // JSON null becomes nil, so `row.field or default` works.
        let options = SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false);
        lua.to_value_with(data, options)
            .and_then(|v| lua.globals().raw_set("data", v))
            .map_err(|e| anyhow!("data: {e}"))?;
    }
    let value: Value = lua
        .load(source)
        .set_name(format!("@{}", path.display()))
        .set_mode(ChunkMode::Text)
        .eval()
        .map_err(|e| anyhow!("{e}"))?;
    if !value.is_table() {
        bail!("the script must return a table");
    }
    let de = mlua::serde::Deserializer::new(value);
    serde_path_to_error::deserialize(de).map_err(|e| {
        let inner = e.inner().to_string();
        let inner = inner.strip_prefix("deserialize error: ").unwrap_or(&inner);
        anyhow!("{}: {inner}", e.path())
    })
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
    fn the_head_spans_the_short_side_or_the_roll_width() {
        let resolve = |toml: &str| {
            let cfg: Config = toml::from_str(&format!("items = ['a']\n{toml}")).unwrap();
            cfg.label.unwrap().resolve().unwrap()
        };
        let d110 = resolve("label = 'niimbot-d110-40x12'");
        assert_eq!((d110.feed, d110.turned), (Some(Feed::Left), false));
        assert!(d110.head_across_height(None));
        let d110 =
            resolve("label = { preset = 'niimbot-d110-40x12', width_mm = 12, height_mm = 40 }");
        assert!(d110.turned && !d110.head_across_height(None));
        let b1 = resolve("label = 'niimbot-b1-50x30'");
        assert_eq!((b1.feed, b1.turned), (Some(Feed::Top), false));
        assert_eq!(
            (b1.head_across_height(None), b1.across_mm(None)),
            (false, 50.0)
        );
        let b1 = resolve("label = { preset = 'niimbot-b1-50x30', width_mm = 30, height_mm = 50 }");
        assert_eq!(
            (b1.head_across_height(None), b1.across_mm(None)),
            (true, 50.0)
        );
        let longer = resolve("label = { preset = 'niimbot-b1-50x30', height_mm = 80 }");
        assert_eq!((longer.turned, longer.across_mm(None)), (false, 50.0));
        let custom = resolve("label = { dpi = 203, width_mm = 50, height_mm = 30 }");
        assert_eq!((custom.feed, custom.across_mm(None)), (None, 30.0));
        assert_eq!(custom.across_mm(Some(Feed::Top)), 50.0);
        let top = resolve("label = { dpi = 203, width_mm = 50, height_mm = 30, feed = 'top' }");
        assert_eq!(top.across_mm(None), 50.0);
        let bad: Result<Config, _> =
            toml::from_str("items = ['a']\nlabel = { preset = 'niimbot-b1-50x30', feed = 'side' }");
        assert!(bad.is_err());
    }

    #[test]
    fn user_presets_keep_track_of_swapped_sides() {
        let extra: BTreeMap<String, LabelTable> = toml::from_str(
            "[b1-portrait]\npreset = 'niimbot-b1-50x30'\nwidth_mm = 30\nheight_mm = 50\n\
             [b1-back]\npreset = 'b1-portrait'\nwidth_mm = 50\nheight_mm = 30\n",
        )
        .unwrap();
        let presets = presets_with(&extra).unwrap();
        let label = |name: &str| {
            LabelSpec::Preset(name.into())
                .resolve_with(&presets)
                .unwrap()
        };
        let portrait = label("b1-portrait");
        assert_eq!((portrait.feed, portrait.turned), (Some(Feed::Top), true));
        assert!(portrait.head_across_height(None));
        assert!(!label("b1-back").turned);
    }

    #[test]
    fn table_overrides_preset() {
        let cfg: Config = toml::from_str(
            "items = ['a']\n[label]\npreset = 'niimbot-d110-30x12'\nmargin_mm = 1\n",
        )
        .unwrap();
        let label = cfg.label.unwrap().resolve().unwrap();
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
            "label = 'niimbot-d110-30x12'\nitems = ['a', { text = 'B' }, { table = [['A', { text = 'B', rotate = 90 }]] }]\n[grid]\ncolumns = 2\nrotate = 270\n",
        )
        .unwrap();
        let lua_cfg = from_lua(
            "return { label = 'niimbot-d110-30x12', items = { 'a', { text = 'B' }, { table = {{ 'A', { text = 'B', rotate = 90 } }} } }, grid = { columns = 2, rotate = 270 } }",
            Path::new("test.lua"),
            None,
        )
        .unwrap();
        assert_eq!(lua_cfg.items, toml_cfg.items);
        assert_eq!(lua_cfg.grid.columns, 2);
        assert_eq!(lua_cfg.grid.rotate, toml_cfg.grid.rotate);
        assert_eq!(
            lua_cfg.label.unwrap().resolve().unwrap(),
            toml_cfg.label.unwrap().resolve().unwrap()
        );
    }

    /// Parses one item and validates it.
    ///
    /// # Arguments
    ///
    /// * `item` - The item as a TOML inline table.
    fn check(item: &str) -> Result<()> {
        let cfg: Config = toml::from_str(&format!("label = 'x'\nitems = [{item}]"))?;
        cfg.items[0].validate("items[0]", false)
    }

    #[test]
    fn blocks_are_validated() {
        assert!(check("{ row = [{ qr = 'x' }, { table = [['a']] }] }").is_ok());
        assert!(check("{ barcode = '1', text = '1', symbology = 'ean13' }").is_ok());
        let err = |item: &str| format!("{:#}", check(item).unwrap_err());
        assert!(err("{ row = [{ qrr = 'x' }] }").contains("unknown field `qrr`"));
        assert!(err("{ qr = 'x', icon = 'y' }").contains("icon and qr"));
        assert!(err("{ text = 'x', ecc = 'high' }").contains("ecc does not apply to a text block"));
        assert!(err("{ table = [['a']], text = 'x' }").contains("not with table"));
        assert!(err("{ text = 'x', grow = true }").contains("grow only works"));
        assert!(
            err("{ column = [{ text = 'a' }, { size_mm = 2 }] }").contains("items[0].column[1]")
        );
        assert!(err("{ row = [] }").contains("no blocks inside"));
        assert!(check("{ text = 'x', rotate = 270 }").is_ok());
        assert!(err("{ text = 'x', rotate = 45 }").contains("rotate must be 0, 90, 180 or 270"));
        assert!(
            err("{ table = [['A', { text = 'B', rotate = 45 }]] }")
                .contains("items[0].table[0][1]: rotate must be 0, 90, 180 or 270")
        );
        assert!(err("{ line = true, rotate = 90 }").contains("rotate does not apply to a line"));
    }

    #[test]
    fn lua_errors_name_the_field() {
        let err = from_lua(
            "return { label = 'x', items = { { column = { { barcode = 123 } } } } }",
            Path::new("test.lua"),
            None,
        )
        .unwrap_err();
        assert!(
            err.to_string().starts_with("items[0].column[0].barcode:"),
            "{err}"
        );
    }

    #[test]
    fn lua_must_return_a_table() {
        assert!(from_lua("return 1", Path::new("test.lua"), None).is_err());
        assert!(from_lua("error('boom')", Path::new("test.lua"), None).is_err());
    }

    #[test]
    fn lua_cannot_reach_the_system() {
        for script in [
            "os.execute('true')",
            "io.open('x', 'w')",
            "require('os')",
            "dofile('x.lua')",
            "loadfile('x.lua')",
            "load('return 1')",
        ] {
            let err = from_lua(script, Path::new("test.lua"), None).unwrap_err();
            assert!(err.to_string().contains("nil"), "{script}: {err}");
        }
        assert!(from_lua("\x1bLua", Path::new("test.lua"), None).is_err());
    }

    #[test]
    fn lua_has_limits() {
        let lua = sandbox(std::time::Duration::from_millis(50)).unwrap();
        let err = lua.load("while true do end").exec().unwrap_err();
        assert!(err.to_string().contains("ran longer"), "{err}");
        let lua = sandbox(LUA_TIME).unwrap();
        let err = lua
            .load("local t = {} for i = 1, 1e9 do t[i] = i end")
            .exec()
            .unwrap_err();
        assert!(err.to_string().contains("memory"), "{err}");
    }

    #[test]
    fn lua_reads_data_files() {
        let dir = std::env::temp_dir().join(format!("peelbit-data-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = "local items = {}\n\
            for _, row in ipairs(data) do items[#items + 1] = { text = row.name .. (row.n or '') } end\n\
            return { label = 'niimbot-d110-40x12', items = items }";
        let lua = dir.join("tags.lua");
        std::fs::write(&lua, script).unwrap();
        let texts = |file: &str, body: &str| {
            let path = dir.join(file);
            std::fs::write(&path, body).unwrap();
            let cfg = load(&lua, Some(&path)).unwrap();
            cfg.items
                .iter()
                .map(|i| i.spec().text.clone().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            texts("a.csv", "\u{feff}name,n\n\"A, B\",1\nC,\n"),
            ["A, B1", "C"]
        );
        assert_eq!(texts("a.tsv", "name\tn\nD\t2\n"), ["D2"]);
        assert_eq!(texts("a.json", r#"[{"name": "E", "n": null}]"#), ["E"]);
        let toml = dir.join("tags.toml");
        std::fs::write(&toml, "label = 'x'\nitems = ['a']\n").unwrap();
        let err = load(&toml, Some(&dir.join("a.csv"))).unwrap_err();
        assert!(err.to_string().contains("Lua configs only"));
        assert!(load(&lua, Some(&dir.join("a.txt"))).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
