//! peelbit: print-ready label PNGs for thermal label printers.

mod bitmap;
mod ble;
mod block;
mod codes;
mod config;
mod icons;
mod image;
mod layout;
mod link;
mod niimbot;
mod npm;
mod output;
mod pixel;
mod scan;
mod select;
mod svg;
mod text;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::{CommandFactory, Parser, ValueHint};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::bitmap::Bitmap;
use crate::block::{IconKey, Renderer, icon_key};
use crate::config::{Block, Config, Graphic, IconOptions, Kind, Label};
use crate::layout::Layout;
use crate::text::Font;

/// Lays out icons, text, QR codes, barcodes and tables on labels and writes them as
/// PNGs at the printer's exact resolution.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Config file, TOML or Lua. Defaults to peelbit.toml or peelbit.lua in the current directory.
    #[arg(value_hint = ValueHint::FilePath)]
    config: Option<PathBuf>,
    /// Output folder. Overrides output.dir from the config.
    #[arg(short, long, value_name = "DIR", value_hint = ValueHint::DirPath)]
    out: Option<PathBuf>,
    /// Data for a Lua config, which reads it as the global `data`: a CSV or TSV file
    /// with a header row, as a list of rows by column name, or a JSON file.
    #[arg(long, value_name = "FILE", value_hint = ValueHint::FilePath)]
    data: Option<PathBuf>,
    /// List the label presets and pixel icons, then exit.
    #[arg(long)]
    list: bool,
    /// Print the summary, warnings and errors as JSON on stdout.
    #[arg(long)]
    json: bool,
    /// Send the labels to the printer after writing them.
    #[arg(long)]
    print: bool,
    /// Print only these labels, counting from 1, in this order: such as 3, 1,4-9 or
    /// 6- for 6 to the end.
    #[arg(long, value_name = "LIST", requires = "print")]
    labels: Option<select::Selection>,
    /// Printer: a Bluetooth address such as AA:BB:CC:DD:EE:FF (Linux, classic
    /// or BLE), or a serial port such as /dev/ttyACM0 or COM4.
    #[arg(long, env = "PEELBIT_PRINTER", value_name = "DEVICE")]
    printer: Option<String>,
    /// Print darkness. Defaults to the printer's own default: 2 on a D110, which takes 1 to 3.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
    density: Option<u8>,
    /// Show the printer's model, battery, firmware and loaded roll, then exit.
    #[arg(long)]
    printer_info: bool,
    /// Look for Niimbot printers nearby over Bluetooth and show their addresses,
    /// then exit. Linux only.
    #[arg(long)]
    scan: bool,
    /// Print a completion script for a shell, then exit.
    #[arg(long, value_name = "SHELL")]
    completions: Option<clap_complete::Shell>,
    /// Print the man page, then exit.
    #[arg(long)]
    man: bool,
    /// Print a skill for AI assistants: how to write configs, run peelbit and print,
    /// in one file, then exit.
    #[arg(long)]
    skill: bool,
}

/// The skill that `--skill` prints.
const SKILL: &str = include_str!("../assets/skill.md");

/// What a run produced, printed as text or JSON.
#[derive(Serialize)]
struct Summary {
    /// Always true; errors print `{"ok": false, "error": ...}` instead.
    ok: bool,
    /// Label size and resolution.
    label: LabelSummary,
    /// Cell size and grid, the size of each piece once cut.
    cell: CellSummary,
    /// Printer dots per pixel of pixel icons, if any were used.
    icon_dots: Option<u32>,
    /// Printer dots per pixel of the pixel font, if it was used.
    text_dots: Option<u32>,
    /// Label PNGs, in order.
    labels: Vec<PathBuf>,
    /// Each distinct item.
    items: Vec<ItemSummary>,
    /// The preview PNG.
    preview: PathBuf,
    /// Problems that did not stop the run.
    warnings: Vec<String>,
    /// Labels sent to the printer.
    printed: usize,
}

/// Label size and resolution.
#[derive(Serialize)]
struct LabelSummary {
    /// Width in millimeters.
    width_mm: f64,
    /// Height in millimeters.
    height_mm: f64,
    /// Width in printer dots.
    width_dots: u32,
    /// Height in printer dots.
    height_dots: u32,
    /// Printer resolution.
    dpi: f64,
    /// Kind of label roll.
    paper: config::Paper,
}

