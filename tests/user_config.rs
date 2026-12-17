//! Verifies user config loading (`PEELBIT_CONFIG` / `config.toml`), `--printers`,
//! custom `[presets.*]`, and default `label` fallback.

use std::path::Path;
use std::process::Command;

/// Runs peelbit with an explicit user config file and parses its JSON output.
///
/// # Arguments
///
/// * `user_cfg` - Path to pass via `PEELBIT_CONFIG`.
/// * `args` - CLI arguments, without `--json`.
fn run_json(user_cfg: &Path, args: &[&str]) -> (bool, serde_json::Value) {
    let run = Command::new(env!("CARGO_BIN_EXE_peelbit"))
        .args(args)
        .arg("--json")
        .env("PEELBIT_CONFIG", user_cfg)
        .env_remove("PEELBIT_PRINTER")
        .output()
        .unwrap();
    let json = serde_json::from_slice(&run.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&run.stdout)));
    (run.status.success(), json)
}

#[test]
fn user_config_lists_printers_merges_presets_and_supplies_default_label() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("user-config");
    std::fs::create_dir_all(&dir).unwrap();

    let user_cfg = dir.join("config.toml");
    std::fs::write(
        &user_cfg,
        r#"
printer = "desk"
density = 4
label = "desk-40"

[printers.desk]
device = "C5:59:39:02:05:79"
density = 5

[printers.office]
device = "AA:BB:CC:DD:EE:FF"

[presets.desk-40]
preset = "niimbot-d110-40x12"
margin_mm = 1
"#,
    )
    .unwrap();

    let (ok, printers) = run_json(&user_cfg, &["--printers"]);
    assert!(ok, "{printers}");
    assert_eq!(printers["ok"], true);
    assert_eq!(printers["exists"], true);
    assert_eq!(printers["default_printer"], "desk");
    assert_eq!(printers["density"], 4);
    assert_eq!(printers["label"], "desk-40");
    assert_eq!(printers["printers"]["desk"]["device"], "C5:59:39:02:05:79");
    assert_eq!(printers["printers"]["desk"]["density"], 5);
    assert_eq!(printers["printers"]["desk"]["default"], true);
    assert_eq!(printers["printers"]["office"]["default"], false);

    let (ok, list) = run_json(&user_cfg, &["--list"]);
    assert!(ok, "{list}");
    assert_eq!(list["presets"]["desk-40"]["width_mm"], 40.0);
    assert_eq!(list["presets"]["desk-40"]["margin_mm"], 1.0);

    // Job config omits `label` and inherits `desk-40` from user config.
    let job = dir.join("job.toml");
    std::fs::write(&job, "items = [{ text = 'HDMI 1' }]\n").unwrap();
    let out = dir.join("out");
    let (ok, summary) = run_json(
        &user_cfg,
        &[job.to_str().unwrap(), "-o", out.to_str().unwrap()],
    );
    assert!(ok, "{summary}");
    assert_eq!(summary["ok"], true);
    assert_eq!(summary["label"]["width_mm"], 40.0);
    assert_eq!(summary["label"]["height_mm"], 12.0);
    assert_eq!(summary["warnings"], serde_json::json!([]));
}

#[test]
fn missing_explicit_user_config_is_an_error() {
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("does-not-exist.toml");
    let (ok, res) = run_json(&missing, &["--printers"]);
    assert!(!ok);
    assert_eq!(res["ok"], false);
    assert!(res["error"].as_str().unwrap().contains("file not found"));
}

#[test]
fn save_and_remove_printer_cli_creates_and_updates_user_config() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("save-printer");
    let _ = std::fs::remove_dir_all(&dir);
    let user_cfg = dir.join("nested").join("config.toml");

    let (ok, res) = run_json(
        &user_cfg,
        &[
            "--save-printer",
            "desk",
            "--printer",
            "C5:59:39:02:05:79",
            "--density",
            "5",
        ],
    );
    assert!(ok, "{res}");
    assert_eq!(res["ok"], true);
    assert_eq!(res["name"], "desk");
    assert_eq!(res["device"], "C5:59:39:02:05:79");
    assert_eq!(res["density"], 5);
    assert_eq!(res["default"], true);
    assert_eq!(res["updated"], false);
    assert!(user_cfg.is_file());

    let (ok, res) = run_json(
        &user_cfg,
        &[
            "--save-printer",
            "office",
            "--printer",
            "AA:BB:CC:DD:EE:FF",
            "--default",
        ],
    );
    assert!(ok, "{res}");
    assert_eq!(res["default"], true);

    let (ok, listed) = run_json(&user_cfg, &["--printers"]);
    assert!(ok, "{listed}");
    assert_eq!(listed["default_printer"], "office");
    assert_eq!(listed["printers"]["desk"]["density"], 5);
    assert_eq!(listed["printers"]["office"]["default"], true);

    let (ok, res) = run_json(&user_cfg, &["--remove-printer", "office"]);
    assert!(ok, "{res}");
    assert_eq!(res["name"], "office");

    let (ok, listed) = run_json(&user_cfg, &["--printers"]);
    assert!(ok, "{listed}");
    assert_eq!(listed["default_printer"], "desk");
    assert!(listed["printers"].get("office").is_none());
}
