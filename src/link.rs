//! Byte links to a printer: Bluetooth serial (RFCOMM) or Bluetooth Low Energy
//! (GATT) on Linux, or a serial port, which is also how a paired Bluetooth
//! printer shows up on macOS and Windows.

use std::io::{Read, Write};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::ble;

/// A two-way byte stream to a printer, with reads that time out.
pub trait Link: Read + Write {}

impl<T: Read + Write> Link for T {}

/// How long a read waits for data before returning nothing.
const READ_TIMEOUT: Duration = Duration::from_millis(100);

/// Opens a link to a printer.
///
/// # Arguments
///
/// * `device` - A Bluetooth address such as `AA:BB:CC:DD:EE:FF`, optionally with a
///   `bt:` (classic RFCOMM) or `ble:` (Bluetooth Low Energy) prefix, or a serial
///   port such as `/dev/ttyACM0` or `COM3`.
///
/// # Errors
///
/// If the device cannot be reached, or this platform has no support for it.
pub fn open(device: &str) -> Result<Box<dyn Link>> {
    if let Some(address) = device.strip_prefix("ble:")
        && parse_address(address).is_some()
    {
        return ble::open(address).with_context(|| format!("connecting to {address} over BLE"));
    }
    if let Some(address) = device.strip_prefix("bt:")
        && let Some(addr) = parse_address(address)
    {
        return rfcomm(addr).with_context(|| format!("connecting to {address} over Bluetooth"));
    }
    if let Some(addr) = parse_address(device) {
        if ble::is_ble_device(device) {
            return ble::open(device).with_context(|| format!("connecting to {device} over BLE"));
        }
        return match rfcomm(addr) {
            Ok(link) => Ok(link),
            Err(bt_err) if cfg!(target_os = "linux") => ble::open(device)
                .or(Err(bt_err))
                .with_context(|| format!("connecting to {device} over Bluetooth")),
            Err(bt_err) => {
                Err(bt_err).with_context(|| format!("connecting to {device} over Bluetooth"))
            }
        };
    }
    if is_serial(device) {
        return serial(device).with_context(|| format!("opening {device}"));
    }
    bail!("{device:?} is neither a Bluetooth address nor a serial port")
}

/// Whether a string looks like a Bluetooth address (optionally prefixed with
/// `bt:` or `ble:`) or a serial port on this platform.
///
/// # Arguments
///
/// * `device` - The device string to check.
pub fn is_device(device: &str) -> bool {
    let address = device
        .strip_prefix("ble:")
        .or_else(|| device.strip_prefix("bt:"))
        .unwrap_or(device);
    parse_address(address).is_some() || is_serial(device)
}

/// Whether a name is a serial port on this system: a device path on Unix, or a
/// port such as `COM3` or `\\.\COM12` on Windows.
///
/// # Arguments
///
/// * `device` - The name given.
fn is_serial(device: &str) -> bool {
    if cfg!(windows) {
        let name = device.strip_prefix(r"\\.\").unwrap_or(device);
        name.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("com"))
            && name.len() > 3
            && name[3..].bytes().all(|b| b.is_ascii_digit())
    } else {
        device.starts_with('/')
    }
}

