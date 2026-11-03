//! Windows-reported facts about optical drives (not device firmware): which drive letters are
//! optical, how the drive is attached, and which Windows driver is bound to it.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};

use windows::core::{GUID, PCWSTR};
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW, DIGCF_DEVICEINTERFACE,
    DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_DriverDate, DEVPKEY_Device_DriverProvider, DEVPKEY_Device_DriverVersion,
    DEVPKEY_Device_FriendlyName, DEVPKEY_Device_InstanceId, DEVPROPTYPE,
};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetLogicalDrives, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_NUMBER,
    STORAGE_PROPERTY_QUERY,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::System::IO::DeviceIoControl;

use crate::spti::Handle;
use crate::transport::TransportError;

/// `DRIVE_CDROM` from `GetDriveTypeW`.
const DRIVE_CDROM: u32 = 5;
/// Byte offset of `BusType` in `STORAGE_DEVICE_DESCRIPTOR`.
const BUS_TYPE_OFFSET: usize = 28;
const GUID_DEVINTERFACE_CDROM: GUID = GUID::from_u128(0x53f56308_b6bf_11d0_94f2_00a0c91efb8b);

/// How a storage device is attached (`STORAGE_BUS_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusType {
    Unknown,
    Scsi,
    Atapi,
    Ata,
    Usb,
    Raid,
    Sas,
    Sata,
    Other(u32),
}

impl BusType {
    pub fn label(&self) -> String {
        match self {
            BusType::Unknown => "unknown".into(),
            BusType::Scsi => "SCSI".into(),
            BusType::Atapi => "ATAPI".into(),
            BusType::Ata => "ATA".into(),
            BusType::Usb => "USB".into(),
            BusType::Raid => "RAID (controller in RAID mode; physical link not reported)".into(),
            BusType::Sas => "SAS".into(),
            BusType::Sata => "SATA".into(),
            BusType::Other(code) => format!("other ({code:#04x})"),
        }
    }
}

/// What Windows (not the drive firmware) reports about one optical drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsDeviceInfo {
    pub letter: char,
    pub instance_id: Option<String>,
    pub friendly_name: Option<String>,
    pub bus_type: BusType,
    pub driver_version: Option<String>,
    pub driver_provider: Option<String>,
    pub driver_date: Option<String>,
}

pub(crate) fn letters_from_mask(mask: u32) -> Vec<char> {
    (0..26u8)
        .filter(|i| mask >> i & 1 == 1)
        .map(|i| char::from(b'A' + i))
        .collect()
}

pub(crate) fn bus_type_from_code(code: u32) -> BusType {
    match code {
        0x00 => BusType::Unknown,
        0x01 => BusType::Scsi,
        0x02 => BusType::Atapi,
        0x03 => BusType::Ata,
        0x07 => BusType::Usb,
        0x08 => BusType::Raid,
        0x0A => BusType::Sas,
        0x0B => BusType::Sata,
        other => BusType::Other(other),
    }
}

/// Read `BusType` from the bytes of a `STORAGE_DEVICE_DESCRIPTOR`.
pub(crate) fn parse_bus_type(descriptor: &[u8]) -> Option<BusType> {
    let bytes = descriptor.get(BUS_TYPE_OFFSET..BUS_TYPE_OFFSET + 4)?;
    Some(bus_type_from_code(u32::from_le_bytes(
        bytes.try_into().ok()?,
    )))
}

