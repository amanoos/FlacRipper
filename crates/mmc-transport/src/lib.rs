//! Read-only SCSI/MMC transport abstraction for optical drives.
//!
//! Commands can only be built through the typed [`Cdb`] constructors, and every
//! transport rejects opcodes outside the [`allowlist`], so this crate cannot be
//! used to write, erase, format, eject or update firmware.

pub mod allowlist;
mod cancel;
mod cdb;
#[cfg(windows)]
mod console;
mod fake;
mod sense;
#[cfg(windows)]
mod spti;
mod transport;
#[cfg(windows)]
mod windows_info;

pub use cancel::CancelToken;
pub use cdb::Cdb;
#[cfg(windows)]
pub use console::cancel_on_ctrl_c;
pub use fake::{FakeTransport, Reply};
pub use sense::{Sense, SenseError};
#[cfg(windows)]
pub use spti::{device_path, is_elevated, SptiTransport};
pub use transport::{Command, CommandFailure, Response, Transport, TransportError};
#[cfg(windows)]
pub use windows_info::{
    optical_drive_letters, windows_device_info, windows_version, BusType, WindowsDeviceInfo,
};
