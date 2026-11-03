//! Drive identification: what an optical drive says about itself.

mod drive_info;
mod evidence;
mod inquiry;

pub use drive_info::{DriveInfo, WindowsDriverInfo};
pub use evidence::{Evidence, Evidenced};
pub use inquiry::{parse_inquiry, read_inquiry, DiscoveryError, Inquiry, ParseError};