/// `YYYY-MM-DD` (UTC) for a Windows FILETIME (100 ns ticks since 1601-01-01).
pub(crate) fn filetime_to_date(filetime: u64) -> String {
    const UNIX_EPOCH_SECS_SINCE_1601: i64 = 11_644_473_600;
    let secs = (filetime / 10_000_000) as i64 - UNIX_EPOCH_SECS_SINCE_1601;
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub(crate) fn utf16_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn format_windows_version(major: u32, minor: u32, build: u32) -> String {
    format!("{major}.{minor}.{build}")
}

/// The running Windows version as `major.minor.build`, for example `10.0.26300`.
pub fn windows_version() -> Option<String> {
    // SAFETY: OSVERSIONINFOW is plain old data; dwOSVersionInfoSize is set before the call.
    let mut info: OSVERSIONINFOW = unsafe { zeroed() };
    info.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
    // SAFETY: `info` is a valid, writable OSVERSIONINFOW with its size field set.
    let status = unsafe { RtlGetVersion(&mut info) };
    status.is_ok().then(|| {
        format_windows_version(info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
    })
}

/// Letters of all currently mounted optical (CD/DVD) drives, in alphabetical order.
pub fn optical_drive_letters() -> Vec<char> {
    // SAFETY: GetLogicalDrives takes no arguments.
    let mask = unsafe { GetLogicalDrives() };
    letters_from_mask(mask)
        .into_iter()
        .filter(|c| {
            let root = wide(&format!("{c}:\\"));
            // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
            unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == DRIVE_CDROM }
        })
        .collect()
}

/// Open a device for metadata queries only (no read or write access requested).
fn open_for_query(path: &[u16]) -> Result<Handle, String> {
    // SAFETY: `path` is a NUL-terminated UTF-16 string that outlives the call.
    unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map(Handle)
    .map_err(|e| e.to_string())
}

fn device_number(h: &Handle) -> Option<(u32, u32)> {
    // SAFETY: STORAGE_DEVICE_NUMBER is plain old data; zero is a valid value.
    let mut out: STORAGE_DEVICE_NUMBER = unsafe { zeroed() };
    let mut returned = 0u32;
    // SAFETY: the output buffer is a valid, writable STORAGE_DEVICE_NUMBER of the stated size.
    unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some((&mut out as *mut STORAGE_DEVICE_NUMBER).cast::<c_void>()),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut returned),
            None,
        )
    }
    .ok()?;
    Some((out.DeviceType, out.DeviceNumber))
}

fn query_bus_type(h: &Handle) -> Option<BusType> {
    // SAFETY: STORAGE_PROPERTY_QUERY is plain old data; zero selects StorageDeviceProperty
    // with PropertyStandardQuery.
    let query: STORAGE_PROPERTY_QUERY = unsafe { zeroed() };
    let mut out = [0u8; 1024];
    let mut returned = 0u32;
    // SAFETY: input and output buffers are valid for the stated sizes for the whole call.
    unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&query as *const STORAGE_PROPERTY_QUERY).cast::<c_void>()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(out.as_mut_ptr().cast::<c_void>()),
            out.len() as u32,
            Some(&mut returned),
            None,
        )
    }
    .ok()?;
    parse_bus_type(&out[..(returned as usize).min(out.len())])
}

struct DevInfoSet(HDEVINFO);

impl Drop for DevInfoSet {
    fn drop(&mut self) {
        // SAFETY: the set was returned by SetupDiGetClassDevsW and is destroyed exactly once.
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

fn property_bytes(set: &DevInfoSet, dev: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 1024];
    let mut prop_type = DEVPROPTYPE::default();
    let mut needed = 0u32;
    // SAFETY: all pointers refer to live locals; `buf` is writable for its full length.
    unsafe {
        SetupDiGetDevicePropertyW(
            set.0,
            dev,
            key,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut needed),
            0,
        )
    }
    .ok()?;
    buf.truncate((needed as usize).min(buf.len()));
    Some(buf)
}

fn property_string(set: &DevInfoSet, dev: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let bytes = property_bytes(set, dev, key)?;
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|&p| u16::from_le_bytes(p)).collect();
    let s = utf16_to_string(&units);
    (!s.is_empty()).then_some(s)
}

fn property_date(set: &DevInfoSet, dev: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let bytes = property_bytes(set, dev, key)?;
    let ft = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
    (ft != 0).then(|| filetime_to_date(ft))
}

/// Driver-side details for the optical device whose storage device number is `target`.
struct PnpDetails {
    instance_id: Option<String>,
    friendly_name: Option<String>,
    driver_version: Option<String>,
    driver_provider: Option<String>,
    driver_date: Option<String>,
}

