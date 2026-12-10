//! Byte links to a printer: Bluetooth serial (RFCOMM) or a USB serial device.

use std::io::{Read, Write};
use std::time::Duration;

use anyhow::{Context, Result, bail};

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
///   `bt:` prefix, or a serial device path such as `/dev/ttyACM0`.
///
/// # Errors
///
/// If the device cannot be reached, or this platform has no support for it.
pub fn open(device: &str) -> Result<Box<dyn Link>> {
    let address = device.strip_prefix("bt:").unwrap_or(device);
    if let Some(addr) = parse_address(address) {
        return rfcomm(addr).with_context(|| format!("connecting to {address} over Bluetooth"));
    }
    if device.starts_with('/') {
        return serial(device).with_context(|| format!("opening {device}"));
    }
    bail!("{device:?} is neither a Bluetooth address nor a device path")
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
/// * `path` - The device, such as `/dev/ttyACM0`.
///
/// # Errors
///
/// If the device cannot be opened or configured.
#[cfg(target_os = "linux")]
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

/// Bluetooth printing is only written for Linux so far.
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
    bail!("printing over Bluetooth is only supported on Linux")
}

/// Serial printing is only written for Linux so far.
///
/// # Arguments
///
/// * `_path` - The device.
///
/// # Errors
///
/// Always.
#[cfg(not(target_os = "linux"))]
fn serial(_path: &str) -> Result<Box<dyn Link>> {
    bail!("printing over a serial device is only supported on Linux")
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

    #[cfg(target_os = "linux")]
    #[test]
    fn rfcomm_address_matches_bluez() {
        assert_eq!(std::mem::size_of::<SockaddrRc>(), 10);
    }
}
