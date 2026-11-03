use mmc_transport::{BusType, WindowsDeviceInfo};
use serde::Serialize;

use crate::evidence::{Evidence, Evidenced};
use crate::inquiry::Inquiry;

/// Windows' view of the driver bound to the drive. Not the drive's firmware.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WindowsDriverInfo {
    pub name: Option<String>,
    pub version: Option<String>,
    pub provider: Option<String>,
    pub date: Option<String>,
}

/// Everything known about one optical drive's identity, each fact labelled with its source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DriveInfo {
    pub letter: char,
    pub instance_path: Option<String>,
    pub transport: Evidenced<Option<String>>,
    /// What the drive reports about itself (SCSI INQUIRY), including firmware revision.
    pub identity: Evidenced<Option<Inquiry>>,
    /// What Windows reports about the driver. Deliberately separate from `identity`.
    pub windows_driver: Evidenced<Option<WindowsDriverInfo>>,
}

impl DriveInfo {
    /// Combine the results of the INQUIRY and Windows lookups; a failed lookup becomes an
    /// `Unknown` fact carrying the reason instead of aborting the whole report.
    pub fn from_parts(
        letter: char,
        inquiry: Result<Inquiry, String>,
        windows: Result<WindowsDeviceInfo, String>,
    ) -> Self {
        let identity = match inquiry {
            Ok(i) => Evidenced::new(Some(i), Evidence::Advertised, "SCSI INQUIRY via SPTI"),
            Err(e) => Evidenced::new(None, Evidence::Unknown, format!("SCSI INQUIRY failed: {e}")),
        };

        let (instance_path, transport, windows_driver) = match windows {
            Ok(w) => {
                let transport = Evidenced::new(
                    Some(w.bus_type.label()),
                    if w.bus_type == BusType::Unknown {
                        Evidence::Unknown
                    } else {
                        Evidence::Advertised
                    },
                    "Windows storage device descriptor (bus type)",
                );
                let driver = WindowsDriverInfo {
                    name: w.friendly_name,
                    version: w.driver_version,
                    provider: w.driver_provider,
                    date: w.driver_date,
                };
                let has_details =
                    driver.version.is_some() || driver.provider.is_some() || driver.date.is_some();
                let driver = if has_details {
                    Evidenced::new(
                        Some(driver),
                        Evidence::Advertised,
                        "Windows device properties (SetupAPI)",
                    )
                } else {
                    Evidenced::new(
                        None,
                        Evidence::Unknown,
                        "Windows reported no driver details",
                    )
                };
                (w.instance_id, transport, driver)
            }
            Err(e) => (
                None,
                Evidenced::new(
                    None,
                    Evidence::Unknown,
                    format!("Windows lookup failed: {e}"),
                ),
                Evidenced::new(
                    None,
                    Evidence::Unknown,
                    format!("Windows driver lookup failed: {e}"),
                ),
            ),
        };

        Self {
            letter,
            instance_path,
            transport,
            identity,
            windows_driver,
        }
    }
}
