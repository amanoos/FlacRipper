use std::error::Error;

use drive_discovery::{read_inquiry, Inquiry};
use mmc_transport::{is_elevated, CancelToken, Cdb, Command, Response, SptiTransport, Transport};

/// Accept `G`, `g`, `G:` and `g:`; return the upper-case letter.
pub fn parse_drive(s: &str) -> Result<char, String> {
    let letter = s.strip_suffix(':').unwrap_or(s);
    let mut chars = letter.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => Ok(c.to_ascii_uppercase()),
        _ => Err(format!("{s:?} is not a drive letter such as G:")),
    }
}

/// Identity block. Everything here is what the drive itself reported via SCSI INQUIRY.
pub fn render_identity(letter: char, inquiry: &Inquiry, elevated: bool) -> String {
    format!(
        "Drive {letter}:\n  SCSI INQUIRY (device-reported)\n    Vendor:   {}\n    Product:  {}\n    Revision: {}\n    Type:     {} ({:#04x})\n  Elevated: {}\n",
        inquiry.vendor,
        inquiry.product,
        inquiry.revision,
        if inquiry.is_optical() { "CD/DVD" } else { "not an optical device" },
        inquiry.peripheral_device_type,
        if elevated { "yes" } else { "no" },
    )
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

pub fn run(letter: char) -> Result<(), Box<dyn Error>> {
    let transport = SptiTransport::open(letter)?;
    let cancel = CancelToken::new();
    let inquiry = read_inquiry(&transport, &cancel)?;
    print!("{}", render_identity(letter, &inquiry, is_elevated()));
    let tur = Command::new(Cdb::test_unit_ready(), 0, 5_000);
    let resp = transport.execute(&tur, &cancel)?;
    println!("  Unit state: {}", unit_ready_line(&resp));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use drive_discovery::parse_inquiry;
    use mmc_transport::{Response, Sense};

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

    #[test]
    fn report_labels_inquiry_fields_as_device_reported() {
        let inq = parse_inquiry(INQUIRY).unwrap();
        let text = render_identity('G', &inq, false);
        assert!(text.contains("Drive G:"), "{text}");
        assert!(text.contains("Vendor:   hp HLDS"), "{text}");
        assert!(text.contains("Product:  DVDROM DUD1N"), "{text}");
        assert!(text.contains("Revision: T001"), "{text}");
        assert!(text.contains("device-reported"), "{text}");
        assert!(text.contains("Elevated: no"), "{text}");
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
