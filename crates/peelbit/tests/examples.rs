//! Renders every example and compares it, dot for dot, with its preview in demo/.
//! When a change to the output is intended, `make demo` updates the previews.
//! An example with a CSV file of the same name renders once more with it as
//! `--data`, and must come out the same.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Decodes a PNG into its size and 8-bit pixels.
///
/// # Arguments
///
/// * `path` - The PNG file.
fn pixels(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// The configs that `make demo` draws: every example, and demo/codes.toml.
fn configs(root: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = std::fs::read_dir(root.join("examples"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("toml" | "lua")))
        .collect();
    list.push(root.join("demo/codes.toml"));
    list.sort();
    list
}

#[test]
fn examples_match_their_previews() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("examples");
    let mut differ = Vec::new();
    for config in configs(root) {
        let name = config.file_stem().unwrap().to_str().unwrap().to_string();
        let csv = config.with_extension("csv");
        let mut runs = vec![None];
        if csv.is_file() {
            runs.push(Some(csv));
        }
        for data in runs {
            let dir = out.join(&name);
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_peelbit"));
            let empty_cfg = Path::new(env!("CARGO_TARGET_TMPDIR")).join("empty-config");
            cmd.arg(&config)
                .arg("--out")
                .arg(&dir)
                .env("XDG_CONFIG_HOME", &empty_cfg)
                .env("APPDATA", &empty_cfg)
                .env_remove("PEELBIT_CONFIG")
                .env_remove("PEELBIT_PRINTER");
            if let Some(data) = &data {
                cmd.arg("--data").arg(data);
            }
            let run = cmd.output().unwrap();
            assert!(
                run.status.success(),
                "{}: {}",
                config.display(),
                String::from_utf8_lossy(&run.stderr)
            );
            let preview = pixels(&dir.join("preview.png"));
            if preview != pixels(&root.join(format!("demo/{name}.png"))) {
                differ.push(match data {
                    Some(_) => format!("{name} with --data"),
                    None => name.clone(),
                });
            }
        }
    }
    assert!(
        differ.is_empty(),
        "these renders differ from demo/: {differ:?}. Run make demo if the change is intended."
    );
}
