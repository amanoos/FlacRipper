use std::error::Error;

use drive_discovery::{read_inquiry, DriveInfo};
use mmc_transport::{
    is_elevated, optical_drive_letters, windows_device_info, CancelToken, Cdb, Command, Response,
    SptiTransport, Transport,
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

pub fn unit_ready_line(resp: &Response) -> String {
    if resp.is_good() {
        return "ready (media present)".to_string();
    }
    match &resp.sense {
        Some(s) => format!(
            "not ready: {}, ASC/ASCQ {:02X}/{:02X}{}",
            s.key_name(),
            s.asc,
            s.ascq,
            if s.is_no_media() {
                " (medium not present)"
            } else {
                ""
            }
        ),
        None => format!(
            "not ready (SCSI status {:#04x}, no sense data)",
            resp.scsi_status
        ),
    }
}

/// Probe one drive. Returns whether the drive answered SCSI commands.
fn probe_one(letter: char, elevated: bool) -> bool {
    let windows = windows_device_info(letter).map_err(|e| e.to_string());
    let cancel = CancelToken::new();
    let (inquiry, unit_state, reachable) = match SptiTransport::open(letter) {
        Ok(transport) => {
            let inquiry = read_inquiry(&transport, &cancel).map_err(|e| e.to_string());
            let tur = Command::new(Cdb::test_unit_ready(), 0, 5_000);
            let unit_state = match transport.execute(&tur, &cancel) {
                Ok(resp) => unit_ready_line(&resp),
                Err(e) => format!("unknown ({e})"),
            };
            let reachable = inquiry.is_ok();
            (inquiry, Some(unit_state), reachable)
        }
        Err(e) => (Err(e.to_string()), None, false),
    };
    let info = DriveInfo::from_parts(letter, inquiry, windows);
    print!("{}", render_drive(&info, elevated));
    if let Some(state) = unit_state {
        println!("  Unit state: {state}");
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
    use mmc_transport::{BusType, Response, Sense, WindowsDeviceInfo};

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

    #[test]
    fn unit_ready_line_for_good_status() {
        let resp = Response {
            data: vec![],
            scsi_status: 0,
            sense: None,
        };
        assert_eq!(unit_ready_line(&resp), "ready (media present)");
    }

    #[test]
    fn unit_ready_line_decodes_no_media_sense() {
        let sense = Sense::parse(include_bytes!(
            "../../../tests/fixtures/sense/fixed_not_ready_no_media.bin"
        ))
        .unwrap();
        let resp = Response {
            data: vec![],
            scsi_status: 2,
            sense: Some(sense),
        };
        let line = unit_ready_line(&resp);
        assert!(line.contains("NOT READY"), "{line}");
        assert!(line.contains("medium not present"), "{line}");
        assert!(line.contains("3A/00"), "{line}");
    }

    #[test]
    fn unit_ready_line_without_sense_still_reports_status() {
        let resp = Response {
            data: vec![],
            scsi_status: 8,
            sense: None,
        };
        assert!(unit_ready_line(&resp).contains("0x08"));
    }
}
