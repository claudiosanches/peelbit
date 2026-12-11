//! Finds Niimbot printers nearby with a classic Bluetooth inquiry, which is how
//! peelbit connects to them. Linux only, through the kernel's HCI socket, which
//! lets any user run an inquiry and ask for device names.

use anyhow::Result;
use serde::Serialize;

use crate::niimbot::MODELS;

/// A printer that answered the inquiry.
#[derive(Debug, Serialize)]
pub struct Found {
    /// Its classic Bluetooth address, as in `AA:BB:CC:DD:EE:FF`.
    pub address: String,
    /// The name it gave.
    pub name: String,
    /// The model its name starts with.
    pub model: &'static str,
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

/// Runs an inquiry of about ten seconds, then asks each device for its name.
///
/// # Errors
///
/// If there is no Bluetooth adapter, it is off or busy, or this is not Linux.
pub fn scan() -> Result<Scan> {
    let devices = hci::inquire()?;
    let total = devices.len();
    let printers: Vec<Found> = devices
        .into_iter()
        .filter_map(|(address, name)| {
            let model = model_of(&name)?;
            Some(Found {
                address,
                name,
                model,
            })
        })
        .collect();
    Ok(Scan {
        others: total - printers.len(),
        printers,
    })
}

#[cfg(target_os = "linux")]
mod hci {
    //! The kernel's HCI socket interface, as BlueZ's hci.h defines it.

    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, bail};

    /// Protocol number of HCI sockets.
    const BTPROTO_HCI: libc::c_int = 1;
    /// Socket option level for HCI.
    const SOL_HCI: libc::c_int = 0;
    /// Socket option for the event filter.
    const HCI_FILTER: libc::c_int = 2;
    /// `_IOR('H', 210, int)`: list adapters.
    const HCIGETDEVLIST: u32 = 0x8004_48d2;
    /// `_IOR('H', 240, int)`: run an inquiry.
    const HCIINQUIRY: u32 = 0x8004_48f0;
    /// Most adapters the kernel lists.
    const MAX_DEV: usize = 16;
    /// Most devices an inquiry returns.
    const MAX_RSP: usize = 255;
    /// Inquiry length in units of 1.28 seconds.
    const INQUIRY_LENGTH: u8 = 8;
    /// Size of `struct inquiry_info`, which is packed.
    const INFO_SIZE: usize = 14;
    /// Size of `struct hci_inquiry_req`, padded to 2 bytes.
    const REQ_SIZE: usize = 10;
    /// HCI opcode of Remote Name Request: OGF 0x01, OCF 0x0019.
    const NAME_REQUEST: u16 = 0x0419;
    /// Event: a command's status.
    const EVT_CMD_STATUS: u8 = 0x0f;
    /// Event: a remote name request finished.
    const EVT_NAME_COMPLETE: u8 = 0x07;
    /// How long one device may take to give its name.
    const NAME_TIMEOUT: Duration = Duration::from_secs(6);

    /// Opens an HCI socket.
    ///
    /// # Errors
    ///
    /// If the system has no Bluetooth support.
    fn socket() -> Result<OwnedFd> {
        // SAFETY: a plain socket call; the descriptor is owned from here on.
        let fd = unsafe { libc::socket(libc::AF_BLUETOOTH, libc::SOCK_RAW, BTPROTO_HCI) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error()).context("Bluetooth socket");
        }
        // SAFETY: fd is a new, valid descriptor that nothing else owns.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    /// Returns the number of the first adapter that is up.
    ///
    /// # Arguments
    ///
    /// * `sock` - An HCI socket.
    ///
    /// # Errors
    ///
    /// If no adapter is up.
    fn adapter(sock: &OwnedFd) -> Result<u16> {
        // struct hci_dev_list_req: a u16 count, padding, then (u16 id, u32 flags) pairs.
        let mut buf = vec![0u8; 4 + MAX_DEV * 8];
        buf[..2].copy_from_slice(&(MAX_DEV as u16).to_ne_bytes());
        // SAFETY: buf is as large as the count it announces.
        if unsafe { libc::ioctl(sock.as_raw_fd(), HCIGETDEVLIST as _, buf.as_mut_ptr()) } < 0 {
            return Err(std::io::Error::last_os_error()).context("listing Bluetooth adapters");
        }
        let count = u16::from_ne_bytes([buf[0], buf[1]]) as usize;
        for dev in buf[4..].chunks_exact(8).take(count) {
            let flags = u32::from_ne_bytes([dev[4], dev[5], dev[6], dev[7]]);
            if flags & 1 != 0 {
                return Ok(u16::from_ne_bytes([dev[0], dev[1]]));
            }
        }
        bail!("no Bluetooth adapter is on")
    }

