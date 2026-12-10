//! peelbit: print-ready label PNGs for thermal label printers.

mod bitmap;
mod config;
mod icons;
mod layout;
mod output;
mod pixel;
mod svg;
mod text;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::Parser;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::bitmap::Bitmap;
use crate::config::{Config, IconOptions, Item, Label, TextPosition};
use crate::layout::Layout;
use crate::text::Font;

/// Lays out icons and text on labels and writes them as PNGs at the printer's exact resolution.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Config file, TOML or Lua. Defaults to peelbit.toml or peelbit.lua in the current directory.
    config: Option<PathBuf>,
    /// Output folder. Overrides output.dir from the config.
    #[arg(short, long)]
    out: Option<PathBuf>,
    /// List the label presets and pixel icons, then exit.
    #[arg(long)]
    list: bool,
}

/// One unique item, rendered and named for its own PNG.
struct Content {
    /// File name for items/NAME.png, unique per run.
    name: String,
    /// The rendered content, before thresholding.
    bitmap: Bitmap,
}

/// Runs the CLI and turns errors into a message and exit code.
fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Loads the config, renders every label and item, and writes the files.
///
/// # Arguments
///
/// * `cli` - Parsed command line.
///
/// # Errors
///
/// If the config is invalid, an icon or font cannot be loaded, or a file cannot be written.
fn run(cli: Cli) -> Result<()> {
    if cli.list {
        return list();
    }
    let path = match cli.config {
        Some(path) => path,
        None => default_config()?,
    };
    let cfg = config::load(&path)?;
    let base = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let label = cfg.label.resolve()?;
    let layout = Layout::new(&label, &cfg.grid)?;
    if let Some(head) = label.print_width_mm
        && label.width_mm.min(label.height_mm) > head
    {
        eprintln!("warning: the label is wider than the {head} mm print head");
    }

    let mut unique: Vec<&Item> = Vec::new();
    for item in &cfg.items {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    let rendered = render_items(&unique, &cfg, &base, &label)?;
    let contents = &rendered.contents;
    let too_big = contents
        .values()
        .any(|c| c.bitmap.width as f64 > layout.cell_w || c.bitmap.height as f64 > layout.cell_h);
    if too_big {
        eprintln!(
            "warning: some items are larger than the {:.2} x {:.2} mm cell",
            label.mm(layout.cell_w),
            label.mm(layout.cell_h)
        );
    }

    let out = cli.out.unwrap_or_else(|| cfg.output.dir.clone());
    prepare_out(&out)?;
    let labels = write_labels(&cfg, &layout, &label, contents, &out)?;
    write_items(&cfg, &layout, &label, &unique, contents, &out)?;
    output::write_preview(&labels, cfg.output.preview_scale, &out.join("preview.png"))?;

    let side = contents
        .values()
        .map(|c| c.bitmap.width.max(c.bitmap.height))
        .max()
        .unwrap_or(0);
    println!(
        "label  {:.1} x {:.1} mm = {} x {} dots at {} dpi",
        label.width_mm, label.height_mm, layout.width, layout.height, label.dpi
    );
    println!(
        "cell   {:.2} x {:.2} mm, {} x {} per label",
        label.mm(layout.cell_w),
        label.mm(layout.cell_h),
        layout.columns,
        layout.rows
    );
    println!("item   {:.2} mm max side", label.mm(side as f64));
    if let Some(d) = rendered.icon_dots {
        println!("icons  {d} dots per pixel");
    }
    if let Some(d) = rendered.text_dots {
        println!("text   {d} dots per pixel");
    }
    println!(
        "wrote  {} label(s) and {} item(s) to {}, preview at {}",
        labels.len(),
        unique.len(),
        out.display(),
        out.join("preview.png").display()
    );
    Ok(())
}

/// Returns peelbit.toml or peelbit.lua in the current directory, whichever exists.
///
/// # Errors
///
/// If neither exists here.
fn default_config() -> Result<PathBuf> {
    ["peelbit.toml", "peelbit.lua"]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
        .ok_or_else(|| {
            anyhow!("no config given and no peelbit.toml or peelbit.lua here, see --help")
        })
}

/// Prints the label presets and the built-in pixel icons.
///
/// # Errors
///
/// If a built-in file is invalid.
fn list() -> Result<()> {
    println!("Label presets:");
    for (name, p) in config::presets()? {
        println!(
            "  {name:<24} {} x {} mm, {} dpi",
            p.width_mm.unwrap_or(0.0),
            p.height_mm.unwrap_or(0.0),
            p.dpi.unwrap_or(0.0)
        );
    }
    let icons = icons::pixel_set(&IconOptions::default(), Path::new(""))?;
    let names: Vec<&str> = icons.keys().map(String::as_str).collect();
    println!("Pixel icons:\n  {}", names.join(", "));
    Ok(())
}

/// Rendered items and the scales they used.
struct Rendered<'a> {
    /// Content per unique item.
    contents: HashMap<&'a Item, Content>,
    /// Printer dots per pixel of pixel icons, if any were used.
    icon_dots: Option<u32>,
    /// Printer dots per pixel of the pixel font, if it was used.
    text_dots: Option<u32>,
}

