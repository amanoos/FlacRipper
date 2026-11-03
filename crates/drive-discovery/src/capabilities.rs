use std::time::Instant;

use mmc_transport::{CancelToken, Cdb, Command, Response, Transport};
use serde::Serialize;

use crate::evidence::{Evidence, Evidenced};
use crate::features::{parse_cd_capabilities, parse_configuration, CdCapabilities, Configuration};
use crate::inquiry::serialize_hex;

const TIMEOUT_MS: u32 = 10_000;
const CONFIG_ALLOC: usize = 8192;
const MODE_SENSE_ALLOC: usize = 256;
const CD_CAPABILITIES_PAGE: u8 = 0x2A;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Capacity {
    pub last_lba: u32,
    pub block_len: u32,
}

/// Whether a disc is in the drive, from TEST UNIT READY and READ CAPACITY.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MediaState {
    Present { capacity: Option<Capacity> },
    NoMedia,
    NotReady { key_name: String, asc: u8, ascq: u8 },
    Unknown { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum CommandOutcome {
    Ok {
        bytes: usize,
    },
    CheckCondition {
        key: u8,
        asc: u8,
        ascq: u8,
        key_name: String,
        #[serde(serialize_with = "serialize_hex")]
        raw: Vec<u8>,
    },
    /// The command never completed normally (timeout, cancel, I/O error, status without sense).
    TransportError {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandRecord {
    pub command: String,
    pub outcome: CommandOutcome,
    /// Wall-clock time the command took, including a timeout or failure.
    pub duration_ms: u64,
}

impl CommandRecord {
    pub fn is_failure(&self) -> bool {
        !matches!(self.outcome, CommandOutcome::Ok { .. })
    }
}

/// What the drive advertises, plus a record of every command sent to find out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    pub media: Evidenced<MediaState>,
    pub configuration: Evidenced<Option<Configuration>>,
    pub cd_capabilities: Evidenced<Option<CdCapabilities>>,
    pub command_log: Vec<CommandRecord>,
}

/// Send one command, log how it went, and return its data or a one-line failure reason.
pub(crate) fn run<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    log: &mut Vec<CommandRecord>,
    name: &str,
    cdb: Cdb,
    alloc_len: usize,
) -> Result<Vec<u8>, String> {
    let cmd = Command::new(cdb, alloc_len, TIMEOUT_MS);
    let started = Instant::now();
    let (outcome, result) = match transport.execute(&cmd, cancel) {
        Err(e) => {
            let message = e.to_string();
            (
                CommandOutcome::TransportError {
                    message: message.clone(),
                },
                Err(format!("{name} failed: {message}")),
            )
        }
        Ok(resp) => classify(name, resp),
    };
    log.push(CommandRecord {
        command: name.to_string(),
        outcome,
        duration_ms: started.elapsed().as_millis() as u64,
    });
    result
}

fn classify(name: &str, resp: Response) -> (CommandOutcome, Result<Vec<u8>, String>) {
    if resp.is_good() {
        let bytes = resp.data.len();
        return (CommandOutcome::Ok { bytes }, Ok(resp.data));
    }
    match resp.sense {
        Some(s) => {
            let reason = format!(
                "{name} failed: {} (ASC/ASCQ {:02X}/{:02X})",
                s.key_name(),
                s.asc,
                s.ascq
            );
            (
                CommandOutcome::CheckCondition {
                    key: s.key,
                    asc: s.asc,
                    ascq: s.ascq,
                    key_name: s.key_name(),
                    raw: s.raw,
                },
                Err(reason),
            )
        }
        None => {
            let message = format!("SCSI status {:#04x} without sense data", resp.scsi_status);
            (
                CommandOutcome::TransportError {
                    message: message.clone(),
                },
                Err(format!("{name} failed: {message}")),
            )
        }
    }
}

/// Ask the drive what it advertises. A command that fails or returns unusable data becomes an
/// `Unknown` fact with the reason, and the remaining probes still run.
pub fn probe_capabilities<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
) -> Capabilities {
    let mut log = Vec::new();

    let media = probe_media(transport, cancel, &mut log);

    let configuration = match run(
        transport,
        cancel,
        &mut log,
        "GET CONFIGURATION",
        Cdb::get_configuration(0, CONFIG_ALLOC as u16),
        CONFIG_ALLOC,
    )
    .and_then(|data| {
        parse_configuration(&data)
            .map_err(|e| format!("GET CONFIGURATION response could not be parsed: {e}"))
    }) {
        Ok(cfg) => Evidenced::new(Some(cfg), Evidence::Advertised, "GET CONFIGURATION"),
        Err(reason) => Evidenced::new(None, Evidence::Unknown, reason),
    };

    let cd_capabilities = match run(
        transport,
        cancel,
        &mut log,
        "MODE SENSE(10) page 0x2A",
        Cdb::mode_sense10(CD_CAPABILITIES_PAGE, MODE_SENSE_ALLOC as u16),
        MODE_SENSE_ALLOC,
    )
    .and_then(|data| {
        parse_cd_capabilities(&data)
            .map_err(|e| format!("MODE SENSE page 0x2A could not be parsed: {e}"))
    }) {
        Ok(caps) => Evidenced::new(
            Some(caps),
            Evidence::Advertised,
            "MODE SENSE(10) page 0x2A (CD capabilities)",
        ),
        Err(reason) => Evidenced::new(None, Evidence::Unknown, reason),
    };

    Capabilities {
        media,
        configuration,
        cd_capabilities,
        command_log: log,
    }
}

fn probe_media<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    log: &mut Vec<CommandRecord>,
) -> Evidenced<MediaState> {
    const SOURCE: &str = "TEST UNIT READY / READ CAPACITY(10)";
    let tur = Command::new(Cdb::test_unit_ready(), 0, TIMEOUT_MS);
    let started = Instant::now();
    let state = match transport.execute(&tur, cancel) {
        Err(e) => {
            let reason = format!("TEST UNIT READY failed: {e}");
            log.push(CommandRecord {
                command: "TEST UNIT READY".into(),
                outcome: CommandOutcome::TransportError {
                    message: e.to_string(),
                },
                duration_ms: started.elapsed().as_millis() as u64,
            });
            MediaState::Unknown { reason }
        }
        Ok(resp) => {
            let sense = resp.sense.clone();
            let (outcome, result) = classify("TEST UNIT READY", resp);
            log.push(CommandRecord {
                command: "TEST UNIT READY".into(),
                outcome,
                duration_ms: started.elapsed().as_millis() as u64,
            });
            match (result, sense) {
                (Ok(_), _) => MediaState::Present {
                    capacity: read_capacity(transport, cancel, log),
                },
                (Err(_), Some(s)) if s.is_no_media() => MediaState::NoMedia,
                (Err(_), Some(s)) => MediaState::NotReady {
                    key_name: s.key_name(),
                    asc: s.asc,
                    ascq: s.ascq,
                },
                (Err(reason), None) => MediaState::Unknown { reason },
            }
        }
    };
    let evidence = if matches!(state, MediaState::Unknown { .. }) {
        Evidence::Unknown
    } else {
        Evidence::Advertised
    };
    Evidenced::new(state, evidence, SOURCE)
}

fn read_capacity<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    log: &mut Vec<CommandRecord>,
) -> Option<Capacity> {
    let data = run(
        transport,
        cancel,
        log,
        "READ CAPACITY(10)",
        Cdb::read_capacity10(),
        8,
    )
    .ok()?;
    let bytes: [u8; 8] = data.get(..8)?.try_into().ok()?;
    Some(Capacity {
        last_lba: u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        block_len: u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
    })
}
