//! QR codes and barcodes, drawn with whole printer dots per module.

use anyhow::{Result, anyhow, bail};
use barcoders::sym::{
    code39::Code39, code93::Code93, code128::Code128, ean8::EAN8, ean13::EAN13, tf::TF,
};
use datamatrix::{DataMatrix, SymbolList};
use qrcode::{EcLevel, QrCode};

use crate::bitmap::Bitmap;
use crate::config::{Ecc, Symbology};

/// Blank modules around a QR code unless the block sets `quiet`.
pub const QR_QUIET: u32 = 2;
/// Blank modules on each side of a barcode unless the block sets `quiet`.
pub const BARCODE_QUIET: u32 = 10;
/// Blank modules around a Data Matrix code unless the block sets `quiet`.
pub const DATAMATRIX_QUIET: u32 = 1;

/// A drawn code and the dots per module it got.
pub struct Code {
    /// The code with its quiet zone.
    pub bitmap: Bitmap,
    /// Printer dots per module.
    pub module: u32,
}

/// Draws a QR code as large as fits, or at `side` dots.
///
/// # Arguments
///
/// * `data` - The text to encode.
/// * `ecc` - Error correction level.
/// * `quiet` - Blank modules on each side.
/// * `side` - Wanted side in dots, or None to fill the space.
/// * `w` - Available width in dots.
/// * `h` - Available height in dots.
///
/// # Errors
///
/// If the data is too long for a QR code or the code does not fit.
pub fn qr(data: &str, ecc: Ecc, quiet: u32, side: Option<u32>, w: u32, h: u32) -> Result<Code> {
    let level = match ecc {
        Ecc::Low => EcLevel::L,
        Ecc::Medium => EcLevel::M,
        Ecc::Quartile => EcLevel::Q,
        Ecc::High => EcLevel::H,
    };
    let code = QrCode::with_error_correction_level(data, level)
        .map_err(|e| anyhow!("QR code {data:?}: {e}"))?;
    let n = code.width() as u32;
    let total = n + 2 * quiet;
    let room = side.unwrap_or(w.min(h));
    let module = room / total;
    if module == 0 {
        bail!(
            "QR code {data:?} needs at least {total} dots per side and has {room}: \
             shorten the data, lower ecc or give it more room"
        );
    }
    let mut bm = Bitmap::new(total * module, total * module);
    for (i, color) in code.to_colors().iter().enumerate() {
        if *color == qrcode::Color::Dark {
            let (x, y) = (
                (i as u32 % n + quiet) * module,
                (i as u32 / n + quiet) * module,
            );
            bm.fill_rect(x as i64, y as i64, module as i64, module as i64, 255);
        }
    }
    Ok(Code { bitmap: bm, module })
}

/// Draws a Data Matrix code as large as fits, square or rectangular.
///
/// Every standard symbol size that holds the data is tried, and the one with the
/// most dots per module wins, the smaller symbol on a tie. A wide, short space gets
/// a rectangular symbol.
///
/// # Arguments
///
/// * `data` - The text to encode.
/// * `quiet` - Blank modules on each side.
/// * `side` - Wanted longest side in dots, or None to fill the space.
/// * `w` - Available width in dots.
/// * `h` - Available height in dots.
///
/// # Errors
///
/// If the data is too long for any symbol or the code does not fit.
pub fn datamatrix(data: &str, quiet: u32, side: Option<u32>, w: u32, h: u32) -> Result<Code> {
    let (room_w, room_h) = side.map_or((w, h), |s| (s, s));
    let mut best: Option<(u32, usize, DataMatrix)> = None;
    for size in SymbolList::default().iter() {
        let Ok(code) = DataMatrix::encode_str(data, SymbolList::with_whitelist([size])) else {
            continue;
        };
        let bm = code.bitmap();
        let (cols, rows) = (
            bm.width() as u32 + 2 * quiet,
            bm.height() as u32 + 2 * quiet,
        );
        let module = (room_w / cols).min(room_h / rows);
        let modules = bm.width() * bm.height();
        let better = match &best {
            None => true,
            Some((m, n, _)) => module > *m || (module == *m && modules < *n),
        };
        if better {
            best = Some((module, modules, code));
        }
    }
    let (module, _, code) =
        best.ok_or_else(|| anyhow!("Data Matrix {data:?}: too long for any symbol size"))?;
    let bm = code.bitmap();
    let (cols, rows) = (
        bm.width() as u32 + 2 * quiet,
        bm.height() as u32 + 2 * quiet,
    );
    if module == 0 {
        bail!(
            "Data Matrix {data:?} needs at least {cols} x {rows} dots and has {room_w} x {room_h}: \
             shorten the data or give it more room"
        );
    }
    let mut out = Bitmap::new(cols * module, rows * module);
    for (x, y) in bm.pixels() {
        let (x, y) = ((x as u32 + quiet) * module, (y as u32 + quiet) * module);
        out.fill_rect(x as i64, y as i64, module as i64, module as i64, 255);
    }
    Ok(Code {
        bitmap: out,
        module,
    })
}

