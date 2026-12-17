//! The Niimbot printer protocol, as documented by the NiimBlue project at
//! printers.niim.blue, for the D110 and B1 and printers that print like them.

use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};

use crate::bitmap::Bitmap;
use crate::config::Paper;
use crate::link::Link;

/// How long a request waits for its response.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);
/// How long page-end waits for its reply while the printer finishes buffered rows.
const PAGE_END_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the printer may take to read the roll's tag.
const TAG_TIMEOUT: Duration = Duration::from_millis(5500);
/// How long a page may take to print.
const PAGE_TIMEOUT: Duration = Duration::from_secs(60);
/// Command the printer sends when it rejects a request.
const ERROR: u8 = 0xdb;
/// Command the printer sends for a request it does not know.
const UNKNOWN: u8 = 0x00;

/// How a printer family runs a print job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// The job start has no page count, and each page sets its copies and is
    /// printed before the next is sent.
    D110,
    /// The job start carries the page count, the copies go with the page size,
    /// and the printer reports when every page is done.
    B1,
    /// Protocol v4 sequence used by newer D110-M firmware and Pro models: a
    /// 9-byte job start, 13-byte page size without page-start, and a single
    /// status poll after all pages.
    D110mV4,
}

/// How a printer's head meets the label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    /// The head spans the label's short side: wide labels turn a quarter clockwise.
    Left,
    /// The head spans the label's width: labels print as drawn, top first.
    Top,
}

/// A printer model, from the NiimBlue model table.
#[derive(Debug)]
pub struct Model {
    /// Name as sold.
    pub name: &'static str,
    /// Model numbers it reports.
    pub ids: &'static [u32],
    /// How it prints, or None when it needs a sequence peelbit does not have yet.
    pub task: Option<Task>,
    /// How the head meets the label.
    pub feed: Feed,
    /// Print resolution in dots per inch.
    pub dpi: u32,
    /// Highest density it takes.
    pub max_density: u8,
    /// Density it uses by default.
    pub density: u8,
    /// Kinds of label roll it takes.
    pub paper: &'static [Paper],
}

