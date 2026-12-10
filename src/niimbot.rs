//! The Niimbot printer protocol, as documented by the NiimBlue project at
//! printers.niim.blue, for the D110 and printers that print the same way.

use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};

use crate::bitmap::Bitmap;
use crate::link::Link;

/// How long a request waits for its response.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a page may take to print.
const PAGE_TIMEOUT: Duration = Duration::from_secs(60);
/// Label type for labels separated by gaps.
const GAP_LABELS: u8 = 1;
/// Command the printer sends when it rejects a request.
const ERROR: u8 = 0xdb;
/// Command the printer sends for a request it does not know.
const UNKNOWN: u8 = 0x00;

/// One protocol packet: a command byte and its data.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    /// Command code.
    pub cmd: u8,
    /// Data, at most 255 bytes.
    pub data: Vec<u8>,
}

impl Packet {
    /// Frames the packet: `55 55 cmd len data.. checksum aa aa`.
    pub fn encode(&self) -> Vec<u8> {
        let len = self.data.len() as u8;
        let mut out = vec![0x55, 0x55, self.cmd, len];
        out.extend(&self.data);
        out.push(self.data.iter().fold(self.cmd ^ len, |acc, b| acc ^ b));
        out.extend([0xaa, 0xaa]);
        out
    }

    /// Takes the first whole packet out of a buffer, skipping noise before it.
    ///
    /// Returns None while the buffer holds no whole packet. A packet with a bad
    /// checksum or trailer is dropped and the search goes on after its header.
    ///
    /// # Arguments
    ///
    /// * `buf` - Bytes received so far. Consumed bytes are removed.
    pub fn take(buf: &mut Vec<u8>) -> Option<Packet> {
        loop {
            let start = buf.windows(2).position(|w| w == [0x55, 0x55])?;
            buf.drain(..start);
            if buf.len() < 4 {
                return None;
            }
            let len = buf[3] as usize;
            let total = 4 + len + 3;
            if buf.len() < total {
                return None;
            }
            let packet = Packet {
                cmd: buf[2],
                data: buf[4..4 + len].to_vec(),
            };
            let valid = packet.encode() == buf[..total];
            if valid {
                buf.drain(..total);
                return Some(packet);
            }
            buf.drain(..2);
        }
    }
}

/// What the printer reports about itself.
#[derive(Debug, Default)]
pub struct Info {
    /// Model number.
    pub model: Option<u32>,
    /// Battery level, 0 to 4 for empty to full.
    pub battery: Option<u32>,
    /// Firmware version.
    pub firmware: Option<f64>,
    /// Hardware version.
    pub hardware: Option<f64>,
    /// Serial number.
    pub serial: Option<String>,
}

/// A connected printer.
pub struct Printer {
    /// The byte link.
    link: Box<dyn Link>,
    /// Bytes received and not yet parsed.
    buf: Vec<u8>,
}

impl Printer {
    /// Wraps a link and announces the client to the printer.
    ///
    /// # Arguments
    ///
    /// * `link` - An open link to the printer.
    ///
    /// # Errors
    ///
    /// If the link fails.
    pub fn connect(link: Box<dyn Link>) -> Result<Printer> {
        let mut printer = Printer {
            link,
            buf: Vec::new(),
        };
        // The connect request is the only one with a leading 03 byte. Older
        // printers do not answer it, so a missing reply is fine.
        let mut hello = vec![0x03];
        hello.extend(
            Packet {
                cmd: 0xc1,
                data: vec![1],
            }
            .encode(),
        );
        printer.link.write_all(&hello)?;
        let _ = printer.wait_for(0xc2, Duration::from_millis(500));
        Ok(printer)
    }

    /// Sends a packet without waiting for a reply.
    ///
    /// # Arguments
    ///
    /// * `cmd` - Command code.
    /// * `data` - Command data.
    ///
    /// # Errors
    ///
    /// If the link fails.
    fn send(&mut self, cmd: u8, data: &[u8]) -> Result<()> {
        let packet = Packet {
            cmd,
            data: data.to_vec(),
        };
        self.link.write_all(&packet.encode())?;
        Ok(())
    }

