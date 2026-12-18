//! Rerender a design when its input files change.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::Result;
use peelbit_render::config::{self, Config, Graphic, Kind};
use peelbit_render::text::Font;

use super::{
    Cli, DEFAULT_CONFIGS, Summary, config_path, print_error, print_summary, render_config,
};

/// File metadata, or `None` while the file is absent or unreadable.
type Stamp = Option<(SystemTime, u64)>;

/// Renders initially and on changes until the process is interrupted.
pub(super) fn run(cli: &Cli) -> ! {
    let configs = match &cli.config {
        Some(path) => vec![path.clone()],
        None => DEFAULT_CONFIGS.map(PathBuf::from).into(),
    };
    let mut inputs: HashMap<_, _> = configs
        .into_iter()
        .chain(cli.data.clone())
        .chain(super::user::config_path().0)
        .map(|path| {
            let current = stamp(&path);
            (path, current)
        })
        .collect();
    let mut assets = HashMap::new();
    if !cli.json {
        eprintln!("Watching input files. Press Ctrl+C to stop.");
    }
    loop {
        match render(cli, &mut assets).and_then(|summary| {
            if cli.json {
                println!("{}", serde_json::to_string(&summary)?);
            } else {
                print_summary(&summary, false);
            }
            Ok(())
        }) {
            Ok(()) => {}
            Err(error) => print_error(&error, cli.json),
        }
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let mut changed = false;
            for (path, previous) in inputs.iter_mut().chain(assets.iter_mut()) {
                let current = stamp(path);
                changed |= current != *previous;
                *previous = current;
            }
            if changed {
                break;
            }
        }
    }
}

/// Renders using the same path as one-shot rendering, keeping assets watched after a failed save.
fn render(cli: &Cli, assets: &mut HashMap<PathBuf, Stamp>) -> Result<Summary> {
    let path = config_path(cli)?;
    let cfg = config::load(&path, cli.data.as_deref())?;
    let base = path.parent().unwrap_or(Path::new(""));
    *assets = asset_paths(&cfg, base)
        .into_iter()
        .map(|file| {
            let current = assets.get(&file).copied().unwrap_or_else(|| stamp(&file));
            (file, current)
        })
        .collect();
    let user = super::user::load()?;
    render_config(cli, &user, &path, &cfg)
}

/// Lists the local assets referenced by the loaded config.
fn asset_paths(cfg: &Config, base: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = cfg
        .icons
        .pixel_file
        .as_deref()
        .into_iter()
        .chain(Font::file_path(&cfg.text.font))
        .map(|file| base.join(file))
        .collect();
    for item in &cfg.items {
        item.walk(&mut |block| match block.kind() {
            Ok(Kind::Graphic(Graphic::Image(file), _)) => paths.push(base.join(file)),
            Ok(Kind::Graphic(Graphic::Icon(name), _)) if name.ends_with(".svg") => {
                paths.push(base.join(name));
            }
            _ => {}
        });
    }
    paths
}

/// Reads a file's modification time and size, following replacements at the same path.
fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}