/// Known models. Those without a task print in ways peelbit does not support yet.
#[rustfmt::skip]
pub const MODELS: &[Model] = &[
    Model { name: "D110", ids: &[2304, 2305], task: Some(Task::D110), feed: Feed::Left, dpi: 203, max_density: 3, density: 2, paper: &[P::Gaps, P::Transparent] },
    Model { name: "B21S", ids: &[777], task: Some(Task::D110), feed: Feed::Top, dpi: 203, max_density: 5, density: 3, paper: &[P::Gaps, P::Black, P::Continuous, P::Transparent] },
    Model { name: "B21S C2B", ids: &[776], task: Some(Task::D110), feed: Feed::Top, dpi: 203, max_density: 5, density: 3, paper: &[P::Gaps, P::Black, P::Transparent] },
    Model { name: "B1", ids: &[4096], task: Some(Task::B1), feed: Feed::Top, dpi: 203, max_density: 5, density: 3, paper: &[P::Gaps, P::Black, P::Transparent] },
    Model { name: "B21 C2B", ids: &[771, 775], task: Some(Task::B1), feed: Feed::Top, dpi: 203, max_density: 5, density: 3, paper: &[P::Gaps, P::Continuous, P::Transparent, P::Black] },
    Model { name: "M2-H", ids: &[4608], task: Some(Task::B1), feed: Feed::Top, dpi: 300, max_density: 5, density: 3, paper: &[P::Gaps, P::Transparent, P::Black, P::BlackMarkGap] },
    Model { name: "N1", ids: &[3586], task: Some(Task::B1), feed: Feed::Left, dpi: 203, max_density: 3, density: 2, paper: &[P::Gaps, P::HeatShrinkTube, P::Transparent, P::BlackMarkGap, P::Continuous] },
    Model { name: "D101", ids: &[2560], task: Some(Task::B1), feed: Feed::Left, dpi: 203, max_density: 3, density: 2, paper: &[P::Gaps, P::Transparent] },
    Model { name: "D11", ids: &[512], task: None, feed: Feed::Left, dpi: 203, max_density: 3, density: 2, paper: &[P::Gaps, P::Transparent] },
    Model { name: "D11S", ids: &[514], task: None, feed: Feed::Left, dpi: 203, max_density: 3, density: 2, paper: &[P::Gaps, P::Transparent] },
    Model { name: "D11-H", ids: &[528], task: Some(Task::D110mV4), feed: Feed::Left, dpi: 300, max_density: 5, density: 3, paper: &[P::Gaps, P::Transparent] },
    Model { name: "D110-M", ids: &[2320], task: Some(Task::B1), feed: Feed::Left, dpi: 203, max_density: 5, density: 3, paper: &[P::Gaps, P::Transparent] },
    Model { name: "B21", ids: &[768], task: None, feed: Feed::Top, dpi: 203, max_density: 5, density: 3, paper: &[P::Gaps, P::Black, P::Continuous, P::Transparent] },
    Model { name: "B21 L2B", ids: &[769], task: None, feed: Feed::Top, dpi: 203, max_density: 5, density: 3, paper: &[P::Gaps, P::Black, P::Transparent] },
    Model { name: "B21 Pro", ids: &[785], task: Some(Task::D110mV4), feed: Feed::Top, dpi: 300, max_density: 5, density: 3, paper: &[P::Gaps, P::Black, P::Continuous, P::Transparent] },
    Model { name: "B1 Pro", ids: &[4097], task: Some(Task::D110mV4), feed: Feed::Top, dpi: 300, max_density: 5, density: 3, paper: &[P::Gaps, P::Black, P::Transparent] },
    Model { name: "C1", ids: &[5120], task: Some(Task::D110mV4), feed: Feed::Left, dpi: 300, max_density: 5, density: 3, paper: &[P::Continuous] },
    Model { name: "EP1C", ids: &[5121], task: Some(Task::D110mV4), feed: Feed::Left, dpi: 300, max_density: 5, density: 3, paper: &[P::Continuous] },
    Model { name: "H1S", ids: &[4352], task: None, feed: Feed::Left, dpi: 203, max_density: 3, density: 2, paper: &[P::Gaps, P::Continuous, P::Transparent] },
];

// Short name for the paper kinds in MODELS.
use Paper as P;

/// The printer's code for a kind of label roll.
///
/// # Arguments
///
/// * `paper` - The kind of roll.
fn label_type(paper: Paper) -> u8 {
    match paper {
        Paper::Gaps => 1,
        Paper::Black => 2,
        Paper::Continuous => 3,
        Paper::Transparent => 5,
        Paper::BlackMarkGap => 10,
        Paper::HeatShrinkTube => 11,
    }
}

/// The kind of label roll for a printer's code, if peelbit knows it.
///
/// # Arguments
///
/// * `code` - The code, as in [`label_type`].
fn paper_of(code: u8) -> Option<Paper> {
    match code {
        1 => Some(Paper::Gaps),
        2 => Some(Paper::Black),
        3 => Some(Paper::Continuous),
        5 => Some(Paper::Transparent),
        10 => Some(Paper::BlackMarkGap),
        11 => Some(Paper::HeatShrinkTube),
        _ => None,
    }
}

/// Finds a model by the number the printer reports.
///
/// # Arguments
///
/// * `id` - The model number.
pub fn model(id: u32) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.ids.contains(&id))
}

impl Model {
    /// Returns the print sequence for this model and negotiated protocol version.
    ///
    /// Newer D110-M firmware speaks protocol version 4 (`D110mV4`), while older
    /// D110-M units use the `B1` sequence.
    ///
    /// # Arguments
    ///
    /// * `protocol_version` - Protocol version negotiated on connect, or 0 if unknown.
    pub fn task_for(&self, protocol_version: u8) -> Option<Task> {
        if self.ids.contains(&2320) && protocol_version >= 4 {
            return Some(Task::D110mV4);
        }
        self.task
            .or_else(|| (protocol_version >= 4).then_some(Task::D110mV4))
    }
}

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

