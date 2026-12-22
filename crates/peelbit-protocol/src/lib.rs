//! Shared thermal label printer interface, media types and raster bitmap.
//!
//! Printer protocol crates (such as `peelbit-niimbot`) implement these traits
//! without depending on the label renderer or CLI.

pub mod bitmap;

use std::io::{Read, Write};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

pub use bitmap::Bitmap;

/// A two-way byte stream to a printer, with reads that time out.
pub trait Link: Read + Write {}

impl<T: Read + Write> Link for T {}

/// The kind of label roll, which tells the printer how to find where each label starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Paper {
    /// Labels separated by gaps.
    #[default]
    Gaps,
    /// Clear labels separated by gaps.
    Transparent,
    /// NiimBlue's type 2, "Black", whose meaning it does not know.
    Black,
    /// Labels separated by gaps, with black marks as well.
    BlackMarkGap,
    /// A continuous roll, cut by hand.
    Continuous,
    /// Heat shrink tube.
    HeatShrinkTube,
}

impl Paper {
    /// The name used in configs, as in `paper = "transparent"`.
    pub fn name(self) -> &'static str {
        match self {
            Paper::Gaps => "gaps",
            Paper::Transparent => "transparent",
            Paper::Black => "black",
            Paper::BlackMarkGap => "black-mark-gap",
            Paper::Continuous => "continuous",
            Paper::HeatShrinkTube => "heat-shrink-tube",
        }
    }
}

/// How a printer's head meets the label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Feed {
    /// The head spans the label's short side: wide labels turn a quarter clockwise.
    Left,
    /// The head spans the roll's width: labels print as drawn, top first.
    Top,
}

impl Feed {
    /// The name used in configs, as in `feed = "top"`.
    pub fn name(self) -> &'static str {
        match self {
            Feed::Left => "left",
            Feed::Top => "top",
        }
    }
}

/// What a printer reports about itself.
#[derive(Debug, Default)]
pub struct PrinterInfo {
    /// Model number.
    pub model: Option<u32>,
    /// Battery level (0 to 4 bars, or 0 to 100 percent depending on model).
    pub battery: Option<u32>,
    /// Firmware version.
    pub firmware: Option<f64>,
    /// Hardware version.
    pub hardware: Option<f64>,
    /// Serial number.
    pub serial: Option<String>,
}

/// The label roll in the printer, as reported by its RFID tag or media sensor.
#[derive(Debug, PartialEq)]
pub struct Roll {
    /// The printer's code for the kind of roll.
    pub code: u8,
    /// The kind of roll, or None for a code peelbit does not know.
    pub paper: Option<Paper>,
    /// Labels on a full roll.
    pub total: u16,
    /// Labels printed from it so far.
    pub used: u16,
    /// The roll's barcode.
    pub barcode: String,
    /// The tag's serial number.
    pub serial: String,
}

/// A printer discovered during a Bluetooth or network scan.
#[derive(Debug, Serialize)]
pub struct FoundPrinter {
    /// Its address, as in `AA:BB:CC:DD:EE:FF`.
    pub address: String,
    /// The name it advertised.
    pub name: String,
    /// The model its name starts with.
    pub model: &'static str,
    /// Transport: `ble`, `classic`, or `bluetooth`.
    pub transport: &'static str,
}

/// What a printer scan found.
#[derive(Debug, Serialize)]
pub struct ScanResult {
    /// Recognized printers, by name.
    pub printers: Vec<FoundPrinter>,
    /// How many other devices answered.
    pub others: usize,
}

/// A print job that failed partway or before finishing.
#[derive(Debug)]
pub struct Stopped {
    /// Labels the printer reported done before the failure.
    pub printed: usize,
    /// What went wrong.
    pub error: anyhow::Error,
}

/// Hardware capabilities of a known printer model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// Model name as sold.
    pub name: &'static str,
    /// How the head meets the label.
    pub feed: Feed,
    /// Print resolution in dots per inch.
    pub dpi: u32,
    /// Highest print darkness supported.
    pub max_density: u8,
    /// Default print darkness.
    pub default_density: u8,
    /// Kinds of label roll accepted.
    pub paper: &'static [Paper],
}

/// Common interface implemented by printer protocol drivers.
pub trait PrinterDriver {
    /// Queries identifying information and battery state from the printer.
    ///
    /// # Errors
    ///
    /// If the link fails or the printer does not answer.
    fn info(&mut self) -> Result<PrinterInfo>;

