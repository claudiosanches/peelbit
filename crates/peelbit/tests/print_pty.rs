//! End-to-end printing tests through a Linux pseudo-terminal, covering
//! `--printer-info`, `--print`, `--labels`, `--density`, roll RFID checks and
//! mid-job error recovery in `main.rs`.

#![cfg(target_os = "linux")]

use std::ffi::CStr;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

/// A recorded Niimbot protocol packet.
#[derive(Clone, Debug)]
struct Packet {
    /// Command byte.
    cmd: u8,
    /// Payload bytes.
    data: Vec<u8>,
}

impl Packet {
    /// Encodes a packet as `55 55 cmd len data.. checksum aa aa`.
    fn encode(&self) -> Vec<u8> {
        let len = self.data.len() as u8;
        let mut out = vec![0x55, 0x55, self.cmd, len];
        out.extend(&self.data);
        out.push(self.data.iter().fold(self.cmd ^ len, |acc, b| acc ^ b));
        out.extend([0xaa, 0xaa]);
        out
    }

    /// Takes the next complete valid packet from `buf`, if present.
    ///
    /// # Arguments
    ///
    /// * `buf` - Accumulated bytes received from the client.
    fn take(buf: &mut Vec<u8>) -> Option<Packet> {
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
            if packet.encode() == buf[..total] {
                buf.drain(..total);
                return Some(packet);
            }
            buf.drain(..2);
        }
    }
}

/// Configuration for the fake Niimbot printer attached to the PTY master.
struct FakeSpec {
    /// Model number reported for `0x40 0x08`.
    model_id: u16,
    /// Whether `0xc1` negotiates protocol version 4.
    protocol_v4: bool,
    /// Roll paper code (`1` gaps, `5` transparent).
    roll_paper: u8,
    /// Total labels on the roll.
    roll_total: u16,
    /// Labels already used on the roll.
    roll_used: u16,
    /// 1-based page on which `0xa3` reports error `0x06`, or `0` for none.
    jam_page: u16,
}

/// A running fake printer behind a pseudo-terminal slave path.
struct PtyPrinter {
    /// Slave device path, such as `/dev/pts/4`.
    slave_path: String,
    /// Packets received from `peelbit`.
    log: Arc<Mutex<Vec<Packet>>>,
    /// Background thread serving the PTY master.
    handle: Option<thread::JoinHandle<()>>,
}

impl PtyPrinter {
    /// Spawns a fake Niimbot printer on a fresh pseudo-terminal.
    ///
    /// # Arguments
    ///
    /// * `spec` - Printer model, roll tag and error behavior.
    fn start(spec: FakeSpec) -> Self {
        let (master, slave_path) = open_pty();
        let log = Arc::new(Mutex::new(Vec::new()));
        let shared = log.clone();
        let handle = thread::spawn(move || serve(master, spec, shared));
        Self {
            slave_path,
            log,
            handle: Some(handle),
        }
    }

    /// Waits for the fake printer thread to exit and returns the received packets.
    fn finish(mut self) -> Vec<Packet> {
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        self.log.lock().unwrap().clone()
    }
}

/// Opens a Linux pseudo-terminal pair and returns the raw-mode master and slave path.
fn open_pty() -> (std::fs::File, String) {
    // SAFETY: standard POSIX PTY setup on a newly opened descriptor.
    unsafe {
        let fd = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(fd >= 0, "posix_openpt failed");
        let owned = OwnedFd::from_raw_fd(fd);
        assert_eq!(libc::grantpt(owned.as_raw_fd()), 0, "grantpt failed");
        assert_eq!(libc::unlockpt(owned.as_raw_fd()), 0, "unlockpt failed");
        let mut tio: libc::termios = std::mem::zeroed();
        assert_eq!(libc::tcgetattr(owned.as_raw_fd(), &mut tio), 0);
        libc::cfmakeraw(&mut tio);
        assert_eq!(libc::tcsetattr(owned.as_raw_fd(), libc::TCSANOW, &tio), 0);
        let mut name_buf = [0 as libc::c_char; 128];
        assert_eq!(
            libc::ptsname_r(owned.as_raw_fd(), name_buf.as_mut_ptr(), name_buf.len()),
            0,
            "ptsname_r failed"
        );
        let slave = CStr::from_ptr(name_buf.as_ptr())
            .to_str()
            .unwrap()
            .to_owned();
        (std::fs::File::from(owned), slave)
    }
}

