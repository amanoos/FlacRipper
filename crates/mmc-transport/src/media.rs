//! Opening an optical drive's tray, through Windows' own storage call
//! (`IOCTL_STORAGE_EJECT_MEDIA`). Closing it is left to the person: the reference drive answers
//! `IOCTL_STORAGE_LOAD_MEDIA` with "Incorrect function".
//!
//! This is deliberately apart from the SCSI transport: the opcode allowlist is unchanged, so the
//! transport still cannot send an eject (or any other) command to a drive, and nothing here reads
//! or writes the disc. It only moves the tray, and only for a drive letter that Windows reports as
//! an optical drive.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_READ};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_EJECT_MEDIA, IOCTL_STORAGE_MEDIA_REMOVAL, PREVENT_MEDIA_REMOVAL,
};
use windows::Win32::System::IO::DeviceIoControl;

use crate::spti::{device_path, Handle};
use crate::transport::TransportError;
use crate::windows_info::optical_drive_letters;

/// The upper-case letter, if Windows reports a drive with this letter as an optical drive.
fn optical_letter(letter: char) -> Result<char, TransportError> {
    let upper = letter.to_ascii_uppercase();
    if letter.is_ascii_alphabetic() && optical_drive_letters().contains(&upper) {
        Ok(upper)
    } else {
        Err(TransportError::Io(format!(
            "{letter:?} is not an optical drive; nothing was done"
        )))
    }
}

fn open(letter: char) -> Result<Handle, TransportError> {
    let path = device_path(letter)
        .ok_or_else(|| TransportError::Io(format!("{letter:?} is not a drive letter")))?;
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call.
    let opened = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    match opened {
        Ok(h) => Ok(Handle(h)),
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Err(TransportError::Io(format!(
            "cannot open {path}: access denied"
        ))),
        Err(e) => Err(TransportError::Io(format!("cannot open {path}: {e}"))),
    }
}

/// One storage control call with an optional input buffer and no output.
fn control(handle: &Handle, code: u32, input: Option<&[u8]>) -> Result<(), String> {
    let mut returned = 0u32;
    let (ptr, len) = input.map_or((std::ptr::null(), 0), |b| {
        (b.as_ptr().cast::<c_void>(), b.len())
    });
    // SAFETY: the handle is open; `ptr` is null or points to `len` readable bytes that outlive
    // the call, and no output buffer is given.
    unsafe {
        DeviceIoControl(
            handle.0,
            code,
            Some(ptr),
            len as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
    }
    .map_err(|e| e.to_string())
}

/// Open the tray of the optical drive at `letter` (and let the disc go if it was being held).
pub fn eject_media(letter: char) -> Result<(), TransportError> {
    let letter = optical_letter(letter)?;
    let handle = open(letter)?;
    // Allow removal first: a drive that was told to hold the disc would refuse. Best effort.
    let allow = PREVENT_MEDIA_REMOVAL {
        PreventMediaRemoval: false,
    };
    // SAFETY: `PREVENT_MEDIA_REMOVAL` is a plain one-byte struct; the slice covers exactly it and
    // lives for the call.
    let bytes = unsafe {
        std::slice::from_raw_parts(
            (&allow as *const PREVENT_MEDIA_REMOVAL).cast::<u8>(),
            size_of::<PREVENT_MEDIA_REMOVAL>(),
        )
    };
    let _ = control(&handle, IOCTL_STORAGE_MEDIA_REMOVAL, Some(bytes));
    control(&handle, IOCTL_STORAGE_EJECT_MEDIA, None)
        .map_err(|e| TransportError::Io(format!("the drive {letter}: did not open its tray: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_drive_windows_calls_optical_can_be_moved() {
        // Not letters at all.
        for bad in ['1', ':', ' ', 'é'] {
            assert!(eject_media(bad).is_err(), "{bad:?}");
        }
        // The system drive is never an optical drive, so nothing is opened for it.
        let system = std::env::var("SystemDrive")
            .ok()
            .and_then(|s| s.chars().next())
            .unwrap_or('C');
        let err = eject_media(system).unwrap_err().to_string();
        assert!(err.contains("not an optical drive"), "{err}");
    }

    #[cfg(feature = "hardware")]
    #[test]
    #[ignore = "opens the tray of the first optical drive and leaves it open"]
    fn the_tray_opens() {
        let letter = optical_drive_letters()
            .into_iter()
            .next()
            .expect("an optical drive");
        eject_media(letter).unwrap();
    }
}