/// Draws a barcode as wide as fits, with bars `height` dots tall or as tall as fits.
///
/// # Arguments
///
/// * `data` - The text to encode.
/// * `symbology` - Barcode type.
/// * `quiet` - Blank modules on each side.
/// * `height` - Wanted bar height in dots, or None to fill the space.
/// * `w` - Available width in dots.
/// * `h` - Available height in dots.
///
/// # Errors
///
/// If the data is not valid for the symbology or the barcode does not fit.
pub fn barcode(
    data: &str,
    symbology: Symbology,
    quiet: u32,
    height: Option<u32>,
    w: u32,
    h: u32,
) -> Result<Code> {
    let modules = encode(data, symbology).map_err(|e| {
        anyhow!(
            "barcode {data:?} is not valid {} ({e}), which takes {}",
            symbology.name(),
            symbology.accepts()
        )
    })?;
    let total = modules.len() as u32 + 2 * quiet;
    let module = w / total;
    if module == 0 {
        bail!(
            "barcode {data:?} needs at least {total} dots of width and has {w}: \
             shorten the data, use code128 for digits, or give it more room"
        );
    }
    let bar_h = height.unwrap_or(h);
    if bar_h == 0 {
        bail!("barcode {data:?} has no height left");
    }
    let mut bm = Bitmap::new(total * module, bar_h);
    for (i, &m) in modules.iter().enumerate() {
        if m == 1 {
            let x = (i as u32 + quiet) * module;
            bm.fill_rect(x as i64, 0, module as i64, bar_h as i64, 255);
        }
    }
    Ok(Code { bitmap: bm, module })
}

/// Encodes data as a list of modules, 1 for a bar and 0 for a space.
///
/// # Arguments
///
/// * `data` - The text to encode.
/// * `symbology` - Barcode type.
///
/// # Errors
///
/// If the data is not valid for the symbology.
fn encode(data: &str, symbology: Symbology) -> Result<Vec<u8>> {
    let modules = match symbology {
        Symbology::Code128 => Code128::new(code128_sets(data)?)?.encode(),
        Symbology::Code39 => Code39::new(data)?.encode(),
        Symbology::Code93 => Code93::new(data)?.encode(),
        Symbology::Ean13 => EAN13::new(data)?.encode(),
        Symbology::Ean8 => EAN8::new(data)?.encode(),
        Symbology::Upca => {
            if !matches!(data.len(), 11 | 12) {
                bail!("UPC-A takes 11 digits, or 12 with the check digit");
            }
            EAN13::new(format!("0{data}"))?.encode()
        }
        Symbology::Itf => TF::interleaved(data)?.encode(),
        Symbology::Codabar => codabar(data)?,
    };
    Ok(modules)
}

/// Codabar characters and their 7 elements, bar first, a set bit for a wide one.
const CODABAR: [(char, u8); 20] = [
    ('0', 0b0000011),
    ('1', 0b0000110),
    ('2', 0b0001001),
    ('3', 0b1100000),
    ('4', 0b0010010),
    ('5', 0b1000010),
    ('6', 0b0100001),
    ('7', 0b0100100),
    ('8', 0b0110000),
    ('9', 0b1001000),
    ('-', 0b0001100),
    ('$', 0b0011000),
    (':', 0b1000101),
    ('/', 0b1010001),
    ('.', 0b1010100),
    ('+', 0b0010101),
    ('A', 0b0011010),
    ('B', 0b0101001),
    ('C', 0b0001011),
    ('D', 0b0001110),
];

/// Encodes Codabar with wide elements 2 modules and a narrow space between characters.
///
/// barcoders swaps the B and C patterns and draws + wrong, so this is done here.
///
/// # Arguments
///
/// * `data` - The text, starting and ending with a letter from A to D.
///
/// # Errors
///
/// If the start or stop letter is missing or a character is not in Codabar.
fn codabar(data: &str) -> Result<Vec<u8>> {
    let chars: Vec<char> = data.chars().collect();
    let is_guard = |c: &char| ('A'..='D').contains(c);
    if chars.len() < 3 || !is_guard(&chars[0]) || !is_guard(&chars[chars.len() - 1]) {
        bail!("needs a start and stop letter from A to D around the data");
    }
    let mut modules = Vec::new();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && i < chars.len() - 1 && is_guard(c) {
            bail!("{c:?} is only allowed at the start and end");
        }
        let (_, pattern) = CODABAR
            .iter()
            .find(|(k, _)| k == c)
            .ok_or_else(|| anyhow!("{c:?} is not a Codabar character"))?;
        if i > 0 {
            modules.push(0);
        }
        for e in 0..7 {
            let wide = pattern >> (6 - e) & 1 == 1;
            let ink = u8::from(e % 2 == 0);
            modules.extend(std::iter::repeat_n(ink, if wide { 2 } else { 1 }));
        }
    }
    Ok(modules)
}