fn find_pnp_details(target: (u32, u32)) -> Result<Option<PnpDetails>, String> {
    // SAFETY: the class GUID outlives the call; no enumerator string or parent window is used.
    let set = unsafe {
        SetupDiGetClassDevsW(
            Some(&GUID_DEVINTERFACE_CDROM),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    }
    .map_err(|e| format!("SetupDiGetClassDevs failed: {e}"))?;
    let set = DevInfoSet(set);

    for index in 0.. {
        // SAFETY: SP_DEVICE_INTERFACE_DATA is plain old data; cbSize is set before use.
        let mut interface: SP_DEVICE_INTERFACE_DATA = unsafe { zeroed() };
        interface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        // SAFETY: `interface` is a valid, writable structure with cbSize set.
        if unsafe {
            SetupDiEnumDeviceInterfaces(
                set.0,
                None,
                &GUID_DEVINTERFACE_CDROM,
                index,
                &mut interface,
            )
        }
        .is_err()
        {
            break;
        }

        // First call fails by design and reports the buffer size needed for the device path.
        let mut needed = 0u32;
        // SAFETY: a null detail buffer with size 0 is the documented way to query the size.
        let _ = unsafe {
            SetupDiGetDeviceInterfaceDetailW(set.0, &interface, None, 0, Some(&mut needed), None)
        };
        if needed < 8 {
            continue;
        }
        // u32-backed so the structure (4-byte cbSize followed by UTF-16) is suitably aligned.
        let mut detail_buf = vec![0u32; (needed as usize).div_ceil(4)];
        let detail = detail_buf
            .as_mut_ptr()
            .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // SAFETY: points into `detail_buf`, which is at least `needed` bytes. cbSize must be the
        // size of the fixed header, which is 8 on 64-bit Windows and 6 on 32-bit.
        unsafe {
            (*detail).cbSize = if cfg!(target_pointer_width = "64") {
                8
            } else {
                6
            };
        }
        // SAFETY: SP_DEVINFO_DATA is plain old data; cbSize is set before use.
        let mut dev: SP_DEVINFO_DATA = unsafe { zeroed() };
        dev.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        // SAFETY: `detail` points to `needed` writable bytes with cbSize set; `dev` is valid.
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                set.0,
                &interface,
                Some(detail),
                needed,
                None,
                Some(&mut dev),
            )
        }
        .is_err()
        {
            continue;
        }

        // SAFETY: the device path starts 4 bytes into the buffer and the buffer holds `needed`
        // bytes, so `(needed - 4) / 2` UTF-16 units are readable.
        let path: Vec<u16> = unsafe {
            let first = detail_buf.as_ptr().cast::<u8>().add(4).cast::<u16>();
            let units = std::slice::from_raw_parts(first, (needed as usize - 4) / 2);
            let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
            units[..end]
                .iter()
                .copied()
                .chain(std::iter::once(0))
                .collect()
        };
        let Ok(handle) = open_for_query(&path) else {
            continue;
        };
        if device_number(&handle) != Some(target) {
            continue;
        }
        return Ok(Some(PnpDetails {
            instance_id: property_string(&set, &dev, &DEVPKEY_Device_InstanceId),
            friendly_name: property_string(&set, &dev, &DEVPKEY_Device_FriendlyName),
            driver_version: property_string(&set, &dev, &DEVPKEY_Device_DriverVersion),
            driver_provider: property_string(&set, &dev, &DEVPKEY_Device_DriverProvider),
            driver_date: property_date(&set, &dev, &DEVPKEY_Device_DriverDate),
        }));
    }
    Ok(None)
}

