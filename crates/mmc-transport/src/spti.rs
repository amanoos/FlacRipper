//! Windows SPTI backend: sends allowlisted CDBs with `IOCTL_SCSI_PASS_THROUGH_DIRECT`.
//!
//! This is the only module in the workspace that contains `unsafe` code.

use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED,
    ERROR_SEM_TIMEOUT, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::Storage::IscsiDisc::{
    IOCTL_SCSI_PASS_THROUGH_DIRECT, SCSI_IOCTL_DATA_IN, SCSI_IOCTL_DATA_UNSPECIFIED,
    SCSI_PASS_THROUGH_DIRECT,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::UI::Shell::IsUserAnAdmin;

use crate::allowlist;
use crate::cancel::CancelToken;
use crate::sense::Sense;
use crate::transport::{Command, Response, Transport, TransportError, STATUS_CHECK_CONDITION};

const SENSE_LEN: usize = 32;
const POLL_MS: u32 = 25;
/// Extra wall-clock time beyond the command timeout before we abort the I/O ourselves.
const GRACE_MS: u64 = 5_000;
const BUFFER_ALIGN: usize = 4096;

/// `\\.\X:` for a drive letter, or `None` if `letter` is not an ASCII letter.
pub fn device_path(letter: char) -> Option<String> {
    letter
        .is_ascii_alphabetic()
        .then(|| format!(r"\\.\{}:", letter.to_ascii_uppercase()))
}

/// SPTI timeouts are whole seconds; round up, minimum one second.
pub fn timeout_secs(timeout_ms: u32) -> u32 {
    timeout_ms.div_ceil(1000).max(1)
}

/// True if the current process is running with an elevated administrator token.
pub fn is_elevated() -> bool {
    // SAFETY: IsUserAnAdmin takes no arguments and has no preconditions.
    unsafe { IsUserAnAdmin().as_bool() }
}

/// Zeroed, page-aligned heap buffer suitable for direct SPTI transfers.
struct AlignedBuf {
    ptr: *mut u8,
    len: usize,
    layout: Layout,
}

impl AlignedBuf {
    fn new(len: usize) -> Self {
        let layout = Layout::from_size_align(len.max(1), BUFFER_ALIGN).expect("valid layout");
        // SAFETY: layout has non-zero size.
        let ptr = unsafe { alloc_zeroed(layout) };
        assert!(!ptr.is_null(), "allocation of {len} bytes failed");
        Self { ptr, len, layout }
    }

    fn as_ptr(&self) -> *mut u8 {
        self.ptr
    }

    fn len(&self) -> usize {
        self.len
    }

    fn as_slice(&self) -> &[u8] {
        // SAFETY: ptr points to at least `len` initialised (zeroed) bytes owned by self.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        // SAFETY: ptr was allocated with exactly this layout in `new`.
        unsafe { dealloc(self.ptr, self.layout) }
    }
}

/// Owned Win32 handle closed on drop.
pub(crate) struct Handle(pub(crate) HANDLE);

// SAFETY: a Win32 file/event handle may be used from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and owned by this wrapper; failure on close is not actionable.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[repr(C)]
struct SptdWithSense {
    sptd: SCSI_PASS_THROUGH_DIRECT,
    sense: [u8; SENSE_LEN],
}

/// Read-only SCSI pass-through to one optical drive.
pub struct SptiTransport {
    handle: Handle,
    /// One command at a time per device.
    in_flight: Mutex<()>,
}

impl SptiTransport {
    /// Open the optical drive mounted at `letter` (for example `'G'`).
    pub fn open(letter: char) -> Result<Self, TransportError> {
        let path = device_path(letter)
            .ok_or_else(|| TransportError::Io(format!("{letter:?} is not a drive letter")))?;
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call.
        let opened = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        };
        match opened {
            Ok(h) => Ok(Self {
                handle: Handle(h),
                in_flight: Mutex::new(()),
            }),
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Err(TransportError::Io(
                format!("cannot open {path}: access denied (administrator rights may be required)"),
            )),
            Err(e) => Err(TransportError::Io(format!("cannot open {path}: {e}"))),
        }
    }
}

impl Transport for SptiTransport {
    fn execute(&self, cmd: &Command, cancel: &CancelToken) -> Result<Response, TransportError> {
        allowlist::check(&cmd.cdb)?;
        if cancel.is_cancelled() {
            return Err(TransportError::Cancelled);
        }
        let cdb = cmd.cdb.as_bytes();
        if cdb.len() > 16 {
            return Err(TransportError::Io(format!("CDB too long: {}", cdb.len())));
        }
        let _guard = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());

        let data = AlignedBuf::new(cmd.alloc_len);
        // SAFETY: SptdWithSense is plain old data; all-zero is a valid value.
        let mut req: SptdWithSense = unsafe { std::mem::zeroed() };
        req.sptd.Length = size_of::<SCSI_PASS_THROUGH_DIRECT>() as u16;
        req.sptd.CdbLength = cdb.len() as u8;
        req.sptd.SenseInfoLength = SENSE_LEN as u8;
        req.sptd.DataIn = if cmd.alloc_len == 0 {
            SCSI_IOCTL_DATA_UNSPECIFIED as u8
        } else {
            SCSI_IOCTL_DATA_IN as u8
        };
        req.sptd.DataTransferLength = cmd.alloc_len as u32;
        req.sptd.TimeOutValue = timeout_secs(cmd.timeout_ms);
        req.sptd.DataBuffer = data.as_ptr().cast::<c_void>();
        req.sptd.SenseInfoOffset = offset_of!(SptdWithSense, sense) as u32;
        req.sptd.Cdb[..cdb.len()].copy_from_slice(cdb);

