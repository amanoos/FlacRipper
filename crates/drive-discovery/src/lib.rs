//! Drive identification: what an optical drive says about itself.

mod capabilities;
mod drive_info;
mod evidence;
mod features;
mod inquiry;

pub use capabilities::{
    probe_capabilities, Capabilities, Capacity, CommandOutcome, CommandRecord, MediaState,
};
pub use drive_info::{DriveInfo, WindowsDriverInfo};
pub use evidence::{Evidence, Evidenced};
pub use features::{
    parse_cd_capabilities, parse_configuration, CdCapabilities, CdRead, Configuration, Feature,
    Profile,
};
pub use inquiry::{parse_inquiry, read_inquiry, DiscoveryError, Inquiry, ParseError};
