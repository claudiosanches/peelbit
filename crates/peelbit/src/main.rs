//! peelbit: print-ready label PNGs for thermal label printers.

mod select;
mod user;
mod watch;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::{CommandFactory, Parser, ValueHint};
use peelbit_niimbot::{self as niimbot, link, scan};
use peelbit_protocol::Bitmap;
use peelbit_render::block::{IconKey, Renderer, icon_key};
use peelbit_render::config::{self, Block, Config, Graphic, IconOptions, Kind, Label, TableCell};
use peelbit_render::layout::Layout;
use peelbit_render::text::Font;
use peelbit_render::{icons, image, output};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Lays out icons, text, QR codes, barcodes and tables on labels and writes them as
/// PNGs at the printer's exact resolution.
#[derive(Parser)]
#[command(version, about)]
#[command(group(clap::ArgGroup::new("print_mode").args(["print", "print_pngs"])))]
#[command(group(clap::ArgGroup::new("info_mode").multiple(true).args([
    "list", "printer_info", "printers", "save_printer", "remove_printer", "scan",
    "completions", "man", "skill"
])))]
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
    /// Print the label config's JSON Schema and exit.
    #[arg(long, conflicts_with_all = ["config", "out", "data", "print_mode", "watch", "info_mode"])]
    schema: bool,
    /// Rerender whenever the config or an input file changes, until interrupted.
    #[arg(long, conflicts_with_all = ["print_mode", "info_mode"])]
    watch: bool,
    /// Send the labels to the printer after writing them.
    #[arg(long)]
    print: bool,
    /// Print a PNG directly. Repeat to print several files in order.
    #[arg(long = "print-png", value_name = "PNG", value_hint = ValueHint::FilePath,
        conflicts_with_all = ["config", "out", "data", "info_mode"])]
    print_pngs: Vec<PathBuf>,
    /// Label preset for --print-png. Defaults to the label in the user config.
    #[arg(long, value_name = "PRESET", requires = "print_pngs")]
    label: Option<String>,
    /// Print only these labels, counting from 1, in this order: such as 3, 1,4-9 or
    /// 6- for 6 to the end.
    #[arg(long, value_name = "LIST", requires = "print_mode")]
    labels: Option<select::Selection>,
    /// Printer: a configured name from config.toml, a Bluetooth address such as
    /// AA:BB:CC:DD:EE:FF (Linux, classic or BLE), or a serial port such as
    /// /dev/ttyACM0 or COM4.
    #[arg(long, env = "PEELBIT_PRINTER", value_name = "DEVICE")]
    printer: Option<String>,
    /// Print darkness. Defaults to the printer's own default: 2 on a D110, which takes 1 to 3.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
    density: Option<u8>,
    /// Show the printer's model, battery, firmware and loaded roll, then exit.
    #[arg(long)]
    printer_info: bool,
    /// Show configured printers, defaults and the user config path, then exit.
    #[arg(long)]
    printers: bool,
    /// Save or update a named printer in the user config file (with --printer DEVICE,
    /// optional --density and --default), then exit.
    #[arg(long, value_name = "NAME")]
    save_printer: Option<String>,
    /// With --save-printer, set that printer as the default.
    #[arg(long, requires = "save_printer")]
    default: bool,
    /// Remove a named printer from the user config file, then exit.
    #[arg(long, value_name = "NAME")]
    remove_printer: Option<String>,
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

/// Default config names, in lookup order.
const DEFAULT_CONFIGS: [&str; 2] = ["peelbit.toml", "peelbit.lua"];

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
    } else if cli.schema {
        serde_json::to_string_pretty(&config::schema())
            .map(|schema| println!("{schema}"))
            .map_err(Into::into)
    } else if cli.skill {
        print!("{SKILL}");
        Ok(())
    } else if cli.list {
        user::load().and_then(|u| list(&u, json))
    } else if cli.printers {
        user::load().and_then(|u| show_printers(&u, json))
    } else if let Some(name) = cli.save_printer {
        save_printer(
            &name,
            cli.printer.as_deref(),
            cli.density,
            cli.default,
            json,
        )
    } else if let Some(name) = cli.remove_printer {
        remove_printer(&name, json)
    } else if cli.printer_info {
        user::load().and_then(|u| printer_info(&u, cli.printer.as_deref(), json))
    } else if cli.scan {
        scan(json)
    } else if cli.watch {
        watch::run(&cli)
    } else if !cli.print_pngs.is_empty() {
        user::load().and_then(|u| print_pngs(&cli, &u))
    } else {
        user::load().and_then(|u| run(&cli, &u).map(|summary| print_summary(&summary, json)))
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            print_error(&e, json);
            ExitCode::FAILURE
        }
    }
}

