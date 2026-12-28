//! The engine behind the `discovery` command line: reading the disc, ripping, looking things up
//! and the whole-disc workflow. It has no command-line parsing and no window; the CLI and the
//! desktop application are both front ends over it.

pub mod accuraterip_cmd;
pub mod album_list;
pub mod auto_cmd;
pub mod cover_cmd;
pub mod cover_store;
pub mod cover_view;
pub mod ctdb_cmd;
pub mod cue_cmd;
pub mod encode_cmd;
pub mod enhance_cmd;
pub mod estimate;
pub mod eta_cmd;
pub mod events;
pub mod export_job;
pub mod ipc;
pub mod jobs;
pub mod live_eta;
pub mod metadata_cmd;
pub mod musicbrainz_cmd;
pub mod names;
pub mod portable;
pub mod probe;
pub mod profile;
pub mod read_test;
pub mod report_cmd;
pub mod rip_activity;
pub mod rip_cmd;
pub mod settings;
pub mod sources;
pub mod subchannel_cmd;