/// Parses a Bluetooth address written as six hex bytes separated by colons.
///
/// # Arguments
///
/// * `text` - The address, as in `AA:BB:CC:DD:EE:FF`.
fn parse_address(text: &str) -> Option<[u8; 6]> {
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() != 6 {
        return None;
    }
    let mut out = [0; 6];
    for (byte, part) in out.iter_mut().zip(parts) {
        if part.len() != 2 {
            return None;
        }
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    Some(out)
}

/// `struct sockaddr_rc` from BlueZ. Not packed: the kernel wants all 10 bytes.
#[cfg(target_os = "linux")]
#[repr(C)]
struct SockaddrRc {
    /// Always AF_BLUETOOTH.
    family: libc::sa_family_t,
    /// The address, least significant byte first.
    bdaddr: [u8; 6],
    /// RFCOMM channel.
    channel: u8,
}

/// Connects to RFCOMM channel 1, where Niimbot printers serve their protocol.
///
/// # Arguments
///
/// * `addr` - The Bluetooth address, most significant byte first.
///
/// # Errors
///
/// If the socket cannot be created or the connection fails.
#[cfg(target_os = "linux")]
fn rfcomm(addr: [u8; 6]) -> Result<Box<dyn Link>> {
    use std::os::fd::{FromRawFd, OwnedFd};

    /// BlueZ protocol number for RFCOMM.
    const BTPROTO_RFCOMM: libc::c_int = 3;

    let mut bdaddr = addr;
    bdaddr.reverse();
    let sa = SockaddrRc {
        family: libc::AF_BLUETOOTH as libc::sa_family_t,
        bdaddr,
        channel: 1,
    };
    // SAFETY: plain socket calls with a valid, sized address; the descriptor is
    // owned by `fd` from here on and closed on every path.
    unsafe {
        let raw = libc::socket(libc::AF_BLUETOOTH, libc::SOCK_STREAM, BTPROTO_RFCOMM);
        if raw < 0 {
            return Err(std::io::Error::last_os_error()).context("Bluetooth socket");
        }
        let fd = OwnedFd::from_raw_fd(raw);
        let res = libc::connect(
            raw,
            &sa as *const SockaddrRc as *const libc::sockaddr,
            std::mem::size_of::<SockaddrRc>() as libc::socklen_t,
        );
        if res < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let tv = libc::timeval {
            tv_sec: 0,
            tv_usec: READ_TIMEOUT.as_micros() as libc::suseconds_t,
        };
        libc::setsockopt(
            raw,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &tv as *const libc::timeval as *const libc::c_void,
            std::mem::size_of::<libc::timeval>() as libc::socklen_t,
        );
        Ok(Box::new(std::fs::File::from(fd)))
    }
}

/// Opens a serial device in raw mode, with reads that time out.
///
/// # Arguments
///
/// * `path` - The device, such as `/dev/ttyACM0` or `/dev/cu.D110-XXXX`.
///
/// # Errors
///
/// If the device cannot be opened or configured.
#[cfg(unix)]
fn serial(path: &str) -> Result<Box<dyn Link>> {
    use std::os::fd::AsRawFd;

    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    // SAFETY: termios calls on a descriptor that `file` keeps open.
    unsafe {
        let fd = file.as_raw_fd();
        let mut tio: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut tio) != 0 {
            return Err(std::io::Error::last_os_error()).context("not a serial device");
        }
        libc::cfmakeraw(&mut tio);
        libc::cfsetspeed(&mut tio, libc::B115200);
        tio.c_cc[libc::VMIN] = 0;
        tio.c_cc[libc::VTIME] = (READ_TIMEOUT.as_millis() / 100) as libc::cc_t;
        if libc::tcsetattr(fd, libc::TCSANOW, &tio) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(Box::new(file))
}

/// Opens a serial port at 115200 baud, 8N1, with reads that time out.
///
/// # Arguments
///
/// * `port` - The port, such as `COM3` or `\\.\COM12`.
///
/// # Errors
///
/// If the port cannot be opened or configured.
#[cfg(windows)]
fn serial(port: &str) -> Result<Box<dyn Link>> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Devices::Communication::{
        COMMTIMEOUTS, DCB, GetCommState, NOPARITY, ONESTOPBIT, SetCommState, SetCommTimeouts,
    };

    // Ports above COM9 open only by their device path.
    let path = match port.starts_with(r"\\.\") {
        true => port.to_string(),
        false => format!(r"\\.\{port}"),
    };
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    let handle = file.as_raw_handle();
    // SAFETY: comm calls on a handle that `file` keeps open, with sized structs.
    unsafe {
        let mut dcb = DCB {
            DCBlength: std::mem::size_of::<DCB>() as u32,
            ..Default::default()
        };
        if GetCommState(handle, &mut dcb) == 0 {
            return Err(std::io::Error::last_os_error()).context("not a serial port");
        }
        dcb.BaudRate = 115_200;
        dcb.ByteSize = 8;
        dcb.Parity = NOPARITY;
        dcb.StopBits = ONESTOPBIT;
        if SetCommState(handle, &dcb) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // Return what has arrived, or wait up to READ_TIMEOUT for the first byte.
        let timeouts = COMMTIMEOUTS {
            ReadIntervalTimeout: u32::MAX,
            ReadTotalTimeoutMultiplier: u32::MAX,
            ReadTotalTimeoutConstant: READ_TIMEOUT.as_millis() as u32,
            WriteTotalTimeoutMultiplier: 0,
            WriteTotalTimeoutConstant: 0,
        };
        if SetCommTimeouts(handle, &timeouts) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(Box::new(file))
}

/// Bluetooth addresses work on Linux only. Elsewhere the system makes a serial
/// port for a paired printer.
///
/// # Arguments
///
/// * `_addr` - The Bluetooth address.
///
/// # Errors
///
/// Always.
#[cfg(not(target_os = "linux"))]
fn rfcomm(_addr: [u8; 6]) -> Result<Box<dyn Link>> {
    bail!(
        "Bluetooth addresses work on Linux only: pair the printer and pass the serial port the system made for it"
    )
}

/// Serial ports are supported on Unix and Windows.
///
/// # Arguments
///
/// * `_path` - The device.
///
/// # Errors
///
/// Always.
#[cfg(not(any(unix, windows)))]
fn serial(_path: &str) -> Result<Box<dyn Link>> {
    bail!("serial ports are not supported on this system")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_parse() {
        assert_eq!(
            parse_address("AA:bb:0C:dd:EE:01"),
            Some([0xaa, 0xbb, 0x0c, 0xdd, 0xee, 0x01])
        );
        assert_eq!(parse_address("AA:BB:CC:DD:EE"), None);
        assert_eq!(parse_address("/dev/ttyACM0"), None);
        assert!(open("printer").is_err());
    }

    #[test]
    fn serial_ports_are_recognized() {
        assert!(!is_serial("printer"));
        assert!(!is_serial("COMX"));
        if cfg!(windows) {
            assert!(is_serial("COM3"));
            assert!(is_serial("com12"));
            assert!(is_serial(r"\\.\COM12"));
            assert!(!is_serial("/dev/ttyACM0"));
        } else {
            assert!(is_serial("/dev/ttyACM0"));
            assert!(!is_serial("COM3"));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rfcomm_address_matches_bluez() {
        assert_eq!(std::mem::size_of::<SockaddrRc>(), 10);
    }
}