/// Cell size and grid.
#[derive(Serialize)]
struct CellSummary {
    /// Width in millimeters.
    width_mm: f64,
    /// Height in millimeters.
    height_mm: f64,
    /// Cells per row.
    columns: u32,
    /// Cells per column.
    rows: u32,
}

/// One distinct item.
#[derive(Serialize)]
struct ItemSummary {
    /// Its PNG.
    file: PathBuf,
    /// Drawn width in millimeters.
    width_mm: f64,
    /// Drawn height in millimeters.
    height_mm: f64,
    /// Drawn width in printer dots.
    width_dots: u32,
    /// Drawn height in printer dots.
    height_dots: u32,
    /// Whether it fits its cell.
    fits: bool,
}

/// One unique item, rendered and named for its own PNG.
struct Content {
    /// File name for items/NAME.png, unique per run.
    name: String,
    /// The rendered content, before thresholding.
    bitmap: Bitmap,
}

/// Runs the CLI, prints the summary or the error, and sets the exit code.
fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    let result = if let Some(shell) = cli.completions {
        clap_complete::generate(
            shell,
            &mut Cli::command(),
            "peelbit",
            &mut std::io::stdout(),
        );
        Ok(())
    } else if cli.man {
        clap_mangen::Man::new(Cli::command())
            .render(&mut std::io::stdout())
            .map_err(Into::into)
    } else if cli.skill {
        print!("{SKILL}");
        Ok(())
    } else if cli.list {
        list(json)
    } else if cli.printer_info {
        printer_info(cli.printer.as_deref(), json)
    } else if cli.scan {
        scan(json)
    } else {
        run(cli).map(|summary| print_summary(&summary, json))
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if json => {
            println!(
                "{}",
                serde_json::json!({ "ok": false, "error": format!("{e:#}") })
            );
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Prints a run's summary as text, with warnings on stderr, or as JSON.
///
/// # Arguments
///
/// * `summary` - What the run produced.
/// * `json` - Print JSON instead of text.
fn print_summary(summary: &Summary, json: bool) {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(summary).unwrap_or_default()
        );
        return;
    }
    for warning in &summary.warnings {
        eprintln!("warning: {warning}");
    }
    let (l, c) = (&summary.label, &summary.cell);
    println!(
        "label  {:.1} x {:.1} mm = {} x {} dots at {} dpi",
        l.width_mm, l.height_mm, l.width_dots, l.height_dots, l.dpi
    );
    println!(
        "cell   {:.2} x {:.2} mm, {} x {} per label",
        c.width_mm, c.height_mm, c.columns, c.rows
    );
    let side = summary
        .items
        .iter()
        .map(|i| i.width_mm.max(i.height_mm))
        .fold(0.0, f64::max);
    println!("item   {side:.2} mm max side");
    if let Some(d) = summary.icon_dots {
        println!("icons  {d} dots per pixel");
    }
    if let Some(d) = summary.text_dots {
        println!("text   {d} dots per pixel");
    }
    let out = summary.preview.parent().unwrap_or(Path::new(""));
    println!(
        "wrote  {} label(s) and {} item(s) to {}, preview at {}",
        summary.labels.len(),
        summary.items.len(),
        out.display(),
        summary.preview.display()
    );
    if summary.printed > 0 {
        println!("print  {} label(s) sent to the printer", summary.printed);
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
fn run(cli: Cli) -> Result<Summary> {
    let path = match cli.config {
        Some(path) => path,
        None => default_config()?,
    };
    let cfg = config::load(&path, cli.data.as_deref())?;
    let base = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let label = cfg.label.resolve()?;
    let layout = Layout::new(&label, &cfg.grid)?;
    let mut warnings = Vec::new();
    if let Some(head) = label.print_width_mm {
        let short = label.dots(label.width_mm.min(label.height_mm));
        if short.saturating_sub(2 * label.dots(label.margin_mm)) > label.dots(head) {
            warnings.push(format!(
                "the label is wider than the {head} mm print head inside its margins"
            ));
        }
    }

    let mut unique: Vec<&Block> = Vec::new();
    for item in &cfg.items {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    let rendered = render_items(&unique, &cfg, &base, &label, &layout)?;
    warnings.extend(rendered.warnings);
    let contents = &rendered.contents;
    let fits = |bm: &Bitmap| bm.width as f64 <= layout.cell_w && bm.height as f64 <= layout.cell_h;
    if !contents.iter().all(|c| fits(&c.bitmap)) {
        warnings.push(format!(
            "some items are larger than the {:.2} x {:.2} mm cell",
            label.mm(layout.cell_w),
            label.mm(layout.cell_h)
        ));
    }
    let slots: Vec<usize> = cfg
        .items
        .iter()
        .map(|item| unique.iter().position(|u| *u == item).unwrap_or(0))
        .collect();

    let out = cli.out.unwrap_or_else(|| cfg.output.dir.clone());
    let out = std::path::absolute(&out).unwrap_or(out);
    prepare_out(&out)?;
    let labels = write_labels(&cfg, &layout, &label, contents, &slots, &out)?;
    write_items(&cfg, &layout, &label, contents, &out)?;
    let preview = out.join("preview.png");
    output::write_preview(&labels, cfg.output.preview_scale, &preview)?;
    let printed = match cli.print {
        true => print_labels(
            &labels,
            cli.labels.as_ref(),
            &label,
            cli.printer.as_deref(),
            cli.density,
            cli.json,
            &mut warnings,
        )?,
        false => 0,
    };

    Ok(Summary {
        ok: true,
        label: LabelSummary {
            width_mm: label.width_mm,
            height_mm: label.height_mm,
            width_dots: layout.width,
            height_dots: layout.height,
            dpi: label.dpi,
            paper: label.paper,
        },
        cell: CellSummary {
            width_mm: hundredths(label.mm(layout.cell_w)),
            height_mm: hundredths(label.mm(layout.cell_h)),
            columns: layout.columns,
            rows: layout.rows,
        },
        icon_dots: rendered.icon_dots,
        text_dots: rendered.text_dots,
        labels: (1..=labels.len())
            .map(|n| out.join(format!("label-{n}.png")))
            .collect(),
        items: contents
            .iter()
            .map(|c| ItemSummary {
                file: out.join("items").join(format!("{}.png", c.name)),
                width_mm: hundredths(label.mm(c.bitmap.width as f64)),
                height_mm: hundredths(label.mm(c.bitmap.height as f64)),
                width_dots: c.bitmap.width,
                height_dots: c.bitmap.height,
                fits: fits(&c.bitmap),
            })
            .collect(),
        preview,
        warnings,
        printed,
    })
}

/// Opens the printer named on the command line or in PEELBIT_PRINTER.
///
/// # Arguments
///
/// * `device` - The printer, if one was given.
///
/// # Errors
///
/// If no printer was given or it cannot be reached.
fn open_printer(device: Option<&str>) -> Result<niimbot::Printer> {
    let device = device
        .ok_or_else(|| anyhow!("no printer given: use --printer ADDRESS or set PEELBIT_PRINTER"))?;
    niimbot::Printer::connect(link::open(device)?)
}

/// Sends labels to the printer, turned to its print head.
///
/// Returns how many were printed.
///
/// # Arguments
///
/// * `labels` - The labels as written.
/// * `selection` - The labels to print, or None for all.
/// * `label` - The label size, for the print head width.
/// * `device` - The printer.
/// * `density` - Print darkness, or None for the model's default.
/// * `quiet` - Leave stderr alone, for JSON output.
/// * `warnings` - Where to add problems that do not stop the print.
///
/// # Errors
///
/// If the selection names a missing label, the printer cannot be reached, is a
/// model peelbit cannot print on, does not take the density or resolution, holds
/// a different kind of roll, a label does not fit its head, or printing fails.
fn print_labels(
    labels: &[Bitmap],
    selection: Option<&select::Selection>,
    label: &Label,
    device: Option<&str>,
    density: Option<u8>,
    quiet: bool,
    warnings: &mut Vec<String>,
) -> Result<usize> {
    use niimbot::{Feed, Task};
    let picked = match selection {
        Some(selection) => selection.pick(labels.len())?,
        None => (0..labels.len()).collect(),
    };
    let mut printer = open_printer(device)?;
    let id = printer.model_id()?;
    let (task, feed, density) = match niimbot::model(id) {
        Some(model) => {
            let name = model.name;
            let task = model
                .task_for(printer.protocol_version())
                .ok_or_else(|| anyhow!("peelbit cannot print on the {name} yet"))?;
            let density = density.unwrap_or(model.density);
            if density > model.max_density {
                bail!("the {name} takes density 1 to {}", model.max_density);
            }
            if !model.paper.contains(&label.paper) {
                let names: Vec<&str> = model.paper.iter().map(|p| p.name()).collect();
                bail!(
                    "the {name} takes paper {}, and the label sets {}",
                    names.join(", "),
                    label.paper.name()
                );
            }
            if (label.dpi - model.dpi as f64).abs() > 1.0 {
                bail!(
                    "the {name} prints at {} dpi and the label is drawn at {}: set label.dpi",
                    model.dpi,
                    label.dpi
                );
            }
            (task, model.feed, density)
        }
        None => {
            warnings.push(format!("unknown printer model {id}, printed as on a D110"));
            (Task::D110, Feed::Left, density.unwrap_or(2))
        }
    };
    // Printers without a tag reader, and rolls without a tag, skip this check.
    if let Ok(Some(roll)) = printer.roll() {
        if let Some(paper) = roll.paper
            && paper != label.paper
        {
            bail!(
                "the loaded roll is {} and the label sets paper {}: use the preset for this roll or set label.paper",
                paper.name(),
                label.paper.name()
            );
        }
        let left = roll.total.saturating_sub(roll.used) as usize;
        if roll.total > 0 && left < picked.len() {
            warnings.push(format!(
                "the roll's tag counted {left} labels left for a job of {}",
                picked.len()
            ));
        }
    }
    let across = match feed {
        Feed::Left => label.width_mm.min(label.height_mm),
        Feed::Top => label.width_mm,
    };
    let head = label.dots(label.print_width_mm.unwrap_or(across));
    let pages = picked
        .iter()
        .map(|&i| niimbot::to_head(&labels[i], head, feed))
        .collect::<Result<Vec<_>>>()?;
    let total = pages.len();
    printer
        .print(task, label.paper, &pages, density, |n| {
            if !quiet {
                eprintln!("printing label {} ({n} of {total})", picked[n - 1] + 1);
            }
        })
        .map_err(|stopped| match stopped.printed {
            0 => stopped.error,
            n if n == total => stopped.error,
            n => stopped.error.context(format!(
                "stopped after {n} of {total} labels, finish with --labels {}",
                select::list(&picked[n..])
            )),
        })?;
    Ok(total)
}

/// Prints what the printer reports about itself, as text or JSON.
///
/// # Arguments
///
/// * `device` - The printer.
/// * `json` - Print JSON instead of text.
///
/// # Errors
///
/// If the printer cannot be reached or does not answer.
fn printer_info(device: Option<&str>, json: bool) -> Result<()> {
    let mut printer = open_printer(device)?;
    let info = printer.info()?;
    let roll = printer.roll().ok().flatten();
    let battery = info
        .battery
        .map(|b| if b <= 4 { b * 25 } else { b.min(100) });
    if json {
        let roll = roll.map(|r| {
            serde_json::json!({
                "paper": r.paper,
                "type": r.code,
                "total": r.total,
                "used": r.used,
                "left": r.total.saturating_sub(r.used),
                "barcode": r.barcode,
                "serial": r.serial,
            })
        });
        let value = serde_json::json!({
            "ok": true,
            "model": info.model,
            "model_name": info.model.and_then(niimbot::model).map(|m| m.name),
            "battery_percent": battery,
            "firmware": info.firmware,
            "hardware": info.hardware,
            "serial": info.serial,
            "roll": roll,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    let show = |v: Option<String>| v.unwrap_or_else(|| "unknown".into());
    let model = info.model.map(|id| match niimbot::model(id) {
        Some(m) => format!("{} ({id})", m.name),
        None => format!("unknown ({id})"),
    });
    println!("model     {}", show(model));
    println!("battery   {}", show(battery.map(|b| format!("{b}%"))));
    println!("firmware  {}", show(info.firmware.map(|v| v.to_string())));
    println!("hardware  {}", show(info.hardware.map(|v| v.to_string())));
    println!("serial    {}", show(info.serial));
    let roll = roll.map(|r| {
        let paper = r
            .paper
            .map_or(format!("type {}", r.code), |p| p.name().into());
        let left = r.total.saturating_sub(r.used);
        format!("{paper}, {left} of {} labels left", r.total)
    });
    println!("roll      {}", show(roll));
    Ok(())
}

/// Shows the Niimbot printers in Bluetooth range, as text or JSON.
///
/// # Arguments
///
/// * `json` - Print JSON instead of text.
///
/// # Errors
///
/// If there is no Bluetooth adapter, it is off, or this is not Linux.
fn scan(json: bool) -> Result<()> {
    if !json {
        eprintln!("scanning for printers...");
    }
    let found = scan::scan()?;
    if json {
        let mut value = serde_json::to_value(&found)?;
        value["ok"] = true.into();
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    for p in &found.printers {
        println!(
            "{:<10} {}  {} ({})",
            p.model, p.address, p.name, p.transport
        );
    }
    if found.printers.is_empty() {
        println!(
            "no Niimbot printer found, and {} other device(s): check that the printer is on, close by, and not connected to a phone",
            found.others
        );
    }
    Ok(())
}

/// Rounds a length to 0.01 mm, finer than any printer dot.
///
/// # Arguments
///
/// * `mm` - Length in millimeters.
fn hundredths(mm: f64) -> f64 {
    (mm * 100.0).round() / 100.0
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

/// Prints the label presets and the built-in pixel icons, as text or JSON.
///
/// # Arguments
///
/// * `json` - Print JSON instead of text.
///
/// # Errors
///
/// If a built-in file is invalid.
fn list(json: bool) -> Result<()> {
    let presets = config::presets()?;
    let icons = icons::pixel_set(&IconOptions::default(), Path::new(""))?;
    let names: Vec<&str> = icons.keys().map(String::as_str).collect();
    if json {
        let presets: serde_json::Map<String, serde_json::Value> = presets
            .iter()
            .map(|(name, p)| {
                let value = serde_json::json!({
                    "width_mm": p.width_mm,
                    "height_mm": p.height_mm,
                    "dpi": p.dpi,
                    "margin_mm": p.margin_mm,
                    "print_width_mm": p.print_width_mm,
                    "paper": p.paper.unwrap_or_default(),
                });
                (name.clone(), value)
            })
            .collect();
        let value = serde_json::json!({ "presets": presets, "pixel_icons": names });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    println!("Label presets:");
    for (name, p) in &presets {
        println!(
            "  {name:<32} {} x {} mm, {} dpi, {}",
            p.width_mm.unwrap_or(0.0),
            p.height_mm.unwrap_or(0.0),
            p.dpi.unwrap_or(0.0),
            p.paper.unwrap_or_default().name()
        );
    }
    println!("Pixel icons:\n  {}", names.join(", "));
    Ok(())
}

/// Rendered items and what the summary reports.
struct Rendered {
    /// Content per unique item, in the order of the unique list.
    contents: Vec<Content>,
    /// Printer dots per pixel of pixel icons, if any were used.
    icon_dots: Option<u32>,
    /// Printer dots per pixel of the pixel font, if it was used.
    text_dots: Option<u32>,
    /// Problems worth reporting that did not stop the run.
    warnings: Vec<String>,
}

/// Renders every unique item into a cell.
///
/// # Arguments
///
/// * `items` - The items, without duplicates.
/// * `cfg` - The config, for its defaults.
/// * `base` - Folder that local files are relative to.
/// * `label` - The label, for converting millimeters to dots.
/// * `layout` - Cell geometry, for the space each item gets.
///
/// # Errors
///
/// If an icon or font cannot be loaded, or a block cannot be drawn.
fn render_items(
    items: &[&Block],
    cfg: &Config,
    base: &Path,
    label: &Label,
    layout: &Layout,
) -> Result<Rendered> {
    // Icon names per size, in first-seen order.
    let mut sizes: Vec<(u64, Vec<&str>)> = Vec::new();
    let mut needs_font = false;
    for item in items {
        item.walk(&mut |block| {
            let spec = block.spec();
            match block.kind() {
                Ok(Kind::Graphic(Graphic::Icon(name), text)) => {
                    needs_font |= text.is_some();
                    let size = spec.size_mm.unwrap_or(cfg.icons.size_mm).to_bits();
                    let pos = sizes.iter().position(|(s, _)| *s == size);
                    let names = match pos {
                        Some(i) => &mut sizes[i].1,
                        None => {
                            sizes.push((size, Vec::new()));
                            &mut sizes.last_mut().unwrap().1
                        }
                    };
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                Ok(Kind::Graphic(_, text)) => needs_font |= text.is_some(),
                Ok(Kind::Text(_) | Kind::Table(_)) => needs_font = true,
                _ => {}
            }
        });
    }
    let mut icons: HashMap<IconKey, Bitmap> = HashMap::new();
    let mut icon_dots = None;
    for (size, names) in &sizes {
        let opts = IconOptions {
            size_mm: f64::from_bits(*size),
            ..cfg.icons.clone()
        };
        let built = icons::build(names, &opts, base, label)?;
        icon_dots = icon_dots.or(built.dots);
        for (name, bm) in built.bitmaps {
            icons.insert(icon_key(&name, opts.size_mm), bm);
        }
    }
    let font = match needs_font {
        true => Some(Font::load(&cfg.text.font, base)?),
        false => None,
    };

    let mut renderer = Renderer {
        cfg,
        label,
        icons: &icons,
        font: font.as_ref(),
        base,
        images: HashMap::new(),
        text_dots: None,
        warnings: Vec::new(),
    };
    let (cell_w, cell_h) = (layout.cell_w.floor() as u32, layout.cell_h.floor() as u32);
    let mut contents = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for item in items {
        let bitmap = renderer.render(item, cell_w, cell_h).with_context(|| {
            let i = cfg.items.iter().position(|x| x == *item).unwrap_or(0);
            format!("items[{i}]")
        })?;
        let stem = item_stem(item);
        let mut name = stem.clone();
        let mut n = 2;
        while used.contains(&name) {
            name = format!("{stem}-{n}");
            n += 1;
        }
        used.push(name.clone());
        contents.push(Content { name, bitmap });
    }
    Ok(Rendered {
        contents,
        icon_dots,
        text_dots: renderer.text_dots,
        warnings: renderer.warnings,
    })
}

/// Returns a file name for an item, from its icons, text and codes.
///
/// `material-rounded:home` gives `home`, `icons/esc.svg` gives `esc`, and the
/// text `HDMI 1` gives `hdmi-1`. Accents are dropped: `Música` gives `musica`.
/// A QR code adds `qr`, a barcode its data, a table its first cell.
///
/// # Arguments
///
/// * `item` - The item.
fn item_stem(item: &Block) -> String {
    let mut parts: Vec<String> = Vec::new();
    item.walk(&mut |block| {
        let spec = block.spec();
        if let Some(icon) = &spec.icon {
            let icon = icon
                .rsplit_once(':')
                .map_or(icon.as_str(), |(_, name)| name);
            let stem = Path::new(icon)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned());
            parts.push(stem.unwrap_or_else(|| icon.to_string()));
        }
        if let Some(image) = &spec.image {
            let stem = image.file_stem().map(|s| s.to_string_lossy().into_owned());
            parts.push(stem.unwrap_or_else(|| "image".into()));
        }
        if spec.qr.is_some() {
            parts.push("qr".into());
        }
        let first_cell = spec
            .table
            .as_ref()
            .map(|rows| rows.iter().flatten().next().map_or("table", String::as_str));
        let codes = [spec.barcode.as_deref(), spec.datamatrix.as_deref()];
        for text in codes
            .into_iter()
            .chain([spec.text.as_deref(), first_cell])
            .flatten()
        {
            let slug = slugify(text);
            parts.push(if slug.is_empty() { "text".into() } else { slug });
        }
    });
    let mut stem = parts.join("-");
    if stem.len() > 48 {
        let cut = stem[..48].rfind('-').unwrap_or(48);
        stem.truncate(cut);
    }
    if stem.is_empty() { "item".into() } else { stem }
}

/// Turns text into lowercase ASCII words joined by dashes.
///
/// # Arguments
///
/// * `text` - The text.
fn slugify(text: &str) -> String {
    let slug: String = text
        .to_lowercase()
        .nfd()
        .filter(|&c| !is_combining_mark(c))
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    slug.split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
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
/// * `contents` - Rendered content per unique item.
/// * `slots` - For each item in the config, its index in `contents`.
/// * `out` - The output folder.
///
/// # Errors
///
/// If a file cannot be written.
fn write_labels(
    cfg: &Config,
    layout: &Layout,
    label: &Label,
    contents: &[Content],
    slots: &[usize],
    out: &Path,
) -> Result<Vec<Bitmap>> {
    let sequence: Vec<usize> = (0..cfg.copies)
        .flat_map(|_| slots.iter().copied())
        .collect();
    let mut labels = Vec::new();
    for (n, page) in sequence.chunks(layout.cells()).enumerate() {
        let mut bm = Bitmap::new(layout.width, layout.height);
        for (k, item) in page.iter().enumerate() {
            Layout::place(
                &mut bm,
                &contents[*item].bitmap,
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
/// * `contents` - Rendered content per unique item.
/// * `out` - The output folder.
///
/// # Errors
///
/// If a file cannot be written.
fn write_items(
    cfg: &Config,
    layout: &Layout,
    label: &Label,
    contents: &[Content],
    out: &Path,
) -> Result<()> {
    for content in contents {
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
