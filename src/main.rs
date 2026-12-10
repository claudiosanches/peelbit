//! peelbit: print-ready label PNGs for thermal label printers.

mod bitmap;
mod config;
mod icons;
mod layout;
mod output;
mod pixel;
mod svg;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;

use crate::bitmap::Bitmap;
use crate::config::{Config, IconOptions, Item, Label};
use crate::layout::Layout;

/// Lays out icons on labels and writes them as PNGs at the printer's exact resolution.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Config file. Defaults to peelbit.toml in the current directory.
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
/// If the config is invalid, an icon cannot be loaded, or a file cannot be written.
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
    let (contents, dots) = render_items(&unique, &cfg.icons, &base, &label)?;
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
    let labels = write_labels(&cfg, &layout, &label, &contents, &out)?;
    write_items(&cfg, &layout, &label, &unique, &contents, &out)?;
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
    print!("item   {:.2} mm max side", label.mm(side as f64));
    match dots {
        Some(d) => println!(", {d} dots per pixel"),
        None => println!(),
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

/// Returns peelbit.toml in the current directory, if it exists.
///
/// # Errors
///
/// If there is no peelbit.toml here.
fn default_config() -> Result<PathBuf> {
    let path = PathBuf::from("peelbit.toml");
    if path.is_file() {
        return Ok(path);
    }
    bail!("no config given and no peelbit.toml here, see --help")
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

/// Renders every unique item.
///
/// Returns each item's content, and the dots per pixel of pixel icons if any were used.
///
/// # Arguments
///
/// * `items` - The items, without duplicates.
/// * `icon_opts` - Icon options from the config.
/// * `base` - Folder that local files are relative to.
/// * `label` - The label, for converting millimeters to dots.
///
/// # Errors
///
/// If an item is empty or its icon cannot be loaded.
fn render_items<'a>(
    items: &[&'a Item],
    icon_opts: &IconOptions,
    base: &Path,
    label: &Label,
) -> Result<(HashMap<&'a Item, Content>, Option<u32>)> {
    let mut names: Vec<&str> = Vec::new();
    for item in items {
        if let Some(icon) = item.icon()
            && !names.contains(&icon)
        {
            names.push(icon);
        }
    }
    let icons = icons::build(&names, icon_opts, base, label)?;

    let mut contents = HashMap::new();
    let mut used: Vec<String> = Vec::new();
    for item in items {
        let Some(icon) = item.icon() else {
            bail!("an item has nothing to draw");
        };
        let mut name = file_stem(icon);
        let mut n = 2;
        while used.contains(&name) {
            name = format!("{}-{n}", file_stem(icon));
            n += 1;
        }
        used.push(name.clone());
        let bitmap = icons.bitmaps[icon].clone();
        contents.insert(*item, Content { name, bitmap });
    }
    Ok((contents, icons.dots))
}

/// Returns a file name for an icon: `material-rounded:home` gives `home`, `icons/esc.svg` gives `esc`.
///
/// # Arguments
///
/// * `icon` - Icon name as written in the config.
fn file_stem(icon: &str) -> String {
    let icon = icon.rsplit_once(':').map_or(icon, |(_, name)| name);
    Path::new(icon)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| icon.to_string())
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