/// Renders every unique item.
///
/// # Arguments
///
/// * `items` - The items, without duplicates.
/// * `cfg` - The config, for its icon and text options.
/// * `base` - Folder that local files are relative to.
/// * `label` - The label, for converting millimeters to dots.
///
/// # Errors
///
/// If an item is empty, or its icon or text cannot be rendered.
fn render_items<'a>(
    items: &[&'a Item],
    cfg: &Config,
    base: &Path,
    label: &Label,
) -> Result<Rendered<'a>> {
    let mut names: Vec<&str> = Vec::new();
    for item in items {
        if let Some(icon) = item.icon()
            && !names.contains(&icon)
        {
            names.push(icon);
        }
    }
    let icons = icons::build(&names, &cfg.icons, base, label)?;
    let font = match items.iter().any(|i| i.text().is_some()) {
        true => Some(Font::load(&cfg.text.font, base)?),
        false => None,
    };
    let cap = label.dots(cfg.text.size_mm);
    let spacing = label.dots(cfg.text.spacing_mm);

    let mut contents = HashMap::new();
    let mut used: Vec<String> = Vec::new();
    let mut text_dots = None;
    for item in items {
        let icon = item.icon().map(|name| &icons.bitmaps[name]);
        let text = match (item.text(), &font) {
            (Some(text), Some(font)) => {
                let (bm, dots) = font
                    .render(text, cap)
                    .with_context(|| format!("text {text:?}"))?;
                text_dots = text_dots.or(dots);
                Some(bm)
            }
            _ => None,
        };
        let bitmap = match (icon, &text) {
            (Some(icon), Some(text)) => combine(icon, text, cfg.text.position, spacing),
            (Some(icon), None) => icon.clone(),
            (None, Some(text)) => text.clone(),
            (None, None) => bail!("an item has neither icon nor text"),
        };
        let stem = item_stem(item);
        let mut name = stem.clone();
        let mut n = 2;
        while used.contains(&name) {
            name = format!("{stem}-{n}");
            n += 1;
        }
        used.push(name.clone());
        contents.insert(*item, Content { name, bitmap });
    }
    Ok(Rendered {
        contents,
        icon_dots: icons.dots,
        text_dots,
    })
}

/// Puts text below or right of an icon, centered on the other axis.
///
/// # Arguments
///
/// * `icon` - The icon.
/// * `text` - The rendered text.
/// * `position` - Where the text goes.
/// * `spacing` - Dots between icon and text.
fn combine(icon: &Bitmap, text: &Bitmap, position: TextPosition, spacing: u32) -> Bitmap {
    let center = |outer: u32, inner: u32| ((outer - inner) / 2) as i64;
    match position {
        TextPosition::Below => {
            let w = icon.width.max(text.width);
            let mut bm = Bitmap::new(w, icon.height + spacing + text.height);
            bm.draw(icon, center(w, icon.width), 0);
            bm.draw(text, center(w, text.width), (icon.height + spacing) as i64);
            bm
        }
        TextPosition::Right => {
            let h = icon.height.max(text.height);
            let mut bm = Bitmap::new(icon.width + spacing + text.width, h);
            bm.draw(icon, 0, center(h, icon.height));
            bm.draw(text, (icon.width + spacing) as i64, center(h, text.height));
            bm
        }
    }
}