    /// Reads packets until one with the given command arrives.
    ///
    /// # Arguments
    ///
    /// * `cmd` - Command code of the wanted reply.
    /// * `timeout` - How long to wait.
    ///
    /// # Errors
    ///
    /// If the printer reports an error, does not know the request, the link
    /// fails, or the time runs out.
    fn wait_for(&mut self, cmd: u8, timeout: Duration) -> Result<Packet> {
        let deadline = Instant::now() + timeout;
        let mut chunk = [0u8; 256];
        loop {
            while let Some(packet) = Packet::take(&mut self.buf) {
                match packet.cmd {
                    c if c == cmd => return Ok(packet),
                    ERROR => bail!("the printer reported error {:02x?}", packet.data),
                    UNKNOWN => bail!("the printer does not support this request"),
                    _ => {}
                }
            }
            if Instant::now() > deadline {
                bail!("no reply from the printer (waited for {cmd:#04x})");
            }
            match self.link.read(&mut chunk) {
                Ok(n) => self.buf.extend(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Sends a request and returns the data of its reply.
    ///
    /// # Arguments
    ///
    /// * `cmd` - Request command code.
    /// * `data` - Request data.
    /// * `reply` - Command code of the reply.
    ///
    /// # Errors
    ///
    /// As for [`Printer::wait_for`].
    fn request(&mut self, cmd: u8, data: &[u8], reply: u8) -> Result<Vec<u8>> {
        self.send(cmd, data)?;
        Ok(self.wait_for(reply, RESPONSE_TIMEOUT)?.data)
    }

    /// Sends a request whose reply is a single success byte.
    ///
    /// # Arguments
    ///
    /// * `what` - Name of the step, for the error message.
    /// * `cmd` - Request command code.
    /// * `data` - Request data.
    /// * `reply` - Command code of the reply.
    ///
    /// # Errors
    ///
    /// If the printer answers with failure, or as for [`Printer::wait_for`].
    fn step(&mut self, what: &str, cmd: u8, data: &[u8], reply: u8) -> Result<()> {
        let answer = self.request(cmd, data, reply)?;
        if answer.first() != Some(&1) {
            bail!("the printer refused {what}");
        }
        Ok(())
    }

    /// Asks the printer for its model, battery, versions and serial number.
    ///
    /// # Errors
    ///
    /// If the link fails or the printer does not answer at all.
    pub fn info(&mut self) -> Result<Info> {
        let mut info = Info::default();
        let number = |data: &[u8]| data.iter().fold(0u32, |acc, b| acc << 8 | *b as u32);
        // Each answer comes back as 0x40 plus the key.
        let model = self.request(0x40, &[0x08], 0x48)?;
        info.model = Some(number(&model));
        if let Ok(data) = self.request(0x40, &[0x0a], 0x4a) {
            info.battery = Some(number(&data));
        }
        if let Ok(data) = self.request(0x40, &[0x09], 0x49) {
            info.firmware = Some(number(&data) as f64 / 100.0);
        }
        if let Ok(data) = self.request(0x40, &[0x0c], 0x4c) {
            info.hardware = Some(number(&data) as f64 / 100.0);
        }
        if let Ok(data) = self.request(0x40, &[0x0b], 0x4b) {
            info.serial = Some(data.iter().map(|b| format!("{b:02x}")).collect());
        }
        Ok(info)
    }

    /// Prints pages, once each.
    ///
    /// # Arguments
    ///
    /// * `pages` - Pages already turned to the print head: one row per bitmap row,
    ///   the head's width wide.
    /// * `density` - Darkness, 1 to 3 on a D110.
    /// * `progress` - Called with the page number before each page is sent.
    ///
    /// # Errors
    ///
    /// If the printer refuses a step, reports an error, or stops answering.
    pub fn print(
        &mut self,
        pages: &[Bitmap],
        density: u8,
        mut progress: impl FnMut(usize),
    ) -> Result<()> {
        self.step("the density", 0x21, &[density], 0x31)?;
        self.step("the label type", 0x23, &[GAP_LABELS], 0x33)?;
        self.step("to start", 0x01, &[1], 0x02)?;
        for (i, page) in pages.iter().enumerate() {
            progress(i + 1);
            self.step("to clear", 0x20, &[1], 0x30)?;
            self.step("the page", 0x03, &[1], 0x04)?;
            let rows = page.height as u16;
            let cols = page.width as u16;
            let mut size = rows.to_be_bytes().to_vec();
            size.extend(cols.to_be_bytes());
            self.step("the page size", 0x13, &size, 0x14)?;
            self.step("the copies", 0x15, &1u16.to_be_bytes(), 0x16)?;
            for (row, data) in rows_of(page) {
                self.send_row(row, &data)?;
            }
            self.step("to end the page", 0xe3, &[1], 0xe4)?;
            self.wait_printed(i + 1)?;
        }
        let deadline = Instant::now() + PAGE_TIMEOUT;
        while self.request(0xf3, &[1], 0xf4)?.first() != Some(&1) {
            if Instant::now() > deadline {
                bail!("the printer did not finish");
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(())
    }

    /// Sends one row: an empty-row packet for a blank row, else the row's bits.
    ///
    /// # Arguments
    ///
    /// * `row` - Row number.
    /// * `data` - The row's bits, first dot in the high bit of the first byte.
    ///
    /// # Errors
    ///
    /// If the link fails.
    fn send_row(&mut self, row: u16, data: &[u8]) -> Result<()> {
        let [hi, lo] = row.to_be_bytes();
        if data.iter().all(|&b| b == 0) {
            return self.send(0x84, &[hi, lo, 1]);
        }
        // The three count bytes may be zero, which printers accept.
        let mut payload = vec![hi, lo, 0, 0, 0, 1];
        payload.extend(data);
        self.send(0x85, &payload)
    }

    /// Polls the print status until the given page is done.
    ///
    /// # Arguments
    ///
    /// * `page` - Number of the page sent last, counting from 1.
    ///
    /// # Errors
    ///
    /// If the status reports an error or the page takes too long.
    fn wait_printed(&mut self, page: usize) -> Result<()> {
        let deadline = Instant::now() + PAGE_TIMEOUT;
        loop {
            let status = self.request(0xa3, &[1], 0xb3)?;
            if status.len() >= 10 && status[9] != 0 {
                bail!("the printer reported error {:#04x}", status[9]);
            }
            let done = status
                .get(..2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
                .ok_or_else(|| anyhow!("short status from the printer"))?;
            if done >= page {
                return Ok(());
            }
            if Instant::now() > deadline {
                bail!("page {page} did not finish printing");
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Splits a page into rows of packed bits, first dot in the high bit.
///
/// # Arguments
///
/// * `page` - The page, one bitmap row per printed row.
fn rows_of(page: &Bitmap) -> impl Iterator<Item = (u16, Vec<u8>)> + '_ {
    (0..page.height).map(move |y| {
        let mut bytes = vec![0u8; page.width.div_ceil(8) as usize];
        for x in 0..page.width {
            if page.get(x, y) >= 128 {
                bytes[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        (y as u16, bytes)
    })
}

/// Turns a label so its rows run across the print head, and centers it there.
///
/// A label wider than the head is turned a quarter clockwise, so its left edge
/// prints first.
///
/// # Arguments
///
/// * `label` - The label as laid out.
/// * `head` - Print head width in dots.
///
/// # Errors
///
/// If the label is wider than the head both ways.
pub fn to_head(label: &Bitmap, head: u32) -> Result<Bitmap> {
    let turn = label.width > head;
    let across = if turn { label.height } else { label.width };
    if across > head {
        bail!(
            "the label is {} x {} dots and the print head is {head}",
            label.width,
            label.height
        );
    }
    let rows = if turn { label.width } else { label.height };
    let pad = (head - across) / 2;
    let mut page = Bitmap::new(head, rows);
    for y in 0..rows {
        for x in 0..across {
            let v = if turn {
                label.get(y, label.height - 1 - x)
            } else {
                label.get(x, y)
            };
            page.data[(y * head + pad + x) as usize] = v;
        }
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_round_trip() {
        let p = Packet {
            cmd: 0x21,
            data: vec![3],
        };
        assert_eq!(p.encode(), [0x55, 0x55, 0x21, 0x01, 0x03, 0x23, 0xaa, 0xaa]);
        // Noise before, a second packet split across reads.
        let mut buf = vec![0x00, 0xaa];
        buf.extend(p.encode());
        buf.extend(&[0x55, 0x55, 0x31, 0x01]);
        assert_eq!(Packet::take(&mut buf), Some(p));
        assert_eq!(Packet::take(&mut buf), None);
        buf.extend(&[0x01, 0x31, 0xaa, 0xaa]);
        assert_eq!(
            Packet::take(&mut buf),
            Some(Packet {
                cmd: 0x31,
                data: vec![1]
            })
        );
        assert!(buf.is_empty());
    }

    #[test]
    fn bad_packets_are_skipped() {
        let mut buf = vec![0x55, 0x55, 0x31, 0x01, 0x01, 0x00, 0xaa, 0xaa];
        buf.extend(
            Packet {
                cmd: 0x02,
                data: vec![1],
            }
            .encode(),
        );
        assert_eq!(Packet::take(&mut buf).map(|p| p.cmd), Some(0x02));
    }

    #[test]
    fn rows_pack_the_first_dot_high() {
        let mut page = Bitmap::new(16, 1);
        page.fill_rect(0, 0, 1, 1, 255);
        page.fill_rect(9, 0, 1, 1, 255);
        let rows: Vec<_> = rows_of(&page).collect();
        assert_eq!(rows, vec![(0, vec![0x80, 0x40])]);
    }

    #[test]
    fn wide_labels_turn_clockwise() {
        // A 6 x 2 label with its top left dot inked, on a 4 dot head.
        let mut label = Bitmap::new(6, 2);
        label.fill_rect(0, 0, 1, 1, 255);
        let page = to_head(&label, 4).unwrap();
        assert_eq!((page.width, page.height), (4, 6));
        // The left column prints first, read from the bottom up, centered.
        assert_eq!(page.get(1, 0), 0);
        assert_eq!(page.get(2, 0), 255);
        assert!(to_head(&Bitmap::new(8, 8), 4).is_err());
    }
}