/// The label roll in the printer, as its RFID tag describes it.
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

/// A print job that failed.
#[derive(Debug)]
pub struct Stopped {
    /// Labels the printer reported done before the failure.
    pub printed: usize,
    /// What went wrong.
    pub error: anyhow::Error,
}

impl Roll {
    /// Reads the tag data the printer sends: an 8 byte id, the barcode and serial
    /// as length-prefixed strings, the label counts and the kind of roll.
    ///
    /// Returns None when the printer found no tag.
    ///
    /// # Arguments
    ///
    /// * `data` - The reply's data.
    ///
    /// # Errors
    ///
    /// If the data ends early.
    fn parse(data: &[u8]) -> Result<Option<Roll>> {
        if data.len() <= 1 {
            return Ok(None);
        }
        let short = || anyhow!("short roll tag from the printer");
        let mut rest = data.get(8..).ok_or_else(short)?;
        let mut text = || -> Result<String> {
            let (&len, tail) = rest.split_first().ok_or_else(short)?;
            let bytes = tail.get(..len as usize).ok_or_else(short)?;
            rest = &tail[len as usize..];
            Ok(String::from_utf8_lossy(bytes).into_owned())
        };
        let (barcode, serial) = (text()?, text()?);
        let tail = rest.get(..5).ok_or_else(short)?;
        Ok(Some(Roll {
            code: tail[4],
            paper: paper_of(tail[4]),
            total: u16::from_be_bytes([tail[0], tail[1]]),
            used: u16::from_be_bytes([tail[2], tail[3]]),
            barcode,
            serial,
        }))
    }
}

/// A connected printer.
pub struct Printer {
    /// The byte link.
    link: Box<dyn Link>,
    /// Bytes received and not yet parsed.
    buf: Vec<u8>,
    /// Protocol version negotiated on connect (0 if legacy/unreported).
    protocol_version: u8,
}

