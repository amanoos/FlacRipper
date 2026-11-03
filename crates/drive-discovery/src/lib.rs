//! Drive identification: what an optical drive says about itself.

mod inquiry;

pub use inquiry::{parse_inquiry, read_inquiry, DiscoveryError, Inquiry, ParseError};
