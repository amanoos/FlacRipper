//! Drive identification: what an optical drive says about itself.

mod capabilities;
mod cdtext;
mod disc;
mod drive_info;
mod evidence;
mod features;
mod inquiry;
mod toc;

pub use capabilities::{
    probe_capabilities, Capabilities, Capacity, CommandOutcome, CommandRecord, MediaState,
};
pub use cdtext::{parse_cd_text, CdText, CdTextTrack};
pub use disc::{probe_disc, probe_toc, DiscInfo, TocInfo};
pub use drive_info::{DriveInfo, WindowsDriverInfo};
pub use evidence::{Evidence, Evidenced};
pub use features::{
    parse_cd_capabilities, parse_configuration, CdCapabilities, CdRead, Configuration, Feature,
    Profile,
};
pub use inquiry::{parse_inquiry, read_inquiry, DiscoveryError, Inquiry, ParseError};
pub use toc::{format_length, lba_to_msf, parse_toc, Toc, TocTrack};