impl Printer {
    /// Wraps a link, announces the client, and negotiates the protocol version.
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
            protocol_version: 0,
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
        if let Ok(reply) = printer.wait_for(0xc2, Duration::from_millis(500)) {
            match reply.data.first() {
                Some(&2) => printer.protocol_version = 1,
                Some(&3) => {
                    if let Ok(status) = printer.request(0xa5, &[1], 0xb5) {
                        printer.protocol_version = parse_protocol_version(&status);
                    }
                }
                _ => {}
            }
        }
        Ok(printer)
    }

    /// Returns the protocol version negotiated during connect, or 0 for legacy printers.
    pub fn protocol_version(&self) -> u8 {
        self.protocol_version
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

    /// Asks the printer for its model number.
    ///
    /// # Errors
    ///
    /// If the link fails or the printer does not answer.
    pub fn model_id(&mut self) -> Result<u32> {
        // Each info answer comes back as 0x40 plus the key.
        Ok(number(&self.request(0x40, &[0x08], 0x48)?))
    }

    /// Asks the printer for its model, battery, versions and serial number.
    ///
    /// # Errors
    ///
    /// If the link fails or the printer does not answer at all.
    pub fn info(&mut self) -> Result<Info> {
        let mut info = Info {
            model: Some(self.model_id()?),
            ..Info::default()
        };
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
            info.serial = Some(format_serial(&data));
        }
        Ok(info)
    }

    /// Reads the RFID tag of the loaded roll.
    ///
    /// Returns None when there is no roll or it has no tag.
    ///
    /// # Errors
    ///
    /// If the printer does not read tags, the link fails, or the reply is malformed.
    pub fn roll(&mut self) -> Result<Option<Roll>> {
        self.send(0x1a, &[1])?;
        Roll::parse(&self.wait_for(0x1b, TAG_TIMEOUT)?.data)
    }

    /// Prints pages, once each.
    ///
    /// # Arguments
    ///
    /// * `task` - How this printer runs a job.
    /// * `paper` - The kind of label roll loaded.
    /// * `pages` - Pages already turned to the print head: one row per bitmap row.
    /// * `density` - Darkness, within the model's range.
    /// * `progress` - Called with the page number before each page is sent.
    ///
    /// # Errors
    ///
    /// If the printer refuses a step, reports an error, or stops answering. The error
    /// counts the pages printed before it.
    pub fn print(
        &mut self,
        task: Task,
        paper: Paper,
        pages: &[Bitmap],
        density: u8,
        progress: impl FnMut(usize),
    ) -> std::result::Result<(), Stopped> {
        let mut printed = 0;
        self.job(task, paper, pages, density, progress, &mut printed)
            .map_err(|error| Stopped { printed, error })
    }

    /// Runs a print job for `print`.
    ///
    /// # Arguments
    ///
    /// * `task` - How this printer runs a job.
    /// * `paper` - The kind of label roll loaded.
    /// * `pages` - Pages already turned to the print head.
    /// * `density` - Darkness, within the model's range.
    /// * `progress` - Called with the page number before each page is sent.
    /// * `printed` - Set to the pages the printer has reported done.
    ///
    /// # Errors
    ///
    /// If the printer refuses a step, reports an error, or stops answering.
    fn job(
        &mut self,
        task: Task,
        paper: Paper,
        pages: &[Bitmap],
        density: u8,
        mut progress: impl FnMut(usize),
        printed: &mut usize,
    ) -> Result<()> {
        let total =
            u16::try_from(pages.len()).map_err(|_| anyhow!("too many labels for one job"))?;
        match task {
            Task::D110 => {
                self.step("the density", 0x21, &[density], 0x31)?;
                self.step("the label type", 0x23, &[label_type(paper)], 0x33)?;
                self.step("to start", 0x01, &[1], 0x02)?;
            }
            Task::B1 => {
                self.step("the density", 0x21, &[density], 0x31)?;
                self.step("the label type", 0x23, &[label_type(paper)], 0x33)?;
                let [hi, lo] = total.to_be_bytes();
                self.step("to start", 0x01, &[hi, lo, 0, 0, 0, 0, 0], 0x02)?;
            }
            Task::D110mV4 => {
                self.step("the label type", 0x23, &[label_type(paper)], 0x33)?;
                self.step("the density", 0x21, &[density], 0x31)?;
                let [hi, lo] = total.to_be_bytes();
                // Byte 7 is the speed mode: 0 for clarity, 1 for speed.
                self.step("to start", 0x01, &[hi, lo, 0, 0, 0, 0, 0, 0, 0], 0x02)?;
            }
        }
        for (i, page) in pages.iter().enumerate() {
            progress(i + 1);
            if task == Task::D110 {
                self.step("to clear", 0x20, &[1], 0x30)?;
            }
            if task == Task::D110mV4 {
                // Protocol v4 Bluetooth printers can drop the first packet after
                // PrintStart; NiimBlue sends a one-way PrintStatus before the page.
                self.send(0xa3, &[1])?;
            } else {
                self.step("the page", 0x03, &[1], 0x04)?;
            }
            let rows = page.height as u16;
            let cols = page.width as u16;
            let mut size = rows.to_be_bytes().to_vec();
            size.extend(cols.to_be_bytes());
            match task {
                Task::D110 => {}
                Task::B1 => size.extend(1u16.to_be_bytes()),
                Task::D110mV4 => {
                    size.extend(1u16.to_be_bytes());
                    size.extend([0, 0, 0, 0, 0, 0, 0]);
                }
            }
            self.step("the page size", 0x13, &size, 0x14)?;
            if task == Task::D110 {
                self.step("the copies", 0x15, &1u16.to_be_bytes(), 0x16)?;
            }
            for (row, data) in rows_of(page) {
                self.send_row(row, &data)?;
            }
            self.send(0xe3, &[1])?;
            if self.wait_for(0xe4, PAGE_END_TIMEOUT)?.data.first() != Some(&1) {
                bail!("the printer refused to end the page");
            }
            if task == Task::D110 {
                self.wait_printed(i + 1)?;
                *printed = i + 1;
            }
        }
        if matches!(task, Task::B1 | Task::D110mV4) {
            self.wait_printed(pages.len())?;
            *printed = pages.len();
        }
        let deadline = Instant::now() + PAGE_TIMEOUT;
        while self.request(0xf3, &[1], 0xf4)?.first() != Some(&1) {
            if Instant::now() > deadline {
                bail!("the printer did not finish");
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if task == Task::D110mV4 {
            // Protocol v4 printers can drop the first packet after PrintEnd.
            let _ = self.send(0xdc, &[1]);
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
        let [c0, c1, c2] = pixel_counts(data);
        let mut payload = vec![hi, lo, c0, c1, c2, 1];
        payload.extend(data);
        self.send(0x85, &payload)
    }

    /// Polls the print status until the given page is done.
    ///
    /// # Arguments
    ///
    /// * `page` - Number of the page to wait for, counting from 1.
    ///
    /// # Errors
    ///
    /// If the status reports an error or a page takes too long.
    fn wait_printed(&mut self, page: usize) -> Result<()> {
        let mut deadline = Instant::now() + PAGE_TIMEOUT;
        let mut last = 0;
        loop {
            let status = self.request(0xa3, &[1], 0xb3)?;
            if status.len() == 10 && status[6] != 0 {
                bail!("the printer reported error {:#04x}", status[6]);
            }
            let done = status
                .get(..2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
                .ok_or_else(|| anyhow!("short status from the printer"))?;
            if done >= page {
                return Ok(());
            }
            if done > last {
                last = done;
                deadline = Instant::now() + PAGE_TIMEOUT;
            }
            if Instant::now() > deadline {
                bail!("page {page} did not finish printing");
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Decodes the protocol version from a `PrinterStatusData` (`0xb5`) reply.
///
/// # Arguments
///
/// * `data` - The reply's payload.
fn parse_protocol_version(data: &[u8]) -> u8 {
    if data.len() < 13 {
        return 0;
    }
    let n = u16::from(data[11]) * 100 + u16::from(data[12]);
    match n {
        204..300 => 3,
        300..302 => 4,
        302.. => 5,
        _ => 0,
    }
}

/// Formats a printer serial reply: ASCII for modern printers, hex for older 4-byte ones.
///
/// # Arguments
///
/// * `data` - The reply's payload.
fn format_serial(data: &[u8]) -> String {
    if data.len() >= 8 && data.iter().all(u8::is_ascii_graphic) {
        return String::from_utf8_lossy(data).into_owned();
    }
    data.iter().map(|b| format!("{b:02X}")).collect()
}

/// Counts inked dots in a row into the three header bytes of a `0x85` bitmap packet.
///
/// Splits the row into three equal byte thirds when possible; otherwise stores
/// the total count in the last two bytes (little-endian), matching NiimBlue.
///
/// # Arguments
///
/// * `data` - Packed row bits.
fn pixel_counts(data: &[u8]) -> [u8; 3] {
    let chunk = data.len() / 3;
    if chunk > 0 && data.len() == chunk * 3 && chunk * 8 <= 255 {
        let count = |slice: &[u8]| slice.iter().map(|b| b.count_ones() as u8).sum();
        return [
            count(&data[..chunk]),
            count(&data[chunk..chunk * 2]),
            count(&data[chunk * 2..]),
        ];
    }
    let total: u16 = data.iter().map(|b| b.count_ones() as u16).sum();
    let [hi, lo] = total.to_be_bytes();
    [0, lo, hi]
}

/// Reads big-endian bytes as a number.
///
/// # Arguments
///
/// * `data` - The bytes, most significant first.
fn number(data: &[u8]) -> u32 {
    data.iter().fold(0u32, |acc, b| acc << 8 | *b as u32)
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
/// On a `Left` printer a label wider than it is tall is turned a quarter
/// clockwise, so its left edge prints first and its short side runs across the
/// head. A `Top` printer prints labels as drawn. A label wider than the head, such
/// as a 14 mm label on a 12 mm head, prints its middle, and its edges must be
/// blank. Pages are a whole number of bytes wide.
///
/// # Arguments
///
/// * `label` - The label as laid out.
/// * `head` - Print head width in dots.
/// * `feed` - How the head meets the label.
///
/// # Errors
///
/// If the label has ink where the head cannot print.
pub fn to_head(label: &Bitmap, head: u32, feed: Feed) -> Result<Bitmap> {
    let turn = feed == Feed::Left && label.width > label.height;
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
        // A 10 x 2 label with its top left dot inked, on a 4 dot head.
        let mut label = Bitmap::new(10, 2);
        label.fill_rect(0, 0, 1, 1, 255);
        let page = to_head(&label, 4, Feed::Left).unwrap();
        // Widened to a whole byte.
        assert_eq!((page.width, page.height), (8, 10));
        // The left column prints first, read from the bottom up, centered.
        assert_eq!(page.get(3, 0), 0);
        assert_eq!(page.get(4, 0), 255);
        let mut full = Bitmap::new(16, 16);
        full.fill_rect(0, 0, 16, 16, 255);
        assert!(to_head(&full, 4, Feed::Left).is_err());
    }

    #[test]
    fn labels_wider_than_the_head_print_their_middle() {
        // A 10 x 6 label on a 4 dot head: the middle 4 of its 6 rows print.
        let mut label = Bitmap::new(10, 6);
        label.fill_rect(0, 1, 1, 1, 255);
        let page = to_head(&label, 4, Feed::Left).unwrap();
        assert_eq!((page.width, page.height), (8, 10));
        // Row 1 is the last of the middle four across the head, centered at 2.
        assert_eq!(page.get(5, 0), 255);
        assert_eq!(page.data.iter().filter(|&&v| v >= 128).count(), 1);
        label.fill_rect(0, 0, 1, 1, 255);
        assert!(to_head(&label, 4, Feed::Left).is_err());
    }

    #[test]
    fn top_fed_labels_print_as_drawn() {
        let mut label = Bitmap::new(6, 2);
        label.fill_rect(0, 0, 1, 1, 255);
        let page = to_head(&label, 6, Feed::Top).unwrap();
        // Widened to a whole byte and centered.
        assert_eq!((page.width, page.height), (8, 2));
        assert_eq!(page.get(1, 0), 255);
        assert!(to_head(&label, 4, Feed::Top).is_err());
    }

    #[test]
    fn model_numbers_are_unique() {
        let mut ids: Vec<u32> = MODELS.iter().flat_map(|m| m.ids.iter().copied()).collect();
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count);
        assert_eq!(model(2304).map(|m| m.name), Some("D110"));
        assert!(model(1).is_none());
    }

    /// A printer that answers every request, and records what it was sent.
    struct Fake {
        /// Bytes from the client not yet parsed.
        inbox: Vec<u8>,
        /// Bytes waiting to be read by the client.
        outbox: Vec<u8>,
        /// Packets received, in order, shared with the test.
        log: std::rc::Rc<std::cell::RefCell<Vec<Packet>>>,
        /// Pages ended so far.
        pages: u16,
        /// What the roll tag request answers.
        tag: Vec<u8>,
        /// Page whose status reports an error, or 0 for none.
        jam: u16,
    }

    impl std::io::Write for Fake {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.inbox.extend(buf);
            while let Some(p) = Packet::take(&mut self.inbox) {
                self.log.borrow_mut().push(p.clone());
                let data = match p.cmd {
                    0x84 | 0x85 | 0xdc => continue,
                    0x40 => vec![0x09, 0x00],
                    0x1a => self.tag.clone(),
                    0xa5 => vec![
                        0x30, 0x30, 0x23, 0x28, 0x00, 0xc8, 0x00, 0x00, 0x00, 0x0a, 0x00, 0x03,
                        0x01, 0x12, 0xee, 0x00,
                    ],
                    0xe3 => {
                        self.pages += 1;
                        vec![1]
                    }
                    0xa3 => {
                        let jammed = self.jam > 0 && self.pages == self.jam;
                        let done = self.pages - u16::from(jammed);
                        let mut status = done.to_be_bytes().to_vec();
                        status.extend([0, 0, 0, 0, if jammed { 6 } else { 0 }, 0, 0, 0]);
                        status
                    }
                    _ => vec![1],
                };
                let reply = match p.cmd {
                    0x40 => 0x40 + p.data[0],
                    0x01 | 0x03 | 0x13 | 0x15 | 0x1a | 0xc1 | 0xe3 | 0xf3 => p.cmd + 1,
                    0x20 | 0x21 | 0x23 | 0xa3 | 0xa5 => p.cmd + 0x10,
                    c => panic!("unexpected command {c:#04x}"),
                };
                self.outbox.extend(Packet { cmd: reply, data }.encode());
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl std::io::Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.outbox.is_empty() {
                return Err(std::io::ErrorKind::WouldBlock.into());
            }
            let n = buf.len().min(self.outbox.len());
            buf[..n].copy_from_slice(&self.outbox[..n]);
            self.outbox.drain(..n);
            Ok(n)
        }
    }

    /// Connects to a fake printer.
    ///
    /// Returns the printer and the log of packets it is sent.
    ///
    /// # Arguments
    ///
    /// * `tag` - What the roll tag request answers.
    /// * `jam` - Page whose status reports an error, or 0 for none.
    fn fake(tag: &[u8], jam: u16) -> (Printer, std::rc::Rc<std::cell::RefCell<Vec<Packet>>>) {
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let fake = Fake {
            inbox: Vec::new(),
            outbox: Vec::new(),
            log: log.clone(),
            pages: 0,
            tag: tag.to_vec(),
            jam,
        };
        (Printer::connect(Box::new(fake)).unwrap(), log)
    }

    /// Prints two pages on a fake printer and returns the packets sent.
    ///
    /// # Arguments
    ///
    /// * `task` - How the job runs.
    fn job(task: Task) -> Vec<Packet> {
        let (mut printer, log) = fake(&[0], 0);
        assert_eq!(printer.model_id().unwrap(), 2304);
        let mut page = Bitmap::new(8, 2);
        page.fill_rect(0, 0, 1, 1, 255);
        printer
            .print(task, Paper::Transparent, &[page.clone(), page], 2, |_| {})
            .unwrap();
        log.take()
    }

    #[test]
    fn d110_jobs_wait_for_each_page() {
        let page = [0x20, 0x03, 0x13, 0x15, 0x85, 0x84, 0xe3, 0xa3];
        let mut want = vec![0xc1, 0x40, 0x21, 0x23, 0x01];
        want.extend(page);
        want.extend(page);
        want.push(0xf3);
        let sent = job(Task::D110);
        assert_eq!(sent.iter().map(|p| p.cmd).collect::<Vec<_>>(), want);
        assert_eq!(sent[3].data, [5]);
        assert_eq!(sent[4].data, [1]);
        assert_eq!(sent[7].data, [0, 2, 0, 8]);
    }

    #[test]
    fn b1_jobs_wait_once_at_the_end() {
        let page = [0x03, 0x13, 0x85, 0x84, 0xe3];
        let mut want = vec![0xc1, 0x40, 0x21, 0x23, 0x01];
        want.extend(page);
        want.extend(page);
        want.extend([0xa3, 0xf3]);
        let sent = job(Task::B1);
        assert_eq!(sent.iter().map(|p| p.cmd).collect::<Vec<_>>(), want);
        // The start carries the page count, the page size the copies.
        assert_eq!(sent[4].data, [0, 2, 0, 0, 0, 0, 0]);
        assert_eq!(sent[6].data, [0, 2, 0, 8, 0, 1]);
    }

    #[test]
    fn failed_jobs_count_the_pages_printed() {
        let pages = vec![Bitmap::new(8, 2); 3];
        let (mut printer, _) = fake(&[0], 2);
        let stopped = printer
            .print(Task::D110, Paper::Gaps, &pages, 2, |_| {})
            .unwrap_err();
        assert_eq!(stopped.printed, 1);
        assert!(stopped.error.to_string().contains("0x06"));
        let (mut printer, _) = fake(&[0], 0);
        assert!(
            printer
                .print(Task::D110, Paper::Gaps, &pages, 2, |_| {})
                .is_ok()
        );
    }

    #[test]
    fn roll_tags_are_read() {
        let mut tag = vec![0xab; 8];
        tag.extend([3, b'6', b'9', b'7', 2, b'S', b'1']);
        tag.extend([0, 160, 0, 12, 5]);
        let (mut printer, _) = fake(&tag, 0);
        let roll = printer.roll().unwrap().unwrap();
        assert_eq!(roll.paper, Some(Paper::Transparent));
        assert_eq!((roll.total, roll.used), (160, 12));
        assert_eq!((roll.barcode.as_str(), roll.serial.as_str()), ("697", "S1"));
        let (mut printer, _) = fake(&[0], 0);
        assert_eq!(printer.roll().unwrap(), None);
        let (mut printer, _) = fake(&tag[..12], 0);
        assert!(printer.roll().is_err());
    }

    #[test]
    fn d110m_v4_jobs_use_v4_packets() {
        let page = [0xa3, 0x13, 0x85, 0x84, 0xe3];
        let mut want = vec![0xc1, 0x40, 0x23, 0x21, 0x01];
        want.extend(page);
        want.extend(page);
        want.extend([0xa3, 0xf3, 0xdc]);
        let sent = job(Task::D110mV4);
        assert_eq!(sent.iter().map(|p| p.cmd).collect::<Vec<_>>(), want);
        assert_eq!(sent[2].data, [5]);
        assert_eq!(sent[3].data, [2]);
        assert_eq!(sent[4].data, [0, 2, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(sent[6].data, [0, 2, 0, 8, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn protocol_version_and_serial_parse() {
        let status = [
            0x30, 0x30, 0x23, 0x28, 0x00, 0xc8, 0x00, 0x00, 0x00, 0x0a, 0x00, 0x03, 0x01, 0x12,
            0xee, 0x00,
        ];
        assert_eq!(parse_protocol_version(&status), 4);
        assert_eq!(model(2320).unwrap().task_for(4), Some(Task::D110mV4));
        assert_eq!(model(2320).unwrap().task_for(0), Some(Task::B1));
        assert_eq!(format_serial(b"H901020579"), "H901020579");
        assert_eq!(format_serial(&[0x12, 0x34, 0xab, 0xcd]), "1234ABCD");
        assert_eq!(
            pixel_counts(&[0x80, 0x00, 0x00, 0x00, 0xff, 0x00]),
            [1, 0, 8]
        );
        assert_eq!(pixel_counts(&[0x80]), [0, 1, 0]);
    }

    #[test]
    fn paper_codes_round_trip() {
        use Paper::*;
        for paper in [
            Gaps,
            Transparent,
            Black,
            BlackMarkGap,
            Continuous,
            HeatShrinkTube,
        ] {
            assert_eq!(paper_of(label_type(paper)), Some(paper));
        }
        assert_eq!(paper_of(4), None);
    }
}
