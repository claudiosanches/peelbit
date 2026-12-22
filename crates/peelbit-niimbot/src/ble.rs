//! Bluetooth Low Energy (GATT) link and BlueZ discovery on Linux, over the
//! system D-Bus.

#[cfg(target_os = "linux")]
mod linux {
    //! BlueZ D-Bus client for Niimbot GATT printers and Bluetooth discovery.

    use std::collections::HashMap;
    use std::io::{self, Read, Write};
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, anyhow, bail};
    use zbus::proxy::{Builder, CacheProperties};
    use zbus::{
        Connection, ObjectPath, OwnedFd as ZbusFd, OwnedObjectPath, OwnedVariant, Proxy, Variant,
    };

    use crate::link::Link;

    /// Niimbot BLE GATT service UUID.
    pub const SERVICE_UUID: &str = "e7810a71-73ae-499d-8c15-faa9aef0c3f2";
    /// Niimbot BLE GATT characteristic UUID for both commands and replies.
    const CHAR_UUID: &str = "bef8d6c9-9c21-4c9e-b632-bd58c1009f9f";
    /// Classic Bluetooth Serial Port Profile UUID.
    const SPP_UUID: &str = "00001101-0000-1000-8000-00805f9b34fb";
    /// How long a BLE read waits before returning a timeout.
    const READ_TIMEOUT: Duration = Duration::from_millis(100);
    /// Minimum pause between BLE write-without-response packets so the printer
    /// does not drop rows during a burst.
    const WRITE_INTERVAL: Duration = Duration::from_millis(10);
    /// How long to wait for BlueZ to find an uncached device before connecting.
    const FIND_TIMEOUT: Duration = Duration::from_secs(6);
    /// How long to wait for BlueZ to resolve GATT services after connecting.
    const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);

    /// BlueZ ObjectManager tree: object path -> interface name -> property map.
    type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

    /// A Bluetooth device reported by BlueZ.
    pub struct Device {
        /// Its Bluetooth address, as in `AA:BB:CC:DD:EE:FF`.
        pub address: String,
        /// The name it advertised, if any.
        pub name: String,
        /// Whether it exposes the Niimbot BLE GATT service or classic SPP.
        pub transport: &'static str,
    }

    /// A BLE link backed by BlueZ's `AcquireNotify` and `AcquireWrite` sockets.
    struct BleLink {
        /// Incoming notifications from the printer.
        notify: OwnedFd,
        /// Outgoing writes to the printer.
        write: OwnedFd,
        /// Maximum payload bytes per GATT write.
        mtu: usize,
        /// When the last write was sent, for pacing write-without-response packets.
        last_write: Option<Instant>,
        /// Keeps the D-Bus connection alive while the sockets are open.
        _conn: Connection,
    }

    impl Read for BleLink {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut pfd = libc::pollfd {
                fd: self.notify.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: pfd points to a single valid pollfd struct.
            let ready = unsafe { libc::poll(&mut pfd, 1, READ_TIMEOUT.as_millis() as libc::c_int) };
            if ready < 0 {
                return Err(io::Error::last_os_error());
            }
            if ready == 0 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            // SAFETY: buf is a valid writable slice and notify is an open descriptor.
            let n =
                unsafe { libc::read(self.notify.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            Ok(n as usize)
        }
    }

    impl Write for BleLink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            if let Some(prev) = self.last_write {
                let elapsed = prev.elapsed();
                if elapsed < WRITE_INTERVAL {
                    std::thread::sleep(WRITE_INTERVAL - elapsed);
                }
            }
            let chunk = &buf[..buf.len().min(self.mtu)];
            // SAFETY: chunk is a valid readable slice and write is an open descriptor.
            let n =
                unsafe { libc::write(self.write.as_raw_fd(), chunk.as_ptr().cast(), chunk.len()) };
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            self.last_write = Some(Instant::now());
            Ok(n as usize)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Reads all BlueZ objects from the system bus.
    ///
    /// # Arguments
    ///
    /// * `conn` - Open system D-Bus connection.
    ///
    /// # Errors
    ///
    /// If BlueZ is not running or rejects the request.
    async fn objects(conn: &Connection) -> Result<Objects> {
        let proxy =
            Proxy::new(conn, "org.bluez", "/", "org.freedesktop.DBus.ObjectManager").await?;
        proxy
            .call("GetManagedObjects", &())
            .await
            .context("querying BlueZ")
    }

    /// Returns a string property from a BlueZ interface map.
    ///
    /// # Arguments
    ///
    /// * `props` - Interface properties.
    /// * `key` - Property name.
    fn prop_str(props: &HashMap<String, OwnedVariant>, key: &str) -> Option<String> {
        props
            .get(key)
            .and_then(|v| <&str>::try_from(v).ok())
            .map(str::to_owned)
    }

    /// Returns a boolean property from a BlueZ interface map.
    ///
    /// # Arguments
    ///
    /// * `props` - Interface properties.
    /// * `key` - Property name.
    fn prop_bool(props: &HashMap<String, OwnedVariant>, key: &str) -> bool {
        props
            .get(key)
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(false)
    }

    /// Returns a string list property from a BlueZ interface map.
    ///
    /// # Arguments
    ///
    /// * `props` - Interface properties.
    /// * `key` - Property name.
    fn prop_strings(props: &HashMap<String, OwnedVariant>, key: &str) -> Vec<String> {
        props
            .get(key)
            .and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())
            .unwrap_or_default()
    }

    /// Returns true if a UUID list contains the target UUID (case-insensitive).
    ///
    /// # Arguments
    ///
    /// * `uuids` - UUIDs reported by BlueZ.
    /// * `want` - Target UUID in lowercase.
    fn has_uuid(uuids: &[String], want: &str) -> bool {
        uuids.iter().any(|u| u.eq_ignore_ascii_case(want))
    }

    /// Finds the object path of the first powered Bluetooth adapter.
    ///
    /// # Arguments
    ///
    /// * `objs` - BlueZ managed objects.
    ///
    /// # Errors
    ///
    /// If no Bluetooth adapter is powered on.
    fn powered_adapter(objs: &Objects) -> Result<OwnedObjectPath> {
        objs.iter()
            .find_map(|(path, ifaces)| {
                let adapter = ifaces.get("org.bluez.Adapter1")?;
                prop_bool(adapter, "Powered").then(|| path.clone())
            })
            .ok_or_else(|| anyhow!("no Bluetooth adapter is on"))
    }

    /// Finds a BlueZ device object path by its Bluetooth address.
    ///
    /// # Arguments
    ///
    /// * `objs` - BlueZ managed objects.
    /// * `address` - Bluetooth address, case-insensitive.
    fn find_device(objs: &Objects, address: &str) -> Option<OwnedObjectPath> {
        objs.iter().find_map(|(path, ifaces)| {
            let dev = ifaces.get("org.bluez.Device1")?;
            let addr = prop_str(dev, "Address")?;
            addr.eq_ignore_ascii_case(address).then(|| path.clone())
        })
    }

    /// Starts BlueZ discovery on an adapter, returning true if we started it.
    ///
    /// # Arguments
    ///
    /// * `adapter` - Proxy for `org.bluez.Adapter1`.
    ///
    /// # Errors
    ///
    /// If discovery fails for a reason other than already being in progress.
    async fn start_discovery(adapter: &Proxy<'_>) -> Result<bool> {
        match adapter.call::<_, _, ()>("StartDiscovery", &()).await {
            Ok(()) => Ok(true),
            Err(zbus::Error::MethodError(name, ..))
                if name.as_str() == "org.bluez.Error.InProgress" =>
            {
                Ok(false)
            }
            Err(e) => Err(e).context("starting Bluetooth discovery"),
        }
    }

    /// Checks whether BlueZ already knows this address as a BLE Niimbot printer.
    ///
    /// # Arguments
    ///
    /// * `address` - Bluetooth address, as in `AA:BB:CC:DD:EE:FF`.
    pub fn is_ble_device(address: &str) -> bool {
        zbus::block_on(async {
            let Ok(conn) = Connection::system().await else {
                return false;
            };
            let Ok(objs) = objects(&conn).await else {
                return false;
            };
            let Some(path) = find_device(&objs, address) else {
                return false;
            };
            let Some(dev) = objs.get(&path).and_then(|i| i.get("org.bluez.Device1")) else {
                return false;
            };
            let uuids = prop_strings(dev, "UUIDs");
            has_uuid(&uuids, SERVICE_UUID) && !has_uuid(&uuids, SPP_UUID)
        })
    }

    /// Finds the Niimbot GATT data characteristic under a connected device.
    ///
    /// # Arguments
    ///
    /// * `objs` - BlueZ managed objects.
    /// * `device_path` - Object path of the `org.bluez.Device1`.
    fn find_characteristic(objs: &Objects, device_path: &str) -> Option<OwnedObjectPath> {
        let prefix = format!("{device_path}/");
        // Collect services matching the Niimbot UUID.
        let services: Vec<String> = objs
            .iter()
            .filter_map(|(path, ifaces)| {
                if !path.as_str().starts_with(&prefix) {
                    return None;
                }
                let svc = ifaces.get("org.bluez.GattService1")?;
                let uuid = prop_str(svc, "UUID")?;
                uuid.eq_ignore_ascii_case(SERVICE_UUID)
                    .then(|| path.as_str().to_owned())
            })
            .collect();

        // Prefer the standard Niimbot characteristic UUID.
        let mut fallback = None;
        for (path, ifaces) in objs {
            if !path.as_str().starts_with(&prefix) {
                continue;
            }
            let Some(ch) = ifaces.get("org.bluez.GattCharacteristic1") else {
                continue;
            };
            let uuid = prop_str(ch, "UUID").unwrap_or_default();
            if uuid.eq_ignore_ascii_case(CHAR_UUID) {
                return Some(path.clone());
            }
            let service = ch
                .get("Service")
                .and_then(|v| <&ObjectPath<'_>>::try_from(v).ok())
                .map(|p| p.as_str().to_owned())
                .unwrap_or_default();
            if services.contains(&service) {
                let flags = prop_strings(ch, "Flags");
                let can_notify = flags.iter().any(|f| f == "notify");
                let can_write = flags
                    .iter()
                    .any(|f| f == "write-without-response" || f == "write");
                if can_notify && can_write && fallback.is_none() {
                    fallback = Some(path.clone());
                }
            }
        }
        fallback
    }

    /// Connects to a Niimbot printer over Bluetooth Low Energy via BlueZ.
    ///
    /// # Arguments
    ///
    /// * `address` - Bluetooth address, as in `AA:BB:CC:DD:EE:FF`.
    ///
    /// # Errors
    ///
    /// If BlueZ cannot find the device, connect to it, or acquire its GATT characteristic.
    pub fn open(address: &str) -> Result<Box<dyn Link>> {
        zbus::block_on(async {
            let conn = Connection::system()
                .await
                .context("connecting to system D-Bus")?;
            let mut objs = objects(&conn).await?;
            let dev_path = match find_device(&objs, address) {
                Some(path) => path,
                None => {
                    let adapter_path = powered_adapter(&objs)?;
                    let adapter = Proxy::new(
                        &conn,
                        "org.bluez",
                        adapter_path.as_str(),
                        "org.bluez.Adapter1",
                    )
                    .await?;
                    let started = start_discovery(&adapter).await?;
                    let deadline = Instant::now() + FIND_TIMEOUT;
                    let mut found = None;
                    while Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(250));
                        objs = objects(&conn).await?;
                        if let Some(path) = find_device(&objs, address) {
                            found = Some(path);
                            break;
                        }
                    }
                    if started {
                        let _ = adapter.call::<_, _, ()>("StopDiscovery", &()).await;
                    }
                    found.ok_or_else(|| anyhow!("Bluetooth device {address} not found"))?
                }
            };

            // Without a property cache: the wait below blocks the thread, so a
            // cached ServicesResolved would never see BlueZ's change signal and
            // stay false until the timeout.
            let dev_proxy = Builder::<Proxy<'_>>::new(&conn)
                .destination("org.bluez")
                .path(dev_path.as_str())
                .interface("org.bluez.Device1")
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            let connected: bool = dev_proxy
                .get_property("Connected")
                .await
                .context("reading Bluetooth connection state")?;
            if !connected {
                dev_proxy.call::<_, _, ()>("Connect", &()).await?;
            }

            let deadline = Instant::now() + RESOLVE_TIMEOUT;
            loop {
                let resolved: bool = dev_proxy
                    .get_property("ServicesResolved")
                    .await
                    .unwrap_or(false);
                if resolved {
                    break;
                }
                if Instant::now() >= deadline {
                    bail!("timed out waiting for GATT services on {address}");
                }
                std::thread::sleep(Duration::from_millis(100));
            }

            let objs = objects(&conn).await?;
            let char_path = find_characteristic(&objs, dev_path.as_str())
                .ok_or_else(|| anyhow!("no Niimbot BLE service found on {address}"))?;
            let char_proxy = Proxy::new(
                &conn,
                "org.bluez",
                char_path.as_str(),
                "org.bluez.GattCharacteristic1",
            )
            .await?;
            let empty: HashMap<&str, Variant<'_>> = HashMap::new();
            let (notify_fd, _notify_mtu): (ZbusFd, u16) = char_proxy
                .call("AcquireNotify", &(&empty,))
                .await
                .context("acquiring BLE notifications")?;
            let (write_fd, write_mtu): (ZbusFd, u16) = char_proxy
                .call("AcquireWrite", &(&empty,))
                .await
                .context("acquiring BLE write channel")?;

            Ok(Box::new(BleLink {
                notify: OwnedFd::from(notify_fd),
                write: OwnedFd::from(write_fd),
                mtu: usize::from(write_mtu).max(20),
                last_write: None,
                _conn: conn,
            }) as Box<dyn Link>)
        })
    }

    /// Runs a BlueZ discovery scan and lists nearby or connected devices.
    ///
    /// # Arguments
    ///
    /// * `duration` - How long to scan.
    ///
    /// # Errors
    ///
    /// If BlueZ is unavailable or no adapter is powered on.
    pub fn discover(duration: Duration) -> Result<Vec<Device>> {
        zbus::block_on(async {
            let conn = Connection::system()
                .await
                .context("connecting to system D-Bus")?;
            let objs = objects(&conn).await?;
            let adapter_path = powered_adapter(&objs)?;
            let adapter = Proxy::new(
                &conn,
                "org.bluez",
                adapter_path.as_str(),
                "org.bluez.Adapter1",
            )
            .await?;
            let started = start_discovery(&adapter).await?;
            std::thread::sleep(duration);
            if started {
                let _ = adapter.call::<_, _, ()>("StopDiscovery", &()).await;
            }

            let objs = objects(&conn).await?;
            let mut found = Vec::new();
            for ifaces in objs.values() {
                let Some(dev) = ifaces.get("org.bluez.Device1") else {
                    continue;
                };
                let connected = prop_bool(dev, "Connected");
                let seen = dev.contains_key("RSSI");
                if !connected && !seen {
                    continue;
                }
                let Some(address) = prop_str(dev, "Address") else {
                    continue;
                };
                let name = prop_str(dev, "Name")
                    .or_else(|| prop_str(dev, "Alias"))
                    .unwrap_or_default();
                let uuids = prop_strings(dev, "UUIDs");
                let transport = if has_uuid(&uuids, SERVICE_UUID) {
                    "ble"
                } else if has_uuid(&uuids, SPP_UUID) {
                    "classic"
                } else {
                    "bluetooth"
                };
                found.push(Device {
                    address,
                    name,
                    transport,
                });
            }
            found.sort_by(|a, b| a.address.cmp(&b.address));
            Ok(found)
        })
    }
}

#[cfg(not(target_os = "linux"))]
mod linux {
    //! BLE over BlueZ is Linux only.

    use anyhow::{Result, bail};

    use crate::link::Link;

    /// Always false outside Linux.
    ///
    /// # Arguments
    ///
    /// * `_address` - Bluetooth address.
    pub fn is_ble_device(_address: &str) -> bool {
        false
    }

    /// Fails: BLE connections work on Linux only.
    ///
    /// # Arguments
    ///
    /// * `_address` - Bluetooth address.
    ///
    /// # Errors
    ///
    /// Always.
    pub fn open(_address: &str) -> Result<Box<dyn Link>> {
        bail!(
            "Bluetooth addresses work on Linux only: pair the printer and pass the serial port the system made for it"
        )
    }
}

#[cfg(target_os = "linux")]
pub use linux::{Device, discover};
pub use linux::{is_ble_device, open};