    /// Runs an inquiry, then asks each device that answered for its name.
    ///
    /// Returns each device's address and name, or an empty name when it gave none.
    ///
    /// # Errors
    ///
    /// If there is no adapter, it is off, or the inquiry fails.
    pub fn inquire() -> Result<Vec<(String, String)>> {
        let sock = socket()?;
        let dev = adapter(&sock)?;
        let mut buf = vec![0u8; REQ_SIZE + MAX_RSP * INFO_SIZE];
        buf[..2].copy_from_slice(&dev.to_ne_bytes());
        // Flush the kernel's cache of earlier answers, so only devices in range show.
        buf[2..4].copy_from_slice(&1u16.to_ne_bytes());
        // The general inquiry access code, 0x9e8b33, least significant byte first.
        buf[4..7].copy_from_slice(&[0x33, 0x8b, 0x9e]);
        buf[7] = INQUIRY_LENGTH;
        buf[8] = MAX_RSP as u8;
        // SAFETY: buf holds the request and room for MAX_RSP answers.
        if unsafe { libc::ioctl(sock.as_raw_fd(), HCIINQUIRY as _, buf.as_mut_ptr()) } < 0 {
            return Err(std::io::Error::last_os_error()).context("Bluetooth inquiry");
        }
        let count = buf[8] as usize;
        let mut found = Vec::new();
        for info in buf[REQ_SIZE..].chunks_exact(INFO_SIZE).take(count) {
            let bdaddr: [u8; 6] = info[..6].try_into().unwrap();
            let clock = u16::from_le_bytes([info[12], info[13]]);
            let name = remote_name(dev, bdaddr, info[6], clock).unwrap_or_default();
            let address: Vec<String> = bdaddr.iter().rev().map(|b| format!("{b:02X}")).collect();
            found.push((address.join(":"), name));
        }
        Ok(found)
    }

    /// Asks a device for its name.
    ///
    /// # Arguments
    ///
    /// * `dev` - The adapter.
    /// * `bdaddr` - The device's address, least significant byte first.
    /// * `pscan_rep_mode` - Its page scan mode, from the inquiry.
    /// * `clock` - Its clock offset, from the inquiry.
    ///
    /// # Errors
    ///
    /// If the request fails or the device does not answer in time.
    fn remote_name(dev: u16, bdaddr: [u8; 6], pscan_rep_mode: u8, clock: u16) -> Result<String> {
        let sock = socket()?;
        let fd = sock.as_raw_fd();
        // struct sockaddr_hci: family, adapter, channel 0 for raw HCI.
        let mut addr = [0u8; 6];
        addr[..2].copy_from_slice(&(libc::AF_BLUETOOTH as u16).to_ne_bytes());
        addr[2..4].copy_from_slice(&dev.to_ne_bytes());
        // struct hci_filter: packet types, two words of event bits, an opcode.
        let mut filter = [0u8; 16];
        filter[..4].copy_from_slice(&(1u32 << 4).to_ne_bytes());
        let events = (1u32 << EVT_NAME_COMPLETE) | (1u32 << EVT_CMD_STATUS);
        filter[4..8].copy_from_slice(&events.to_ne_bytes());
        let tv = libc::timeval {
            tv_sec: 0,
            tv_usec: 200_000,
        };
        // SAFETY: each pointer and length describes a live local buffer.
        unsafe {
            if libc::bind(fd, addr.as_ptr().cast(), addr.len() as libc::socklen_t) < 0
                || libc::setsockopt(fd, SOL_HCI, HCI_FILTER, filter.as_ptr().cast(), 16) < 0
                || libc::setsockopt(
                    fd,
                    libc::SOL_SOCKET,
                    libc::SO_RCVTIMEO,
                    (&tv as *const libc::timeval).cast(),
                    std::mem::size_of::<libc::timeval>() as libc::socklen_t,
                ) < 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        // A command packet: type 1, opcode, length, then the parameters.
        let mut cmd = vec![0x01];
        cmd.extend(NAME_REQUEST.to_le_bytes());
        cmd.push(10);
        cmd.extend(bdaddr);
        cmd.extend([pscan_rep_mode, 0]);
        cmd.extend((clock | 0x8000).to_le_bytes());
        // SAFETY: cmd is a live buffer of the given length.
        if unsafe { libc::write(fd, cmd.as_ptr().cast(), cmd.len()) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let deadline = Instant::now() + NAME_TIMEOUT;
        let mut event = [0u8; 260];
        while Instant::now() < deadline {
            // SAFETY: event is a live buffer of the given length.
            let n = unsafe { libc::read(fd, event.as_mut_ptr().cast(), event.len()) };
            if n < 3 {
                continue;
            }
            let params = &event[3..n as usize];
            match event[1] {
                EVT_CMD_STATUS
                    if params.get(2..4) == Some(&NAME_REQUEST.to_le_bytes()) && params[0] != 0 =>
                {
                    bail!("name request refused")
                }
                EVT_NAME_COMPLETE if params.get(1..7) == Some(&bdaddr) => {
                    if params[0] != 0 {
                        bail!("no name");
                    }
                    let name = &params[7..];
                    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
                    return Ok(String::from_utf8_lossy(&name[..end]).into_owned());
                }
                _ => {}
            }
        }
        bail!("no name in time")
    }
}

#[cfg(not(target_os = "linux"))]
mod hci {
    //! Inquiries need the Linux HCI socket.

    use anyhow::{Result, bail};

    /// Fails: scanning works on Linux only.
    ///
    /// # Errors
    ///
    /// Always.
    pub fn inquire() -> Result<Vec<(String, String)>> {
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
