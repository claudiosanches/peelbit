//! User-level configuration loaded from `$PEELBIT_CONFIG`,
//! `$XDG_CONFIG_HOME/peelbit/config.toml`, `%APPDATA%\peelbit\config.toml` on
//! Windows, or `~/.config/peelbit/config.toml`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use peelbit_niimbot::link;
use peelbit_render::config::{self, LabelSpec, LabelTable};
use serde::{Deserialize, Serialize};

/// Global user configuration.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct UserConfig {
    /// Default printer: a name in `printers`, or a Bluetooth address / serial port.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub printer: Option<String>,
    /// Default print darkness (1 to 5), overridden by per-printer density and `--density`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<u8>,
    /// Default label preset or table when a job config omits `label`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<LabelSpec>,
    /// Named printers, referenced by `--printer NAME`, `PEELBIT_PRINTER`, or `printer`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub printers: BTreeMap<String, PrinterEntry>,
    /// Custom label presets, merged with the built-in presets.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub presets: BTreeMap<String, LabelTable>,
}

/// One named printer in `[printers.<name>]`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PrinterEntry {
    /// Bluetooth address (with optional `bt:` or `ble:` prefix) or serial port.
    pub device: String,
    /// Optional default print darkness (1 to 5) for this printer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<u8>,
}

/// Summary returned after saving or updating a named printer.
#[derive(Debug, PartialEq, Eq)]
pub struct SavedPrinter {
    /// Configured name of the printer.
    pub name: String,
    /// Saved device address or serial port.
    pub device: String,
    /// Saved per-printer density, if any.
    pub density: Option<u8>,
    /// Whether this printer is now the default.
    pub default: bool,
    /// True when an existing entry was updated; false when a new one was added.
    pub updated: bool,
}

/// Result of loading the user config file.
#[derive(Debug, Default)]
pub struct Loaded {
    /// Path where the user config lives, if a config directory could be determined.
    pub path: Option<PathBuf>,
    /// Whether the config file existed on disk.
    pub exists: bool,
    /// Parsed settings, or defaults when the file does not exist.
    pub config: UserConfig,
}

/// A resolved printer target and effective print darkness.
#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedPrinter {
    /// The configured printer name, if resolved from `[printers.<name>]`.
    pub name: Option<String>,
    /// The underlying Bluetooth address or serial port.
    pub device: String,
    /// Effective density override from `--density`, per-printer config, or global config.
    pub density: Option<u8>,
}

/// Returns the user config file path and whether it was set explicitly via `PEELBIT_CONFIG`.
pub(crate) fn config_path() -> (Option<PathBuf>, bool) {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = var("PEELBIT_CONFIG") {
        return (Some(path), true);
    }
    let base = match var("XDG_CONFIG_HOME") {
        Some(dir) => Some(dir),
        None if cfg!(windows) => {
            var("APPDATA").or_else(|| var("USERPROFILE").map(|h| h.join(".config")))
        }
        None => var("HOME").map(|h| h.join(".config")),
    };
    (
        base.map(|dir| dir.join("peelbit").join("config.toml")),
        false,
    )
}

/// Loads and validates the user config file, if present.
///
/// A missing default file returns default settings without error. An explicit
/// `PEELBIT_CONFIG` path that does not exist is an error.
///
/// # Errors
///
/// If the file cannot be read, contains invalid TOML or unknown fields, or fails validation.
pub fn load() -> Result<Loaded> {
    load_inner(true)
}

/// Loads the user config file for editing, allowing a missing `PEELBIT_CONFIG`
/// path so a new file can be created there.
///
/// # Errors
///
/// If an existing file cannot be read or is invalid, or no config path is known.
pub fn load_for_write() -> Result<Loaded> {
    let loaded = load_inner(false)?;
    if loaded.path.is_none() {
        bail!("cannot determine user config path: set HOME, XDG_CONFIG_HOME or PEELBIT_CONFIG");
    }
    Ok(loaded)
}

/// Shared loader behind [`load`] and [`load_for_write`].
///
/// # Arguments
///
/// * `require_explicit` - Fail when `PEELBIT_CONFIG` points to a missing file.
///
/// # Errors
///
/// If the file is required and missing, unreadable, or invalid.
fn load_inner(require_explicit: bool) -> Result<Loaded> {
    let (path, explicit) = config_path();
    let Some(path) = path else {
        return Ok(Loaded::default());
    };
    if !path.exists() {
        if explicit && require_explicit {
            bail!("reading {}: file not found", path.display());
        }
        return Ok(Loaded {
            path: Some(path),
            exists: false,
            config: UserConfig::default(),
        });
    }
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let config = parse(&text).with_context(|| format!("{}", path.display()))?;
    Ok(Loaded {
        path: Some(path),
        exists: true,
        config,
    })
}