/// Reports an error in the selected output format.
fn print_error(error: &anyhow::Error, json: bool) {
    if json {
        println!(
            "{}",
            serde_json::json!({ "ok": false, "error": format!("{error:#}") })
        );
    } else {
        eprintln!("error: {error:#}");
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
/// * `user` - Loaded user configuration.
///
/// # Errors
///
/// If the config is invalid, an icon or font cannot be loaded, or a file cannot be written.
fn run(cli: &Cli, user: &user::Loaded) -> Result<Summary> {
    let path = config_path(cli)?;
    let cfg = config::load(&path, cli.data.as_deref())?;
    render_config(cli, user, &path, &cfg)
}

/// Renders and writes a loaded config, then sends the labels to the printer if requested.
fn render_config(cli: &Cli, user: &user::Loaded, path: &Path, cfg: &Config) -> Result<Summary> {
    let base = path.parent().unwrap_or(Path::new(""));
    let presets = config::presets_with(&user.config.presets)?;
    let label_spec = cfg
        .label
        .as_ref()
        .or(user.config.label.as_ref())
        .ok_or_else(|| {
            let hint = user
                .path
                .as_ref()
                .map(|p| format!(" or set a default label in {}", p.display()))
                .unwrap_or_default();
            anyhow!("{}: missing field `label`{hint}", path.display())
        })?;
    let label = label_spec.resolve_with(&presets)?;
    let layout = Layout::new(&label, &cfg.grid)?;
    let mut warnings = Vec::new();
    if let Some(head) = label.print_width_mm {
        let across = label.dots(label.across_mm(None));
        if across.saturating_sub(2 * label.dots(label.margin_mm)) > label.dots(head) {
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
    let rendered = render_items(&unique, cfg, base, &label, &layout)?;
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

    let out = cli.out.clone().unwrap_or_else(|| cfg.output.dir.clone());
    let out = std::path::absolute(&out).unwrap_or(out);
    prepare_out(&out)?;
    let labels = write_labels(cfg, &layout, &label, contents, &slots, &out)?;
    write_items(cfg, &layout, &label, contents, &out)?;
    let preview = out.join("preview.png");
    output::write_preview(&labels, cfg.output.preview_scale, &preview)?;
    let printed = match cli.print {
        true => print_labels(&labels, &label, user, cli, &mut warnings)?,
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

/// Opens a printer device after resolving its name, address, or port.
///
/// # Arguments
///
/// * `device` - Bluetooth address or serial port.
///
/// # Errors
///
/// If the device cannot be reached.
fn open_printer(device: &str) -> Result<niimbot::Printer> {
    niimbot::Printer::connect(link::open(device)?)
}

/// Decodes and fits each PNG to the chosen label before opening the printer.
fn print_pngs(cli: &Cli, user: &user::Loaded) -> Result<()> {
    let preset = cli.label.clone().map(config::LabelSpec::Preset);
    let label = preset
        .as_ref()
        .or(user.config.label.as_ref())
        .ok_or_else(|| {
            anyhow!("--print-png needs --label PRESET or a default label in the user config")
        })?
        .resolve_with(&config::presets_with(&user.config.presets)?)?;
    let layout = Layout::new(&label, &config::GridOptions::default())?;
    let cell = layout.cell(0);
    let (x, y, right, bottom) = layout.printable;
    let cell = (
        cell.0.max(x),
        cell.1.max(y),
        cell.2.min(right),
        cell.3.min(bottom),
    );
    let mut pages = Vec::new();
    for path in &cli.print_pngs {
        let source = image::load_canvas(path)?;
        let page = if (source.width, source.height) == (layout.width, layout.height) {
            let mut page = source;
            page.threshold();
            page
        } else {
            let w = (cell.2 - cell.0).max(0) as u32;
            let h = (cell.3 - cell.1).max(0) as u32;
            let fitted = image::render(&source, None, w, h, false)
                .with_context(|| format!("fitting {} to the label", path.display()))?;
            let mut page = Bitmap::new(layout.width, layout.height);
            Layout::place(&mut page, &fitted, cell, false);
            page
        };
        if page.ink_box().is_none() {
            bail!(
                "{}: nothing to print after converting to black and white",
                path.display()
            );
        }
        pages.push(page);
    }
    let mut warnings = Vec::new();
    let printed = print_labels(&pages, &label, user, cli, &mut warnings)?;
    if cli.json {
        println!(
            "{}",
            serde_json::json!({ "ok": true, "printed": printed, "warnings": warnings })
        );
    } else {
        for warning in warnings {
            eprintln!("warning: {warning}");
        }
        println!("print  {printed} label(s) sent to the printer");
    }
    Ok(())
}

/// Sends labels to the printer, turned to its print head.
///
/// Returns how many were printed.
///
/// # Arguments
///
/// * `labels` - The labels as written.
/// * `label` - The label size, for the print head width.
/// * `user` - Loaded user configuration.
/// * `cli` - Print selection, printer, density and output format overrides.
/// * `warnings` - Where to add problems that do not stop the print.
///
/// # Errors
///
/// If the selection names a missing label, the printer cannot be reached, is a
/// model peelbit cannot print on, does not take the density or resolution, holds
/// a different kind of roll, a label does not fit its head, or printing fails.
fn print_labels(
    labels: &[Bitmap],
    label: &Label,
    user: &user::Loaded,
    cli: &Cli,
    warnings: &mut Vec<String>,
) -> Result<usize> {
    use niimbot::{Feed, Task};
    let picked = match &cli.labels {
        Some(selection) => selection.pick(labels.len())?,
        None => (0..labels.len()).collect(),
    };
    let target =
        user.config
            .resolve_printer(cli.printer.as_deref(), cli.density, user.path.as_deref())?;
    let mut printer = open_printer(&target.device)?;
    let density = target.density;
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
            if let Some(want) = label.feed
                && want != model.feed
            {
                bail!(
                    "the label is for a printer with feed {} and the {name} has feed {}: use a preset for the {name}",
                    want.name(),
                    model.feed.name()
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
            let feed = label.feed.unwrap_or(Feed::Left);
            (Task::D110, feed, density.unwrap_or(2))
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
    let turn = label.head_across_height(Some(feed));
    let head = label.dots(label.print_width_mm.unwrap_or(label.across_mm(Some(feed))));
    let pages = picked
        .iter()
        .map(|&i| niimbot::to_head(&labels[i], head, turn))
        .collect::<Result<Vec<_>>>()?;
    let total = pages.len();
    printer
        .print(task, label.paper, &pages, density, |n| {
            if !cli.json {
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
/// * `user` - Loaded user configuration.
/// * `device` - The printer name, address or port, if given.
/// * `json` - Print JSON instead of text.
///
/// # Errors
///
/// If the printer cannot be reached or does not answer.
fn printer_info(user: &user::Loaded, device: Option<&str>, json: bool) -> Result<()> {
    let target = user
        .config
        .resolve_printer(device, None, user.path.as_deref())?;
    let mut printer = open_printer(&target.device)?;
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

/// Returns the requested config or the first existing default config.
///
/// # Errors
///
/// If no config was given and neither default exists.
fn config_path(cli: &Cli) -> Result<PathBuf> {
    if let Some(path) = &cli.config {
        return Ok(path.clone());
    }
    DEFAULT_CONFIGS
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
        .ok_or_else(|| {
            anyhow!("no config given and no peelbit.toml or peelbit.lua here, see --help")
        })
}

/// Prints configured printers and user config defaults, as text or JSON.
///
/// # Arguments
///
/// * `user` - Loaded user configuration.
/// * `json` - Print JSON instead of text.
///
/// # Errors
///
/// If JSON serialization fails.
fn show_printers(user: &user::Loaded, json: bool) -> Result<()> {
    let default_name = user.config.default_printer_name();
    let default_printer = user.config.printer.as_deref().or(default_name);
    if json {
        let printers: serde_json::Map<String, serde_json::Value> = user
            .config
            .printers
            .iter()
            .map(|(name, entry)| {
                let value = serde_json::json!({
                    "device": entry.device,
                    "density": entry.density,
                    "default": default_name == Some(name.as_str()),
                });
                (name.clone(), value)
            })
            .collect();
        let value = serde_json::json!({
            "ok": true,
            "config": user.path,
            "exists": user.exists,
            "default_printer": default_printer,
            "density": user.config.density,
            "label": user.config.label,
            "printers": printers,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    let config_line = match &user.path {
        Some(path) if user.exists => path.display().to_string(),
        Some(path) => format!("{} (not created)", path.display()),
        None => "unknown".into(),
    };
    println!("config    {config_line}");
    if let Some(default) = default_printer {
        println!("default   {default}");
    }
    if let Some(density) = user.config.density {
        println!("density   {density}");
    }
    if let Some(label) = &user.config.label {
        let desc = match label {
            config::LabelSpec::Preset(name) => name.clone(),
            config::LabelSpec::Table(t) => match (&t.preset, t.width_mm, t.height_mm) {
                (Some(p), _, _) => format!("{p} (custom)"),
                (None, Some(w), Some(h)) => format!("{w} x {h} mm"),
                _ => "custom".into(),
            },
        };
        println!("label     {desc}");
    }
    if user.config.printers.is_empty() {
        println!("printers  none configured");
    } else {
        println!("printers");
        let width = user
            .config
            .printers
            .keys()
            .map(String::len)
            .max()
            .unwrap_or(0);
        for (name, entry) in &user.config.printers {
            let mut tags = Vec::new();
            if let Some(d) = entry.density {
                tags.push(format!("density {d}"));
            }
            if default_name == Some(name.as_str()) {
                tags.push("default".into());
            }
            if tags.is_empty() {
                println!("  {name:<width$}  {}", entry.device);
            } else {
                println!("  {name:<width$}  {}  ({})", entry.device, tags.join(", "));
            }
        }
    }
    Ok(())
}

/// Saves or updates a named printer in the user config file.
///
/// # Arguments
///
/// * `name` - Short name for the printer.
/// * `device` - Bluetooth address or serial port (optional when updating an existing printer).
/// * `density` - Optional per-printer darkness.
/// * `set_default` - Whether to mark this printer as the default.
/// * `json` - Print JSON instead of text.
///
/// # Errors
///
/// If the user config cannot be loaded, the name or device is invalid, or writing fails.
fn save_printer(
    name: &str,
    device: Option<&str>,
    density: Option<u8>,
    set_default: bool,
    json: bool,
) -> Result<()> {
    let mut loaded = user::load_for_write()?;
    let path = loaded
        .path
        .clone()
        .ok_or_else(|| anyhow!("cannot determine user config path"))?;
    // Ignore PEELBIT_PRINTER if it merely echoes the name of an existing printer being updated.
    let device = match device {
        Some(d) if d == name && loaded.config.printers.contains_key(name) => None,
        other => other,
    };
    let saved = loaded
        .config
        .save_printer(name, device, density, set_default)?;
    user::write(&path, &loaded.config)?;
    if json {
        let value = serde_json::json!({
            "ok": true,
            "config": path,
            "name": saved.name,
            "device": saved.device,
            "density": saved.density,
            "default": saved.default,
            "updated": saved.updated,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    let verb = if saved.updated { "updated" } else { "saved" };
    let mut tags = Vec::new();
    if let Some(d) = saved.density {
        tags.push(format!("density {d}"));
    }
    if saved.default {
        tags.push("default".into());
    }
    if tags.is_empty() {
        println!(
            "{verb} printer {} ({}) in {}",
            saved.name,
            saved.device,
            path.display()
        );
    } else {
        println!(
            "{verb} printer {} ({}, {}) in {}",
            saved.name,
            saved.device,
            tags.join(", "),
            path.display()
        );
    }
    Ok(())
}

/// Removes a named printer from the user config file.
///
/// # Arguments
///
/// * `name` - Name of the printer to remove.
/// * `json` - Print JSON instead of text.
///
/// # Errors
///
/// If the config cannot be loaded, the name is unknown, or writing fails.
fn remove_printer(name: &str, json: bool) -> Result<()> {
    let mut loaded = user::load_for_write()?;
    let path = loaded
        .path
        .clone()
        .ok_or_else(|| anyhow!("cannot determine user config path"))?;
    let removed = loaded.config.remove_printer(name)?;
    user::write(&path, &loaded.config)?;
    if json {
        let value = serde_json::json!({
            "ok": true,
            "config": path,
            "name": name,
            "device": removed.device,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    println!(
        "removed printer {name} ({}) from {}",
        removed.device,
        path.display()
    );
    Ok(())
}

/// Prints the label presets and the built-in pixel icons, as text or JSON.
///
/// # Arguments
///
/// * `user` - Loaded user configuration, for custom presets.
/// * `json` - Print JSON instead of text.
///
/// # Errors
///
/// If a built-in or user preset file is invalid.
fn list(user: &user::Loaded, json: bool) -> Result<()> {
    let presets = config::presets_with(&user.config.presets)?;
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
                    "feed": p.feed,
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
        let feed = p
            .feed
            .map(|f| format!(", feed {}", f.name()))
            .unwrap_or_default();
        println!(
            "  {name:<32} {} x {} mm, {} dpi, {}{feed}",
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

    let mut renderer = Renderer::new(cfg, label, &icons, font.as_ref(), base);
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
        let first_cell = spec.table.as_ref().map(|rows| {
            rows.iter()
                .flatten()
                .next()
                .map_or("table", TableCell::text)
        });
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
        if cfg.mirror {
            bm.mirror();
        }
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
        if cfg.mirror {
            bm.mirror();
        }
        if cfg.output.threshold {
            bm.threshold();
        }
        let path = out.join("items").join(format!("{}.png", content.name));
        output::write_label(&bm, label.dpi, &path)?;
    }
    Ok(())
}
