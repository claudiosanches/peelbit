//! Niimbot thermal label printer driver: protocol, Bluetooth RFCOMM, BlueZ BLE,
//! serial ports and device discovery.

pub mod ble;
pub mod link;
pub mod protocol;
pub mod scan;

pub use peelbit_protocol::{
    Bitmap, Capabilities, Feed, FoundPrinter, Link, Paper, PrinterDriver, PrinterInfo, Roll,
    ScanResult, Stopped, to_head,
};
pub use protocol::{MODELS, Model, Packet, Printer, Task, model};