        // SAFETY: manual-reset, initially non-signalled, unnamed event.
        let event = Handle(
            unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
                .map_err(|e| TransportError::Io(format!("CreateEvent failed: {e}")))?,
        );
        // SAFETY: OVERLAPPED is plain old data; zero is a valid initial state.
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = event.0;

        let req_ptr = (&mut req as *mut SptdWithSense).cast::<c_void>();
        let req_size = size_of::<SptdWithSense>() as u32;
        let mut returned = 0u32;
        // SAFETY: `req`, `data`, `overlapped` and `returned` stay alive and unmoved until the I/O
        // has completed: every exit path below waits for completion (after CancelIoEx if needed).
        let started = unsafe {
            DeviceIoControl(
                self.handle.0,
                IOCTL_SCSI_PASS_THROUGH_DIRECT,
                Some(req_ptr.cast_const()),
                req_size,
                Some(req_ptr),
                req_size,
                Some(&mut returned),
                Some(&mut overlapped),
            )
        };
        if let Err(e) = started {
            // SAFETY: trivially safe thread-local error read.
            if unsafe { GetLastError() } != ERROR_IO_PENDING {
                return Err(TransportError::Io(format!("DeviceIoControl failed: {e}")));
            }
        }

        let deadline = Instant::now() + Duration::from_millis(u64::from(cmd.timeout_ms) + GRACE_MS);
        let mut abort: Option<TransportError> = None;
        loop {
            // SAFETY: `event` is a valid event handle.
            if unsafe { WaitForSingleObject(event.0, POLL_MS) } == WAIT_OBJECT_0 {
                break;
            }
            if abort.is_none() {
                if cancel.is_cancelled() {
                    abort = Some(TransportError::Cancelled);
                } else if Instant::now() >= deadline {
                    abort = Some(TransportError::Timeout {
                        timeout_ms: cmd.timeout_ms,
                    });
                }
                if abort.is_some() {
                    // SAFETY: cancels only the request tied to `overlapped`; completion still
                    // signals the event, which the loop keeps waiting for.
                    unsafe {
                        let _ = CancelIoEx(self.handle.0, Some(&overlapped));
                    }
                }
            }
        }

        // SAFETY: the I/O has completed (event signalled), so the result can be read without waiting.
        let finished =
            unsafe { GetOverlappedResult(self.handle.0, &overlapped, &mut returned, false) };
        if let Some(reason) = abort {
            return Err(reason);
        }
        if let Err(e) = finished {
            return Err(if e.code() == ERROR_SEM_TIMEOUT.to_hresult() {
                TransportError::Timeout {
                    timeout_ms: cmd.timeout_ms,
                }
            } else if e.code() == ERROR_OPERATION_ABORTED.to_hresult() {
                TransportError::Cancelled
            } else {
                TransportError::Io(format!("SCSI pass-through failed: {e}"))
            });
        }

        let status = req.sptd.ScsiStatus;
        let got = (req.sptd.DataTransferLength as usize).min(data.len());
        let sense = (status == STATUS_CHECK_CONDITION)
            .then(|| parse_returned_sense(&req.sense))
            .flatten();
        Ok(Response {
            data: data.as_slice()[..got].to_vec(),
            scsi_status: status,
            sense,
        })
    }
}

/// Decode the sense buffer, trimming trailing padding using the additional-length byte.
fn parse_returned_sense(buf: &[u8; SENSE_LEN]) -> Option<Sense> {
    let used = (8 + usize::from(buf[7])).clamp(14, SENSE_LEN);
    Sense::parse(&buf[..used]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_path_uses_the_win32_device_namespace() {
        assert_eq!(device_path('g').unwrap(), r"\\.\G:");
        assert_eq!(device_path('E').unwrap(), r"\\.\E:");
    }

    #[test]
    fn device_path_rejects_non_letters() {
        assert!(device_path('1').is_none());
        assert!(device_path('é').is_none());
    }

    #[test]
    fn timeout_rounds_up_to_whole_seconds_with_a_one_second_minimum() {
        assert_eq!(timeout_secs(0), 1);
        assert_eq!(timeout_secs(1), 1);
        assert_eq!(timeout_secs(1000), 1);
        assert_eq!(timeout_secs(1001), 2);
        assert_eq!(timeout_secs(10_000), 10);
    }

    #[test]
    fn aligned_buffer_is_page_aligned_and_zeroed() {
        let buf = AlignedBuf::new(2352);
        assert_eq!(buf.as_ptr() as usize % 4096, 0);
        assert_eq!(buf.len(), 2352);
        assert!(buf.as_slice().iter().all(|&b| b == 0));
    }

    #[test]
    fn returned_sense_is_trimmed_to_its_declared_length() {
        let mut buf = [0u8; SENSE_LEN];
        buf[..18].copy_from_slice(include_bytes!(
            "../../../tests/fixtures/sense/fixed_not_ready_no_media.bin"
        ));
        let sense = parse_returned_sense(&buf).unwrap();
        assert!(sense.is_no_media());
        assert_eq!(sense.raw.len(), 18);
    }

    #[test]
    fn garbage_sense_buffer_yields_none_not_a_panic() {
        assert!(parse_returned_sense(&[0xFF; SENSE_LEN]).is_none());
        assert!(parse_returned_sense(&[0u8; SENSE_LEN]).is_none());
    }

    #[test]
    fn opening_a_non_letter_fails_cleanly() {
        assert!(SptiTransport::open('1').is_err());
    }
}
