//! Keeps the skill that `--skill` prints true: every config in it renders
//! cleanly, and it names every preset.

use std::path::Path;
use std::process::Command;

/// The skill's text.
const SKILL: &str = include_str!("../assets/skill.md");

/// Runs peelbit and parses its JSON output.
///
/// # Arguments
///
/// * `args` - Arguments, without `--json`.
fn peelbit(args: &[&str]) -> serde_json::Value {
    let empty_cfg = Path::new(env!("CARGO_TARGET_TMPDIR")).join("empty-config");
    let run = Command::new(env!("CARGO_BIN_EXE_peelbit"))
        .args(args)
        .arg("--json")
        .env("XDG_CONFIG_HOME", &empty_cfg)
        .env("APPDATA", &empty_cfg)
        .env_remove("PEELBIT_CONFIG")
        .env_remove("PEELBIT_PRINTER")
        .output()
        .unwrap();
    serde_json::from_slice(&run.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&run.stdout)))
}

/// Returns the fenced code blocks of a language, in order.
///
/// # Arguments
///
/// * `text` - Markdown text containing fenced code blocks.
/// * `lang` - The language after the opening fence.
fn blocks(text: &str, lang: &str) -> Vec<String> {
    let open = format!("```{lang}\n");
    text.replace("\r\n", "\n")
        .split(open.as_str())
        .skip(1)
        .map(|rest| rest.split("```").next().unwrap().to_string())
        .collect()
}

#[test]
fn skill_configs_render_cleanly() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("skill");
    std::fs::create_dir_all(&dir).unwrap();
    let configs: Vec<(String, String)> = blocks(SKILL, "toml")
        .into_iter()
        .map(|b| ("toml".to_string(), b))
        .chain(
            blocks(SKILL, "lua")
                .into_iter()
                .map(|b| ("lua".to_string(), b)),
        )
        .collect();
    assert!(configs.len() >= 5);
    for (n, (ext, text)) in configs.iter().enumerate() {
        let file = dir.join(format!("config-{n}.{ext}"));
        std::fs::write(&file, text).unwrap();
        let out = dir.join(format!("out-{n}"));
        let res = peelbit(&[file.to_str().unwrap(), "-o", out.to_str().unwrap()]);
        assert_eq!(res["ok"], true, "{text}\n{res}");
        assert_eq!(res["warnings"], serde_json::json!([]), "{text}");
        let items = res["items"].as_array().unwrap();
        assert!(items.iter().all(|i| i["fits"] == true), "{text}");
    }
}

#[test]
fn blocks_accept_windows_line_endings() {
    let windows_skill = SKILL.replace("\r\n", "\n").replace('\n', "\r\n");
    for lang in ["toml", "lua"] {
        assert_eq!(blocks(SKILL, lang), blocks(&windows_skill, lang));
    }
}

#[test]
fn skill_names_every_preset() {
    let list = peelbit(&["--list"]);
    for name in list["presets"].as_object().unwrap().keys() {
        assert!(
            SKILL.contains(&format!("`{name}`")),
            "{name} is not in the skill"
        );
    }
}