/// Serves Niimbot requests on the PTY master until the client closes the slave.
///
/// # Arguments
///
/// * `master` - PTY master file.
/// * `spec` - Fake printer configuration.
/// * `log` - Shared packet log.
fn serve(mut master: std::fs::File, spec: FakeSpec, log: Arc<Mutex<Vec<Packet>>>) {
    let mut inbox = Vec::new();
    let mut chunk = [0u8; 256];
    let mut pages: u16 = 0;

    let mut tag = vec![0x88, 0x1d, 0xd3, 0x20, 0x61, 0xa5, 0x00, 0x00];
    tag.push(4);
    tag.extend(b"1234");
    tag.push(2);
    tag.extend(b"S1");
    tag.extend(spec.roll_total.to_be_bytes());
    tag.extend(spec.roll_used.to_be_bytes());
    tag.push(spec.roll_paper);

    loop {
        let n = match master.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        inbox.extend(&chunk[..n]);
        while let Some(p) = Packet::take(&mut inbox) {
            log.lock().unwrap().push(p.clone());
            let reply = match p.cmd {
                0x84 | 0x85 | 0xdc => continue,
                0xc1 => Some((0xc2, vec![if spec.protocol_v4 { 3 } else { 1 }])),
                0xa5 => Some((
                    0xb5,
                    vec![
                        0x30, 0x30, 0x23, 0x28, 0x00, 0xc8, 0x00, 0x00, 0x00, 0x0a, 0x00, 0x03,
                        0x01, 0x12, 0xee, 0x00,
                    ],
                )),
                0x40 => {
                    let key = p.data.first().copied().unwrap_or(0);
                    let data = match key {
                        0x08 => spec.model_id.to_be_bytes().to_vec(),
                        0x09 => vec![0x04, 0x1f],
                        0x0a => vec![3],
                        0x0b => b"H901020579".to_vec(),
                        0x0c => vec![0x04, 0x01],
                        _ => vec![0],
                    };
                    Some((0x40 + key, data))
                }
                0x1a => Some((0x1b, tag.clone())),
                0xe3 => {
                    pages += 1;
                    Some((0xe4, vec![1]))
                }
                0xa3 => {
                    let jammed = spec.jam_page > 0 && pages == spec.jam_page;
                    let done = pages.saturating_sub(u16::from(jammed));
                    let mut status = done.to_be_bytes().to_vec();
                    status.extend([0, 0, 0, 0, if jammed { 6 } else { 0 }, 0, 0, 0]);
                    Some((0xb3, status))
                }
                0x01 | 0x03 | 0x13 | 0x15 | 0xf3 => Some((p.cmd + 1, vec![1])),
                0x20 | 0x21 | 0x23 => Some((p.cmd + 0x10, vec![1])),
                _ => None,
            };
            if let Some((cmd, data)) = reply {
                let encoded = Packet { cmd, data }.encode();
                if master.write_all(&encoded).is_err() {
                    return;
                }
            }
        }
    }
}

/// Runs `peelbit --json` isolated from the host user config.
///
/// # Arguments
///
/// * `args` - Arguments without `--json`.
fn peelbit_json(args: &[&str]) -> (bool, serde_json::Value) {
    let empty_cfg = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pty-empty-cfg");
    let run = Command::new(env!("CARGO_BIN_EXE_peelbit"))
        .args(args)
        .arg("--json")
        .env("XDG_CONFIG_HOME", &empty_cfg)
        .env_remove("PEELBIT_CONFIG")
        .env_remove("PEELBIT_PRINTER")
        .output()
        .unwrap();
    let json = serde_json::from_slice(&run.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&run.stdout)));
    (run.status.success(), json)
}

