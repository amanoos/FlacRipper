use std::error::Error;

use drive_discovery::{
    probe_capabilities, read_inquiry, Capabilities, CommandOutcome, DriveInfo, MediaState,
};
use mmc_transport::{
    is_elevated, optical_drive_letters, windows_device_info, CancelToken, SptiTransport,
};

/// Accept `G`, `g`, `G:` and `g:`; return the upper-case letter.
pub fn parse_drive(s: &str) -> Result<char, String> {
    let letter = s.strip_suffix(':').unwrap_or(s);
    let mut chars = letter.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => Ok(c.to_ascii_uppercase()),
        _ => Err(format!("{s:?} is not a drive letter such as G:")),
    }
}

fn inquiry_type(i: &drive_discovery::Inquiry) -> &'static str {
    if i.is_optical() {
        "CD/DVD"
    } else {
        "not an optical device"
    }
}

/// One drive's report. The drive's own answers and Windows' answers are separate sections.
pub fn render_drive(info: &DriveInfo, elevated: bool) -> String {
    let mut out = format!("Drive {}:\n", info.letter);

    out.push_str("  SCSI INQUIRY (device-reported)\n");
    match &info.identity.value {
        Some(i) => out.push_str(&format!(
            "    Vendor:   {}\n    Product:  {}\n    Revision: {}\n    Type:     {} ({:#04x})\n",
            i.vendor,
            i.product,
            i.revision,
            inquiry_type(i),
            i.peripheral_device_type
        )),
        None => out.push_str(&format!("    unknown ({})\n", info.identity.source)),
    }

    out.push_str("  Windows driver (system-reported)\n");
    match &info.windows_driver.value {
        Some(d) => {
            let field = |v: &Option<String>| v.clone().unwrap_or_else(|| "unknown".into());
            out.push_str(&format!(
                "    Device:   {}\n    Version:  {}\n    Provider: {}\n    Date:     {}\n",
                field(&d.name),
                field(&d.version),
                field(&d.provider),
                field(&d.date)
            ));
        }
        None => out.push_str(&format!("    unknown ({})\n", info.windows_driver.source)),
    }

    out.push_str("  Connection (system-reported)\n");
    match &info.transport.value {
        Some(t) => out.push_str(&format!("    Transport: {t}\n")),
        None => out.push_str(&format!("    unknown ({})\n", info.transport.source)),
    }
    if let Some(path) = &info.instance_path {
        out.push_str(&format!("    Instance:  {path}\n"));
    }

    out.push_str(&format!(
        "  Elevated: {}\n",
        if elevated { "yes" } else { "no" }
    ));
    out
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}

/// What the drive reports about its media and abilities. Nothing here has been tested yet:
/// "advertised" means the drive said so, not that the behavior was demonstrated.
pub fn render_capabilities(caps: &Capabilities) -> String {
    let mut out = String::from("  Media (drive-reported)\n");
    match &caps.media.value {
        MediaState::Present { capacity: Some(c) } => out.push_str(&format!(
            "    State: present (last LBA {}, block {} bytes)\n",
            c.last_lba, c.block_len
        )),
        MediaState::Present { capacity: None } => {
            out.push_str("    State: present (capacity not reported)\n")
        }
        MediaState::NoMedia => out.push_str("    State: no media (medium not present)\n"),
        MediaState::NotReady {
            key_name,
            asc,
            ascq,
        } => out.push_str(&format!(
            "    State: not ready ({key_name}, ASC/ASCQ {asc:02X}/{ascq:02X})\n"
        )),
        MediaState::Unknown { reason } => out.push_str(&format!("    State: unknown ({reason})\n")),
    }

    out.push_str("  Features (advertised by drive)\n");
    match &caps.configuration.value {
        Some(cfg) => {
            out.push_str(&format!(
                "    Current profile: {} ({:#06x})\n",
                cfg.current_profile_name(),
                cfg.current_profile
            ));
            let profiles: Vec<String> = cfg
                .profiles
                .iter()
                .map(|p| format!("{}{}", p.name(), if p.current { "*" } else { "" }))
                .collect();
            out.push_str(&format!("    Profiles: {}\n", profiles.join(", ")));
            let names: Vec<String> = cfg.features.iter().map(|f| f.name()).collect();
            out.push_str(&format!("    Feature list: {}\n", names.join(", ")));
            match cfg.cd_read() {
                Some(r) => out.push_str(&format!(
                    "    CD Read: C2 flags: {}, CD-Text: {}, digital audio play: {}\n",
                    yes_no(r.c2_flags),
                    yes_no(r.cd_text),
                    yes_no(r.digital_audio_play)
                )),
                None => out.push_str("    CD Read: not listed by drive\n"),
            }
            if !cfg.complete {
                out.push_str("    (response was cut short; feature list may be incomplete)\n");
            }
        }
        None => out.push_str(&format!("    unknown ({})\n", caps.configuration.source)),
    }

    out.push_str("  CD capabilities (advertised by drive, MODE SENSE page 2A)\n");
    match &caps.cd_capabilities.value {
        Some(c) => out.push_str(&format!(
            "    CD-DA commands: {}\n    CD-DA stream accurate: {}\n    C2 pointers: {}\n    Audio play: {}, multi-session: {}\n",
            yes_no(c.cdda_commands_supported),
            yes_no(c.cdda_stream_accurate),
            yes_no(c.c2_pointers_supported),
            yes_no(c.audio_play),
            yes_no(c.multi_session)
        )),
        None => out.push_str(&format!("    unknown ({})\n", caps.cd_capabilities.source)),
    }

    let failed: Vec<_> = caps.command_log.iter().filter(|r| r.is_failure()).collect();
    if !failed.is_empty() {
        out.push_str("  Commands that failed\n");
        for r in failed {
            let why = match &r.outcome {
                CommandOutcome::CheckCondition {
                    key_name,
                    asc,
                    ascq,
                    ..
                } => format!("{key_name}, ASC/ASCQ {asc:02X}/{ascq:02X}"),
                CommandOutcome::TransportError { message } => message.clone(),
                CommandOutcome::Ok { .. } => continue,
            };
            out.push_str(&format!("    {}: {why}\n", r.command));
        }
    }
    out
}