/// Writes the user config as TOML, creating parent directories if needed.
///
/// # Arguments
///
/// * `path` - Destination file path.
/// * `config` - Validated user config to write.
///
/// # Errors
///
/// If serialization, directory creation, or writing fails.
pub fn write(path: &Path, config: &UserConfig) -> Result<()> {
    config.validate()?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let text = toml::to_string_pretty(config).context("serializing user config")?;
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

/// Parses and validates a user config TOML document.
///
/// # Arguments
///
/// * `text` - TOML source text.
///
/// # Errors
///
/// If deserialization or validation fails.
pub fn parse(text: &str) -> Result<UserConfig> {
    let de = toml::Deserializer::parse(text)?;
    let cfg: UserConfig = serde_path_to_error::deserialize(de).map_err(|e| {
        let path = e.path().to_string();
        if path == "." {
            anyhow!("{}", e.inner())
        } else {
            anyhow!("{path}: {}", e.inner())
        }
    })?;
    cfg.validate()?;
    Ok(cfg)
}

/// Checks that a density value is in `1..=5`.
///
/// # Arguments
///
/// * `density` - Density value to check.
/// * `field` - Field path for error messages.
///
/// # Errors
///
/// If density is outside `1..=5`.
fn check_density(density: u8, field: &str) -> Result<()> {
    if !(1..=5).contains(&density) {
        bail!("{field}: density must be 1 to 5, got {density}");
    }
    Ok(())
}

impl UserConfig {
    /// Validates every field, printer entry, custom preset, and default label.
    ///
    /// # Errors
    ///
    /// If any value is out of range, a device or printer reference is invalid,
    /// or a preset / default label cannot be resolved.
    fn validate(&self) -> Result<()> {
        if let Some(density) = self.density {
            check_density(density, "density")?;
        }
        for (name, entry) in &self.printers {
            if !link::is_device(&entry.device) {
                bail!(
                    "printers.{name}.device: {:?} is neither a Bluetooth address nor a serial port",
                    entry.device
                );
            }
            if let Some(density) = entry.density {
                check_density(density, &format!("printers.{name}.density"))?;
            }
        }
        if let Some(default) = &self.printer
            && !self.printers.contains_key(default)
            && !link::is_device(default)
        {
            if self.printers.is_empty() {
                bail!(
                    "printer: {default:?} is neither a configured printer nor a Bluetooth address or serial port"
                );
            }
            let names: Vec<&str> = self.printers.keys().map(String::as_str).collect();
            bail!(
                "printer: unknown printer {default:?}; configured printers are {}",
                names.join(", ")
            );
        }
        let all_presets = config::presets_with(&self.presets)?;
        if let Some(label) = &self.label {
            label.resolve_with(&all_presets).context("label")?;
        }
        Ok(())
    }

    /// Returns the name of the default printer if it resolves to an entry in `[printers.*]`.
    pub fn default_printer_name(&self) -> Option<&str> {
        if let Some(name) = self.printer.as_deref() {
            return self.printers.contains_key(name).then_some(name);
        }
        if self.printers.len() == 1 {
            return self.printers.keys().next().map(String::as_str);
        }
        None
    }

    /// Adds or updates a named printer in `[printers.<name>]`.
    ///
    /// If the printer already exists and `device` is None, its existing device
    /// is kept. When adding the first printer and no default is set, it becomes
    /// the default automatically.
    ///
    /// # Arguments
    ///
    /// * `name` - Short name for the printer, such as `desk`.
    /// * `device` - Bluetooth address or serial port, required for a new printer.
    /// * `density` - Optional per-printer darkness (1 to 5).
    /// * `set_default` - Whether to set top-level `printer = name`.
    ///
    /// # Errors
    ///
    /// If the name or device is invalid, density is out of range, or a new
    /// printer has no device.
    pub fn save_printer(
        &mut self,
        name: &str,
        device: Option<&str>,
        density: Option<u8>,
        set_default: bool,
    ) -> Result<SavedPrinter> {
        let name = name.trim();
        if name.is_empty() {
            bail!("printer name cannot be empty");
        }
        if link::is_device(name) {
            bail!(
                "printer name {name:?} looks like a device address: pick a short name such as desk"
            );
        }
        if let Some(d) = density {
            check_density(d, "density")?;
        }
        let existing = self.printers.get(name).cloned();
        let updated = existing.is_some();
        let device = match device {
            Some(d) => {
                if !link::is_device(d) {
                    bail!("{d:?} is neither a Bluetooth address nor a serial port");
                }
                d.to_owned()
            }
            None => existing
                .as_ref()
                .map(|e| e.device.clone())
                .ok_or_else(|| anyhow!("pass --printer DEVICE to save a new printer {name:?}"))?,
        };
        let density = density.or_else(|| existing.and_then(|e| e.density));
        let make_default = set_default || (self.printers.is_empty() && self.printer.is_none());
        self.printers.insert(
            name.to_owned(),
            PrinterEntry {
                device: device.clone(),
                density,
            },
        );
        if make_default {
            self.printer = Some(name.to_owned());
        }
        self.validate()?;
        Ok(SavedPrinter {
            name: name.to_owned(),
            device,
            density,
            default: self.default_printer_name() == Some(name),
            updated,
        })
    }

    /// Removes a named printer from `[printers.<name>]`.
    ///
    /// Clears top-level `printer` if it pointed to the removed printer.
    ///
    /// # Arguments
    ///
    /// * `name` - Name of the configured printer to remove.
    ///
    /// # Errors
    ///
    /// If no printer with that name is configured.
    pub fn remove_printer(&mut self, name: &str) -> Result<PrinterEntry> {
        let removed = self.printers.remove(name).ok_or_else(|| {
            if self.printers.is_empty() {
                anyhow!("unknown printer {name:?}: no printers are configured")
            } else {
                let names: Vec<&str> = self.printers.keys().map(String::as_str).collect();
                anyhow!(
                    "unknown printer {name:?}: configured printers are {}",
                    names.join(", ")
                )
            }
        })?;
        if self.printer.as_deref() == Some(name) {
            self.printer = None;
        }
        Ok(removed)
    }

    /// Resolves which printer device and density to use for a command.
    ///
    /// Precedence for printer: `cli_printer` (includes `PEELBIT_PRINTER`) ->
    /// `config.printer` -> the sole entry in `config.printers`.
    /// Precedence for density: `cli_density` -> per-printer `density` ->
    /// top-level `config.density`.
    ///
    /// # Arguments
    ///
    /// * `cli_printer` - Value of `--printer` / `PEELBIT_PRINTER`, if given.
    /// * `cli_density` - Value of `--density`, if given.
    /// * `config_path` - Path to the user config file, for error hints.
    ///
    /// # Errors
    ///
    /// If no printer is selected or the requested name is unknown.
    pub fn resolve_printer(
        &self,
        cli_printer: Option<&str>,
        cli_density: Option<u8>,
        config_path: Option<&Path>,
    ) -> Result<ResolvedPrinter> {
        let where_cfg = config_path
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "config.toml".into());
        let selector = match cli_printer.or(self.printer.as_deref()) {
            Some(s) => s,
            None if self.printers.len() == 1 => {
                self.printers.keys().next().map(String::as_str).unwrap()
            }
            None if self.printers.len() > 1 => {
                let names: Vec<&str> = self.printers.keys().map(String::as_str).collect();
                bail!(
                    "multiple printers configured ({}): pass --printer NAME or set printer in {where_cfg}",
                    names.join(", ")
                );
            }
            None => {
                bail!(
                    "no printer given: use --printer DEVICE, set PEELBIT_PRINTER, or configure one in {where_cfg}"
                );
            }
        };

        if let Some(entry) = self.printers.get(selector) {
            return Ok(ResolvedPrinter {
                name: Some(selector.to_owned()),
                device: entry.device.clone(),
                density: cli_density.or(entry.density).or(self.density),
            });
        }
        if link::is_device(selector) {
            return Ok(ResolvedPrinter {
                name: None,
                device: selector.to_owned(),
                density: cli_density.or(self.density),
            });
        }
        if self.printers.is_empty() {
            bail!(
                "{selector:?} is neither a configured printer nor a Bluetooth address or serial port"
            );
        }
        let names: Vec<&str> = self.printers.keys().map(String::as_str).collect();
        bail!(
            "unknown printer {selector:?}: configured printers are {} (or pass a Bluetooth address or serial port)",
            names.join(", ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_named_printers_and_density_precedence() {
        let cfg = parse(
            r#"
            printer = "desk"
            density = 3
            label = "niimbot-d110-40x12"

            [printers.desk]
            device = "C5:59:39:02:05:79"
            density = 5

            [printers.office]
            device = "ble:AA:BB:CC:DD:EE:FF"
            "#,
        )
        .unwrap();

        assert_eq!(cfg.default_printer_name(), Some("desk"));

        // Default printer uses its own density.
        assert_eq!(
            cfg.resolve_printer(None, None, None).unwrap(),
            ResolvedPrinter {
                name: Some("desk".into()),
                device: "C5:59:39:02:05:79".into(),
                density: Some(5),
            }
        );

        // CLI density overrides per-printer density.
        assert_eq!(
            cfg.resolve_printer(None, Some(2), None).unwrap().density,
            Some(2)
        );

        // Named printer without its own density falls back to global density.
        assert_eq!(
            cfg.resolve_printer(Some("office"), None, None).unwrap(),
            ResolvedPrinter {
                name: Some("office".into()),
                device: "ble:AA:BB:CC:DD:EE:FF".into(),
                density: Some(3),
            }
        );

        // Raw address bypasses the map and inherits global density.
        assert_eq!(
            cfg.resolve_printer(Some("11:22:33:44:55:66"), None, None)
                .unwrap(),
            ResolvedPrinter {
                name: None,
                device: "11:22:33:44:55:66".into(),
                density: Some(3),
            }
        );

        // Unknown name errors and lists configured names.
        let err = cfg.resolve_printer(Some("lab"), None, None).unwrap_err();
        assert!(err.to_string().contains("desk, office"));
    }

    #[test]
    fn sole_printer_is_implicit_default_and_multiple_require_selection() {
        let single = parse(
            r#"
            [printers.desk]
            device = "C5:59:39:02:05:79"
            "#,
        )
        .unwrap();
        assert_eq!(single.default_printer_name(), Some("desk"));
        assert_eq!(
            single.resolve_printer(None, None, None).unwrap().device,
            "C5:59:39:02:05:79"
        );

        let multi = parse(
            r#"
            [printers.desk]
            device = "C5:59:39:02:05:79"

            [printers.office]
            device = "AA:BB:CC:DD:EE:FF"
            "#,
        )
        .unwrap();
        assert_eq!(multi.default_printer_name(), None);
        let err = multi.resolve_printer(None, None, None).unwrap_err();
        assert!(err.to_string().contains("multiple printers configured"));
    }

    #[test]
    fn custom_presets_can_inherit_and_supply_default_label() {
        let cfg = parse(
            r#"
            label = "wide-40"

            [presets.wide-40]
            preset = "niimbot-d110-40x12"
            margin_mm = 1.5
            "#,
        )
        .unwrap();
        let all = config::presets_with(&cfg.presets).unwrap();
        let resolved = cfg.label.as_ref().unwrap().resolve_with(&all).unwrap();
        assert_eq!(
            (resolved.width_mm, resolved.height_mm, resolved.margin_mm),
            (40.0, 12.0, 1.5)
        );
    }

    #[test]
    fn rejects_bad_values_unknown_fields_and_preset_cycles() {
        assert!(parse("density = 6").is_err());
        assert!(parse("density = 0").is_err());
        assert!(parse("unknown_key = true").is_err());
        assert!(parse("printer = 'missing'").is_err());
        assert!(parse("[printers.a]\ndevice = 'not-a-device'").is_err());
        assert!(parse("[presets.a]\npreset = 'b'\n[presets.b]\npreset = 'a'").is_err());
    }

    #[test]
    fn saves_updates_and_removes_printers() {
        let mut cfg = UserConfig::default();

        // First printer becomes default automatically.
        let first = cfg
            .save_printer("desk", Some("C5:59:39:02:05:79"), Some(5), false)
            .unwrap();
        assert!(!first.updated);
        assert!(first.default);
        assert_eq!(cfg.printer.as_deref(), Some("desk"));

        // Second printer does not steal default unless --default is passed.
        let second = cfg
            .save_printer("office", Some("AA:BB:CC:DD:EE:FF"), None, false)
            .unwrap();
        assert!(!second.default);
        assert_eq!(cfg.printer.as_deref(), Some("desk"));

        // Updating an existing printer keeps its device and can switch default.
        let updated = cfg.save_printer("office", None, Some(3), true).unwrap();
        assert!(updated.updated);
        assert!(updated.default);
        assert_eq!(updated.device, "AA:BB:CC:DD:EE:FF");
        assert_eq!(updated.density, Some(3));

        // Round-trips cleanly through TOML serialization.
        let roundtrip = parse(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
        assert_eq!(roundtrip.printer.as_deref(), Some("office"));
        assert_eq!(roundtrip.printers, cfg.printers);

        // Removing the default clears top-level printer, leaving desk as sole implicit default.
        cfg.remove_printer("office").unwrap();
        assert_eq!(cfg.printer, None);
        assert_eq!(cfg.default_printer_name(), Some("desk"));

        // Rejects empty/device names and missing device for new printer.
        assert!(
            cfg.save_printer("", Some("AA:BB:CC:DD:EE:FF"), None, false)
                .is_err()
        );
        assert!(
            cfg.save_printer("AA:BB:CC:DD:EE:FF", Some("AA:BB:CC:DD:EE:FF"), None, false)
                .is_err()
        );
        assert!(cfg.save_printer("lab", None, None, false).is_err());
        assert!(cfg.remove_printer("lab").is_err());
    }
}