    /// Reads the loaded roll's tag or media info, if supported.
    ///
    /// # Errors
    ///
    /// If the link fails or the reply is malformed.
    fn roll(&mut self) -> Result<Option<Roll>>;

    /// Returns the model's hardware capabilities, or `None` for an unknown model.
    ///
    /// # Errors
    ///
    /// If identifying the printer fails.
    fn capabilities(&mut self) -> Result<Option<Capabilities>>;

    /// Prints pages already oriented to the print head, once each.
    ///
    /// # Arguments
    ///
    /// * `paper` - The kind of label roll loaded.
    /// * `pages` - Pages oriented to the print head (one bitmap row per printed row).
    /// * `density` - Print darkness, within the model's range.
    /// * `progress` - Called with the 1-based page number before each page is sent.
    ///
    /// # Errors
    ///
    /// If the printer rejects a step, reports an error, or stops answering.
    fn print_pages(
        &mut self,
        paper: Paper,
        pages: &[Bitmap],
        density: u8,
        progress: &mut dyn FnMut(usize),
    ) -> std::result::Result<(), Stopped>;
}

/// Turns a label so its rows run across the print head, and centers it there.
///
/// A turned label goes a quarter clockwise, so its left edge prints first and
/// its height runs across the head. Otherwise it prints as drawn, top first. A
/// label wider than the head, such as a 14 mm label on a 12 mm head, prints its
/// middle, and its edges must be blank. Pages are a whole number of bytes wide.
///
/// # Arguments
///
/// * `label` - The label as laid out.
/// * `head` - Print head width in dots.
/// * `turn` - Whether the label's height, not its width, runs across the head.
///
/// # Errors
///
/// If the label has ink where the head cannot print.
pub fn to_head(label: &Bitmap, head: u32, turn: bool) -> Result<Bitmap> {
    let (across, rows) = match turn {
        true => (label.height, label.width),
        false => (label.width, label.height),
    };
    // The dot `a` dots across the head on printed row `r`.
    let dot = |a: u32, r: u32| match turn {
        true => label.get(r, label.height - 1 - a),
        false => label.get(a, r),
    };
    let used = across.min(head);
    let skip = (across - used) / 2;
    let outside = (0..rows).any(|r| {
        (0..skip)
            .chain(skip + used..across)
            .any(|a| dot(a, r) >= 128)
    });
    if outside {
        bail!(
            "the label is {} x {} dots and the print head prints the middle {head} \
             across it: keep the edges blank with a larger margin_mm",
            label.width,
            label.height
        );
    }
    let width = head.next_multiple_of(8);
    let pad = (width - used) / 2;
    let mut page = Bitmap::new(width, rows);
    for r in 0..rows {
        for a in 0..used {
            page.data[(r * width + pad + a) as usize] = dot(skip + a, r);
        }
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_labels_turn_clockwise() {
        let mut label = Bitmap::new(10, 2);
        label.fill_rect(0, 0, 1, 1, 255);
        let page = to_head(&label, 4, true).unwrap();
        assert_eq!((page.width, page.height), (8, 10));
        assert_eq!(page.get(3, 0), 0);
        assert_eq!(page.get(4, 0), 255);
        let mut full = Bitmap::new(16, 16);
        full.fill_rect(0, 0, 16, 16, 255);
        assert!(to_head(&full, 4, true).is_err());
    }

    #[test]
    fn labels_wider_than_the_head_print_their_middle() {
        let mut label = Bitmap::new(10, 6);
        label.fill_rect(0, 1, 1, 1, 255);
        let page = to_head(&label, 4, true).unwrap();
        assert_eq!((page.width, page.height), (8, 10));
        assert_eq!(page.get(5, 0), 255);
        assert_eq!(page.data.iter().filter(|&&v| v >= 128).count(), 1);
        label.fill_rect(0, 0, 1, 1, 255);
        assert!(to_head(&label, 4, true).is_err());
    }

    #[test]
    fn top_fed_labels_print_as_drawn() {
        let mut label = Bitmap::new(6, 2);
        label.fill_rect(0, 0, 1, 1, 255);
        let page = to_head(&label, 6, false).unwrap();
        assert_eq!((page.width, page.height), (8, 2));
        assert_eq!(page.get(1, 0), 255);
        assert!(to_head(&label, 4, false).is_err());
    }
}
