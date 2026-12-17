//! Finds Niimbot printers nearby over classic Bluetooth and Bluetooth Low Energy.
//! Linux only, through BlueZ on the system D-Bus.

use anyhow::Result;
use serde::Serialize;

use crate::niimbot::MODELS;

/// A printer found nearby.
#[derive(Debug, Serialize)]
pub struct Found {
    /// Its Bluetooth address, as in `AA:BB:CC:DD:EE:FF`.
    pub address: String,
    /// The name it gave.
    pub name: String,
    /// The model its name starts with.
    pub model: &'static str,
    /// Bluetooth transport: `ble`, `classic`, or `bluetooth`.
    pub transport: &'static str,
}

/// What a scan found.
#[derive(Debug, Serialize)]
pub struct Scan {
    /// Niimbot printers, by name.
    pub printers: Vec<Found>,
    /// How many other devices answered.
    pub others: usize,
}

/// Returns the model a device's name starts with, as Niimbot printers name
/// themselves: the model, a dash, and a serial number, as in `D110-H1234`.
///
/// # Arguments
///
/// * `name` - The device's name.
pub fn model_of(name: &str) -> Option<&'static str> {
    let norm = |s: &str| s.to_uppercase().replace([' ', '_'], "-");
    let name = norm(name);
    MODELS
        .iter()
        .map(|m| (m.name, norm(m.name)))
        .filter(|(_, m)| name == *m || name.starts_with(&format!("{m}-")))
        .max_by_key(|(_, m)| m.len())
        .map(|(model, _)| model)
}

/// Runs a Bluetooth scan for nearby Niimbot printers.
///
/// # Errors
///
/// If there is no Bluetooth adapter, it is off, BlueZ is unavailable, or this is not Linux.
pub fn scan() -> Result<Scan> {
    let devices = backend::discover()?;
    let total = devices.len();
    let printers: Vec<Found> = devices
        .into_iter()
        .filter_map(|dev| {
            let model = model_of(&dev.name)?;
            Some(Found {
                address: dev.address,
                name: dev.name,
                model,
                transport: dev.transport,
            })
        })
        .collect();
    Ok(Scan {
        others: total - printers.len(),
        printers,
    })
}

#[cfg(target_os = "linux")]
mod backend {
    //! Linux Bluetooth discovery through BlueZ.

    use std::time::Duration;

    use anyhow::Result;

    use crate::ble::{self, Device};

    /// How long discovery runs before collecting nearby devices.
    const SCAN_DURATION: Duration = Duration::from_secs(6);

    /// Runs a BlueZ discovery scan.
    ///
    /// # Errors
    ///
    /// If BlueZ is unavailable or no adapter is on.
    pub fn discover() -> Result<Vec<Device>> {
        ble::discover(SCAN_DURATION)
    }
}

#[cfg(not(target_os = "linux"))]
mod backend {
    //! Scanning uses BlueZ on Linux only.

    use anyhow::{Result, bail};

    /// Placeholder device entry for non-Linux builds.
    pub struct Device {
        /// Bluetooth address.
        pub address: String,
        /// Device name.
        pub name: String,
        /// Transport name.
        pub transport: &'static str,
    }

    /// Fails: scanning works on Linux only.
    ///
    /// # Errors
    ///
    /// Always.
    pub fn discover() -> Result<Vec<Device>> {
        bail!(
            "--scan works on Linux only: pair the printer in the system's Bluetooth settings instead"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printers_are_known_by_name() {
        assert_eq!(model_of("D110-H1234567"), Some("D110"));
        assert_eq!(model_of("d110_m-1234"), Some("D110-M"));
        assert_eq!(model_of("B21S C2B-12"), Some("B21S C2B"));
        assert_eq!(model_of("B1"), Some("B1"));
        assert_eq!(model_of("B18-123"), None);
        assert_eq!(model_of("Pixel 9"), None);
    }
}