/// Probe one drive. Returns whether the drive answered SCSI commands.
fn probe_one(letter: char, elevated: bool) -> bool {
    let windows = windows_device_info(letter).map_err(|e| e.to_string());
    let cancel = CancelToken::new();
    let (inquiry, capabilities) = match SptiTransport::open(letter) {
        Ok(transport) => (
            read_inquiry(&transport, &cancel).map_err(|e| e.to_string()),
            Some(probe_capabilities(&transport, &cancel)),
        ),
        Err(e) => (Err(e.to_string()), None),
    };
    let reachable = inquiry.is_ok();
    let info = DriveInfo::from_parts(letter, inquiry, windows);
    print!("{}", render_drive(&info, elevated));
    match capabilities {
        Some(caps) => print!("{}", render_capabilities(&caps)),
        None => println!("  Capabilities: unknown (drive could not be opened)"),
    }
    reachable
}

/// Probe the given drive, or every optical drive Windows reports when none is given.
pub fn run(drive: Option<char>) -> Result<(), Box<dyn Error>> {
    let letters = match drive {
        Some(letter) => vec![letter],
        None => optical_drive_letters(),
    };
    if letters.is_empty() {
        return Err("no optical drives found".into());
    }
    let elevated = is_elevated();
    let mut any_reachable = false;
    for (n, letter) in letters.iter().enumerate() {
        if n > 0 {
            println!();
        }
        any_reachable |= probe_one(*letter, elevated);
    }
    if any_reachable {
        Ok(())
    } else {
        Err("no optical drive answered SCSI commands".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drive_discovery::parse_inquiry;
    use drive_discovery::{probe_capabilities, Capabilities};
    use mmc_transport::{BusType, FakeTransport, Reply, Sense, WindowsDeviceInfo};

    const INQUIRY: &[u8] =
        include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");

    #[test]
    fn drive_letter_accepts_letter_with_or_without_colon() {
        assert_eq!(parse_drive("G:"), Ok('G'));
        assert_eq!(parse_drive("g"), Ok('G'));
        assert_eq!(parse_drive("e:"), Ok('E'));
    }

    #[test]
    fn drive_letter_rejects_everything_else() {
        for bad in ["", "1", "GG", "G:\\", ":", "é"] {
            assert!(parse_drive(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    fn windows_info() -> WindowsDeviceInfo {
        WindowsDeviceInfo {
            letter: 'G',
            instance_id: Some(
                r"SCSI\CDROM&VEN_HP_HLDS&PROD_DVDROM_DUD1N\4&324997BD&0&000400".into(),
            ),
            friendly_name: Some("hp HLDS DVDROM DUD1N".into()),
            bus_type: BusType::Sata,
            driver_version: Some("10.0.26100.9711".into()),
            driver_provider: Some("Microsoft".into()),
            driver_date: Some("2006-06-21".into()),
        }
    }

    #[test]
    fn report_keeps_device_and_windows_facts_in_separate_labelled_sections() {
        let info =
            DriveInfo::from_parts('G', Ok(parse_inquiry(INQUIRY).unwrap()), Ok(windows_info()));
        let text = render_drive(&info, false);
        assert!(text.contains("Drive G:"), "{text}");
        assert!(text.contains("Vendor:   hp HLDS"), "{text}");
        assert!(text.contains("Product:  DVDROM DUD1N"), "{text}");
        assert!(text.contains("Revision: T001"), "{text}");
        assert!(text.contains("Transport: SATA"), "{text}");
        assert!(text.contains("Version:  10.0.26100.9711"), "{text}");
        assert!(text.contains("Elevated: no"), "{text}");
        let inquiry_at = text.find("SCSI INQUIRY (device-reported)").expect(&text);
        let driver_at = text.find("Windows driver (system-reported)").expect(&text);
        assert!(inquiry_at < driver_at, "{text}");
        assert!(!text[..driver_at].contains("10.0.26100.9711"), "{text}");
        assert!(!text[driver_at..].contains("T001"), "{text}");
    }

    #[test]
    fn unknown_facts_are_shown_with_their_reason() {
        let info = DriveInfo::from_parts(
            'G',
            Err("device not ready".into()),
            Err("setupapi failed".into()),
        );
        let text = render_drive(&info, true);
        assert!(text.contains("unknown"), "{text}");
        assert!(text.contains("device not ready"), "{text}");
        assert!(text.contains("setupapi failed"), "{text}");
        assert!(text.contains("Elevated: yes"), "{text}");
    }

    fn caps_with(replies: Vec<Reply>) -> Capabilities {
        let fake = FakeTransport::new();
        for r in replies {
            fake.push(r);
        }
        probe_capabilities(&fake, &CancelToken::new())
    }

    const CONFIG: &[u8] =
        include_bytes!("../../../tests/fixtures/get_config/synthetic_cd_rom_dvd_rom.bin");
    const PAGE_2A: &[u8] =
        include_bytes!("../../../tests/fixtures/mode_sense/synthetic_page_2a.bin");
    const NO_MEDIA: &[u8] =
        include_bytes!("../../../tests/fixtures/sense/fixed_not_ready_no_media.bin");

    #[test]
    fn capabilities_report_lists_media_profile_features_and_page_2a_bits() {
        let caps = caps_with(vec![
            Reply::Data(vec![]),
            Reply::Data(vec![0x00, 0x03, 0xFA, 0x01, 0x00, 0x00, 0x08, 0x00]),
            Reply::Data(CONFIG.to_vec()),
            Reply::Data(PAGE_2A.to_vec()),
        ]);
        let text = render_capabilities(&caps);
        assert!(text.contains("Media (drive-reported)"), "{text}");
        assert!(text.contains("State: present"), "{text}");
        assert!(text.contains("last LBA 260609"), "{text}");
        assert!(text.contains("block 2048"), "{text}");
        assert!(text.contains("advertised by drive"), "{text}");
        assert!(text.contains("Current profile: CD-ROM"), "{text}");
        assert!(text.contains("CD Read"), "{text}");
        assert!(text.contains("C2 flags: yes"), "{text}");
        assert!(text.contains("CD-Text: yes"), "{text}");
        assert!(text.contains("CD-DA stream accurate: yes"), "{text}");
        assert!(text.contains("C2 pointers: yes"), "{text}");
        assert!(!text.contains("Commands that failed"), "{text}");
    }

    #[test]
    fn failed_commands_are_listed_with_their_sense_and_the_fact_is_unknown() {
        let illegal =
            Sense::parse(&[0x70, 0, 5, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0x20, 0, 0, 0, 0, 0]).unwrap();
        let caps = caps_with(vec![
            Reply::Data(vec![]),
            Reply::Data(vec![0x00, 0x03, 0xFA, 0x01, 0x00, 0x00, 0x08, 0x00]),
            Reply::CheckCondition(illegal),
            Reply::Data(PAGE_2A.to_vec()),
        ]);
        let text = render_capabilities(&caps);
        assert!(text.contains("Commands that failed"), "{text}");
        assert!(
            text.contains("GET CONFIGURATION: ILLEGAL REQUEST, ASC/ASCQ 20/00"),
            "{text}"
        );
        assert!(text.contains("unknown (GET CONFIGURATION failed"), "{text}");
        assert!(text.contains("CD-DA stream accurate: yes"), "{text}");
    }

    #[test]
    fn empty_tray_is_reported_as_no_media() {
        let sense = Sense::parse(NO_MEDIA).unwrap();
        let caps = caps_with(vec![
            Reply::CheckCondition(sense),
            Reply::Data(CONFIG.to_vec()),
            Reply::Data(PAGE_2A.to_vec()),
        ]);
        let text = render_capabilities(&caps);
        assert!(
            text.contains("State: no media (medium not present)"),
            "{text}"
        );
        assert!(text.contains("Current profile: CD-ROM"), "{text}");
    }

    #[test]
    fn page_2a_bits_that_are_clear_read_no_not_unknown() {
        let mut page = PAGE_2A.to_vec();
        page[8 + 5] = 0;
        let caps = caps_with(vec![
            Reply::Data(vec![]),
            Reply::Data(vec![0x00, 0x03, 0xFA, 0x01, 0x00, 0x00, 0x08, 0x00]),
            Reply::Data(CONFIG.to_vec()),
            Reply::Data(page),
        ]);
        let text = render_capabilities(&caps);
        assert!(text.contains("CD-DA stream accurate: no"), "{text}");
        assert!(text.contains("C2 pointers: no"), "{text}");
    }
}