#[test]
fn printer_info_over_pty() {
    let pty = PtyPrinter::start(FakeSpec {
        model_id: 2320,
        protocol_v4: true,
        roll_paper: 5,
        roll_total: 160,
        roll_used: 12,
        jam_page: 0,
    });
    let (ok, info) = peelbit_json(&["--printer-info", "--printer", &pty.slave_path]);
    pty.finish();
    assert!(ok, "{info}");
    assert_eq!(info["model"], 2320);
    assert_eq!(info["model_name"], "D110-M");
    assert_eq!(info["battery_percent"], 75);
    assert_eq!(info["serial"], "H901020579");
    assert_eq!(info["roll"]["paper"], "transparent");
    assert_eq!(info["roll"]["left"], 148);
}

#[test]
fn print_with_labels_and_density_over_pty() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pty-print");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("labels.toml");
    std::fs::write(
        &cfg,
        r#"
label = "niimbot-d110-30x12"
items = [{ text = "ONE" }, { text = "TWO" }, { text = "THREE" }]
"#,
    )
    .unwrap();
    let out = dir.join("out");

    let pty = PtyPrinter::start(FakeSpec {
        model_id: 2320,
        protocol_v4: true,
        roll_paper: 1,
        roll_total: 100,
        roll_used: 0,
        jam_page: 0,
    });
    let (ok, summary) = peelbit_json(&[
        cfg.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--print",
        "--labels",
        "3,1",
        "--density",
        "5",
        "--printer",
        &pty.slave_path,
    ]);
    let packets = pty.finish();
    assert!(ok, "{summary}");
    assert_eq!(summary["printed"], 2);
    assert_eq!(summary["warnings"], serde_json::json!([]));

    let density = packets.iter().find(|p| p.cmd == 0x21).unwrap();
    assert_eq!(density.data, [5]);
    let start = packets.iter().find(|p| p.cmd == 0x01).unwrap();
    assert_eq!(start.data, [0, 2, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(packets.iter().filter(|p| p.cmd == 0xe3).count(), 2);
}

#[test]
fn print_pngs_over_pty_with_label_selection() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pty-print-png");
    std::fs::create_dir_all(&dir).unwrap();
    let exact = dir.join("exact.png");
    let resized = dir.join("resized.png");
    for (path, w, h) in [(&exact, 240, 96), (&resized, 20, 16)] {
        let mut image = peelbit_protocol::Bitmap::new(w, h);
        image.fill_rect(1, 1, 3, 3, 255);
        peelbit_render::output::write_label(&image, 203.0, path).unwrap();
    }

    let pty = PtyPrinter::start(FakeSpec {
        model_id: 2320,
        protocol_v4: true,
        roll_paper: 1,
        roll_total: 100,
        roll_used: 0,
        jam_page: 0,
    });
    let (ok, summary) = peelbit_json(&[
        "--print-png",
        exact.to_str().unwrap(),
        "--print-png",
        resized.to_str().unwrap(),
        "--label",
        "niimbot-d110-30x12",
        "--labels",
        "2,1,2",
        "--printer",
        &pty.slave_path,
    ]);
    let packets = pty.finish();
    assert!(ok, "{summary}");
    assert_eq!(summary["printed"], 3);
    assert_eq!(summary["warnings"], serde_json::json!([]));
    assert_eq!(packets.iter().filter(|p| p.cmd == 0xe3).count(), 3);
}

#[test]
fn roll_mismatch_stops_and_low_roll_warns_over_pty() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pty-roll");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("labels.toml");
    std::fs::write(
        &cfg,
        r#"
label = "niimbot-d110-30x12"
items = [{ text = "A" }, { text = "B" }]
"#,
    )
    .unwrap();
    let out = dir.join("out");

    // Transparent roll vs gaps preset: must refuse without sending PrintStart.
    let pty = PtyPrinter::start(FakeSpec {
        model_id: 2320,
        protocol_v4: true,
        roll_paper: 5,
        roll_total: 100,
        roll_used: 0,
        jam_page: 0,
    });
    let (ok, res) = peelbit_json(&[
        cfg.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--print",
        "--printer",
        &pty.slave_path,
    ]);
    let packets = pty.finish();
    assert!(!ok, "{res}");
    assert!(
        res["error"]
            .as_str()
            .unwrap()
            .contains("the loaded roll is transparent and the label sets paper gaps")
    );
    assert!(!packets.iter().any(|p| p.cmd == 0x01));

    // Matching gaps roll with only 1 label left for a 2-label job: prints with warning.
    let pty = PtyPrinter::start(FakeSpec {
        model_id: 2320,
        protocol_v4: true,
        roll_paper: 1,
        roll_total: 10,
        roll_used: 9,
        jam_page: 0,
    });
    let (ok, res) = peelbit_json(&[
        cfg.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--print",
        "--printer",
        &pty.slave_path,
    ]);
    pty.finish();
    assert!(ok, "{res}");
    assert_eq!(res["printed"], 2);
    let warnings = res["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap().contains("1 labels left for a job of 2")),
        "{warnings:?}"
    );
}

