//! Verifies the warning for labels with ink where the print head cannot reach,
//! on printers whose head spans the short side and the roll's width.

use std::path::Path;
use std::process::Command;

/// Renders a config with no user config and returns its JSON warnings.
///
/// # Arguments
///
/// * `name` - File name for the config, unique per test.
/// * `config` - The config's TOML.
fn warnings(name: &str, config: &str) -> Vec<String> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("print-head");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.toml"));
    std::fs::write(&path, config).unwrap();
    let user_cfg = dir.join("empty-user-config.toml");
    std::fs::write(&user_cfg, "").unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_peelbit"))
        .arg(&path)
        .args(["--json", "-o"])
        .arg(dir.join(name))
        .env("PEELBIT_CONFIG", &user_cfg)
        .output()
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(json["ok"], true, "{json}");
    json["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_owned())
        .collect()
}

/// Whether a warning says the label is wider than the head inside its margins.
fn wider(warnings: &[String]) -> bool {
    warnings.iter().any(|w| w.contains("wider than the"))
}

#[test]
fn labels_wider_than_the_head_warn() {
    let item = "items = [{ text = 'A' }]\n";
    for (name, label, warns) in [
        ("d110-14", "'niimbot-d110-30x14'", false),
        (
            "d110-14-no-margin",
            "{ preset = 'niimbot-d110-30x14', margin_mm = 0 }",
            true,
        ),
        ("b1-50", "'niimbot-b1-50x30'", false),
        (
            "b1-50-no-margin",
            "{ preset = 'niimbot-b1-50x30', margin_mm = 0 }",
            true,
        ),
        (
            "b1-50-portrait-no-margin",
            "{ preset = 'niimbot-b1-50x30', width_mm = 30, height_mm = 50, margin_mm = 0 }",
            true,
        ),
        (
            "b1-40-no-margin",
            "{ preset = 'niimbot-b1-40x30', margin_mm = 0 }",
            false,
        ),
    ] {
        let got = warnings(name, &format!("label = {label}\n{item}"));
        assert_eq!(wider(&got), warns, "{name}: {got:?}");
    }
}