/// Adds Code 128 character set switches: set C for runs of digits, B for the rest.
///
/// Data that already starts with a set character (À, Ɓ or Ć) is kept as written.
///
/// # Arguments
///
/// * `data` - The text to encode.
///
/// # Errors
///
/// If the data is empty or has characters outside printable ASCII.
fn code128_sets(data: &str) -> Result<String> {
    if data.starts_with(['À', 'Ɓ', 'Ć']) {
        return Ok(data.to_string());
    }
    if data.is_empty() {
        bail!("no data");
    }
    if let Some(c) = data.chars().find(|c| !(' '..='~').contains(c)) {
        bail!("{c:?} is not printable ASCII");
    }
    let chars: Vec<char> = data.chars().collect();
    let mut out = String::new();
    let mut set = None;
    let mut i = 0;
    while i < chars.len() {
        let run = chars[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let edge = i == 0 || i + run == chars.len();
        // Set C pays off for 4 digits at either end, 6 in the middle.
        if run >= 6 || (edge && run >= 4) {
            let even = run - run % 2;
            if set != Some('Ć') {
                out.push('Ć');
                set = Some('Ć');
            }
            out.extend(&chars[i..i + even]);
            i += even;
        } else {
            if set != Some('Ɓ') {
                out.push('Ɓ');
                set = Some('Ɓ');
            }
            out.push(chars[i]);
            i += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code128_switches_to_set_c_for_digit_runs() {
        assert_eq!(code128_sets("AB-12").unwrap(), "ƁAB-12");
        assert_eq!(code128_sets("123456").unwrap(), "Ć123456");
        assert_eq!(code128_sets("12345").unwrap(), "Ć1234Ɓ5");
        assert_eq!(code128_sets("A1234567B").unwrap(), "ƁAĆ123456Ɓ7B");
        assert_eq!(code128_sets("ƁKEEP").unwrap(), "ƁKEEP");
        assert!(code128_sets("Ação").is_err());
        for data in ["AB-12", "123456", "12345", "A1234567B", "x"] {
            assert!(encode(data, Symbology::Code128).is_ok(), "{data}");
        }
    }

    #[test]
    fn qr_fills_the_space_with_whole_modules() {
        // Version 1 is 21 modules, 25 with the quiet zone: 3 dots each in 80.
        let code = qr("HELLO", Ecc::Medium, QR_QUIET, None, 200, 80).unwrap();
        assert_eq!(
            (code.module, code.bitmap.width, code.bitmap.height),
            (3, 75, 75)
        );
        assert!(qr("HELLO", Ecc::Medium, QR_QUIET, None, 20, 20).is_err());
    }

    #[test]
    fn barcode_fits_the_width() {
        let code = barcode("12345670", Symbology::Ean8, 0, None, 200, 40).unwrap();
        // EAN-8 is 67 modules: 2 dots each in 200.
        assert_eq!(
            (code.module, code.bitmap.width, code.bitmap.height),
            (2, 134, 40)
        );
        assert!(barcode("123", Symbology::Ean13, 0, None, 200, 40).is_err());
    }

    #[test]
    fn codabar_uses_the_standard_patterns() {
        let modules = codabar("B1A").unwrap();
        // B is narrow bar, wide space, bar, wide space, bar, space, wide bar.
        assert_eq!(&modules[..10], &[1, 0, 0, 1, 0, 0, 1, 0, 1, 1]);
        // Three wide elements in A and B, two in 1, and two gaps.
        assert_eq!(modules.len(), 10 + 1 + 9 + 1 + 10);
        assert!(codabar("123").is_err());
        assert!(codabar("A1B2C").is_err());
    }

    #[test]
    fn datamatrix_picks_the_shape_that_fits() {
        // In a wide, short space a rectangle gets bigger modules than a square.
        let wide = datamatrix("PB-0001", 1, None, 300, 40).unwrap();
        assert!(wide.bitmap.width > wide.bitmap.height);
        let square = datamatrix("PB-0001", 1, None, 80, 80).unwrap();
        assert_eq!(square.bitmap.width, square.bitmap.height);
        assert!(datamatrix("PB-0001", 1, None, 8, 8).is_err());
    }

    #[test]
    fn upca_is_ean13_with_a_leading_zero() {
        assert_eq!(
            encode("03600029145", Symbology::Upca).unwrap(),
            encode("003600029145", Symbology::Ean13).unwrap()
        );
    }
}