#[test]
fn mid_job_error_names_remaining_labels_over_pty() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pty-jam");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("labels.toml");
    std::fs::write(
        &cfg,
        r#"
label = "niimbot-d110-30x12"
items = [{ text = "A" }, { text = "B" }, { text = "C" }]
"#,
    )
    .unwrap();
    let out = dir.join("out");

    let pty = PtyPrinter::start(FakeSpec {
        model_id: 2304,
        protocol_v4: false,
        roll_paper: 1,
        roll_total: 100,
        roll_used: 0,
        jam_page: 2,
    });
    let (ok, res) = peelbit_json(&[
        cfg.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--print",
        "--printer",
        &pty.slave_path,
    ]);
    pty.finish();
    assert!(!ok, "{res}");
    let err = res["error"].as_str().unwrap();
    assert!(
        err.contains("stopped after 1 of 3 labels, finish with --labels 2-3"),
        "{err}"
    );
}

#[test]
fn b1_labels_turn_only_when_drawn_portrait_over_pty() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pty-b1");
    std::fs::create_dir_all(&dir).unwrap();
    let b1 = || FakeSpec {
        model_id: 4096,
        protocol_v4: false,
        roll_paper: 1,
        roll_total: 230,
        roll_used: 0,
        jam_page: 0,
    };
    // (name, label, page rows and columns sent in 0x13)
    for (name, label, size) in [
        ("landscape", "'niimbot-b1-50x30'", (240u16, 384u16)),
        (
            "portrait",
            "{ preset = 'niimbot-b1-50x30', width_mm = 30, height_mm = 50 }",
            (240, 384),
        ),
    ] {
        let cfg = dir.join(format!("{name}.toml"));
        std::fs::write(
            &cfg,
            format!("label = {label}\nitems = [{{ text = 'B1' }}]\n"),
        )
        .unwrap();
        let out = dir.join(name);
        let pty = PtyPrinter::start(b1());
        let (ok, summary) = peelbit_json(&[
            cfg.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--print",
            "--printer",
            &pty.slave_path,
        ]);
        let packets = pty.finish();
        assert!(ok, "{name}: {summary}");
        let page = packets.iter().find(|p| p.cmd == 0x13).unwrap();
        let rows = u16::from_be_bytes([page.data[0], page.data[1]]);
        let cols = u16::from_be_bytes([page.data[2], page.data[3]]);
        assert_eq!((rows, cols), size, "{name}");
    }
}

#[test]
fn labels_for_another_feed_are_refused_over_pty() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pty-feed");
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("b1-on-d110.toml");
    std::fs::write(
        &cfg,
        "label = 'niimbot-b1-50x30'\nitems = [{ text = 'B1' }]\n",
    )
    .unwrap();
    let pty = PtyPrinter::start(FakeSpec {
        model_id: 2320,
        protocol_v4: true,
        roll_paper: 1,
        roll_total: 100,
        roll_used: 0,
        jam_page: 0,
    });
    let out = dir.join("out");
    let (ok, summary) = peelbit_json(&[
        cfg.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--print",
        "--printer",
        &pty.slave_path,
    ]);
    let packets = pty.finish();
    assert!(!ok, "{summary}");
    let error = summary["error"].as_str().unwrap();
    assert!(
        error.contains("feed top") && error.contains("D110-M"),
        "{error}"
    );
    assert!(!packets.iter().any(|p| p.cmd == 0x13));
}