/// Returns a file name for an item, from its icon name and text.
///
/// `material-rounded:home` gives `home`, `icons/esc.svg` gives `esc`, and the
/// text `HDMI 1` gives `hdmi-1`. Accents are dropped: `Música` gives `musica`.
///
/// # Arguments
///
/// * `item` - The item.
fn item_stem(item: &Item) -> String {
    let mut parts = Vec::new();
    if let Some(icon) = item.icon() {
        let icon = icon.rsplit_once(':').map_or(icon, |(_, name)| name);
        let stem = Path::new(icon)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned());
        parts.push(stem.unwrap_or_else(|| icon.to_string()));
    }
    if let Some(text) = item.text() {
        let slug: String = text
            .to_lowercase()
            .nfd()
            .filter(|&c| !is_combining_mark(c))
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        let slug = slug
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        parts.push(if slug.is_empty() { "text".into() } else { slug });
    }
    parts.join("-")
}

/// Creates the output folders and removes PNGs left by an earlier run.
///
/// # Arguments
///
/// * `out` - The output folder.
///
/// # Errors
///
/// If a folder cannot be created or read, or an old file cannot be removed.
fn prepare_out(out: &Path) -> Result<()> {
    let items = out.join("items");
    std::fs::create_dir_all(&items).with_context(|| format!("creating {}", items.display()))?;
    for dir in [out, items.as_path()] {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let ours = name.ends_with(".png")
                && (dir == items || name.starts_with("label-") || name == "preview.png");
            if ours {
                std::fs::remove_file(&path)?;
            }
        }
    }
    Ok(())
}

/// Fills labels with the item list, repeated `copies` times, and writes label-N.png.
///
/// Returns the labels for the preview.
///
/// # Arguments
///
/// * `cfg` - The config.
/// * `layout` - Label and cell geometry.
/// * `label` - The label, for its dpi.
/// * `contents` - Rendered content per item.
/// * `out` - The output folder.
///
/// # Errors
///
/// If a file cannot be written.
fn write_labels(
    cfg: &Config,
    layout: &Layout,
    label: &Label,
    contents: &HashMap<&Item, Content>,
    out: &Path,
) -> Result<Vec<Bitmap>> {
    let sequence: Vec<&Item> = (0..cfg.copies).flat_map(|_| &cfg.items).collect();
    let mut labels = Vec::new();
    for (n, page) in sequence.chunks(layout.cells()).enumerate() {
        let mut bm = Bitmap::new(layout.width, layout.height);
        for (k, item) in page.iter().enumerate() {
            Layout::place(
                &mut bm,
                &contents[item].bitmap,
                layout.cell(k),
                cfg.grid.invert,
            );
        }
        layout.guides(&mut bm, cfg.grid.guides);
        if cfg.output.threshold {
            bm.threshold();
        }
        output::write_label(&bm, label.dpi, &out.join(format!("label-{}.png", n + 1)))?;
        labels.push(bm);
    }
    Ok(labels)
}

/// Writes each unique item on its own as items/NAME.png.
///
/// # Arguments
///
/// * `cfg` - The config.
/// * `layout` - Label and cell geometry, for the block size in reverse video.
/// * `label` - The label, for its dpi.
/// * `unique` - The items, without duplicates.
/// * `contents` - Rendered content per item.
/// * `out` - The output folder.
///
/// # Errors
///
/// If a file cannot be written.
fn write_items(
    cfg: &Config,
    layout: &Layout,
    label: &Label,
    unique: &[&Item],
    contents: &HashMap<&Item, Content>,
    out: &Path,
) -> Result<()> {
    for item in unique {
        let content = &contents[item];
        let mut bm = if cfg.grid.invert {
            let (w, h) = (layout.cell_w.round() as i64, layout.cell_h.round() as i64);
            let mut block = Bitmap::new(w as u32, h as u32);
            Layout::place(&mut block, &content.bitmap, (0, 0, w, h), true);
            block
        } else {
            content.bitmap.clone()
        };
        if cfg.output.threshold {
            bm.threshold();
        }
        let path = out.join("items").join(format!("{}.png", content.name));
        output::write_label(&bm, label.dpi, &path)?;
    }
    Ok(())
}