/// Look up Windows' view of the optical drive mounted at `letter`.
///
/// Fails only if the drive itself cannot be queried; individual details Windows does not
/// provide come back as `None`.
pub fn windows_device_info(letter: char) -> Result<WindowsDeviceInfo, TransportError> {
    let path = crate::spti::device_path(letter)
        .ok_or_else(|| TransportError::Io(format!("{letter:?} is not a drive letter")))?;
    let handle = open_for_query(&wide(&path))
        .map_err(|e| TransportError::Io(format!("cannot open {path}: {e}")))?;
    let bus_type = query_bus_type(&handle).unwrap_or(BusType::Unknown);
    let pnp = match device_number(&handle) {
        Some(number) => find_pnp_details(number).map_err(TransportError::Io)?,
        None => None,
    };
    Ok(WindowsDeviceInfo {
        letter: letter.to_ascii_uppercase(),
        bus_type,
        instance_id: pnp.as_ref().and_then(|p| p.instance_id.clone()),
        friendly_name: pnp.as_ref().and_then(|p| p.friendly_name.clone()),
        driver_version: pnp.as_ref().and_then(|p| p.driver_version.clone()),
        driver_provider: pnp.as_ref().and_then(|p| p.driver_provider.clone()),
        driver_date: pnp.and_then(|p| p.driver_date),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_letters_come_from_the_logical_drive_bitmask() {
        assert_eq!(letters_from_mask(0), Vec::<char>::new());
        assert_eq!(letters_from_mask(0b101), vec!['A', 'C']);
        assert_eq!(letters_from_mask(1 << 25), vec!['Z']);
        assert_eq!(letters_from_mask(1 << 6), vec!['G']);
    }

    #[test]
    fn bus_type_codes_map_to_known_buses() {
        assert_eq!(bus_type_from_code(0x0B), BusType::Sata);
        assert_eq!(bus_type_from_code(0x02), BusType::Atapi);
        assert_eq!(bus_type_from_code(0x03), BusType::Ata);
        assert_eq!(bus_type_from_code(0x07), BusType::Usb);
        assert_eq!(bus_type_from_code(0x01), BusType::Scsi);
        assert_eq!(bus_type_from_code(0x08), BusType::Raid);
        assert_eq!(bus_type_from_code(0x0A), BusType::Sas);
        assert_eq!(bus_type_from_code(0x00), BusType::Unknown);
        assert_eq!(bus_type_from_code(0x99), BusType::Other(0x99));
    }

    #[test]
    fn bus_type_labels_are_human_readable() {
        assert_eq!(BusType::Sata.label(), "SATA");
        assert_eq!(BusType::Usb.label(), "USB");
        assert_eq!(
            BusType::Raid.label(),
            "RAID (controller in RAID mode; physical link not reported)"
        );
        assert_eq!(BusType::Unknown.label(), "unknown");
        assert_eq!(BusType::Other(0x99).label(), "other (0x99)");
    }

    #[test]
    fn bus_type_is_read_from_the_storage_device_descriptor() {
        let mut descriptor = vec![0u8; 40];
        descriptor[28] = 0x0B;
        assert_eq!(parse_bus_type(&descriptor), Some(BusType::Sata));
        assert_eq!(parse_bus_type(&descriptor[..20]), None);
    }

    #[test]
    fn filetime_converts_to_a_calendar_date() {
        const UNIX_EPOCH: u64 = 116_444_736_000_000_000;
        const DAY: u64 = 86_400 * 10_000_000;
        assert_eq!(filetime_to_date(UNIX_EPOCH), "1970-01-01");
        assert_eq!(filetime_to_date(UNIX_EPOCH + 365 * DAY), "1971-01-01");
        assert_eq!(
            filetime_to_date(UNIX_EPOCH + (365 + 59) * DAY),
            "1971-03-01"
        );
    }

    #[test]
    fn utf16_buffers_stop_at_the_first_nul() {
        let buf: Vec<u16> = "10.0.26100.9711\0garbage".encode_utf16().collect();
        assert_eq!(utf16_to_string(&buf), "10.0.26100.9711");
        assert_eq!(utf16_to_string(&[]), "");
    }

    #[test]
    fn windows_version_is_major_minor_build() {
        assert_eq!(format_windows_version(10, 0, 26300), "10.0.26300");
        assert_eq!(format_windows_version(6, 1, 7601), "6.1.7601");
    }
}
