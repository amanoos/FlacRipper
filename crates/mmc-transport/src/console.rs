//! Ctrl-C handling: the first press asks a running operation to stop cleanly; a second press
//! falls through to Windows' default handling, which ends the process.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows::core::BOOL;
use windows::Win32::System::Console::SetConsoleCtrlHandler;

use crate::cancel::CancelToken;
use crate::transport::TransportError;

const CTRL_C_EVENT: u32 = 0;
const CTRL_BREAK_EVENT: u32 = 1;
const CTRL_CLOSE_EVENT: u32 = 2;
const CTRL_LOGOFF_EVENT: u32 = 5;
const CTRL_SHUTDOWN_EVENT: u32 = 6;

static TOKEN: Mutex<Option<CancelToken>> = Mutex::new(None);
static REGISTERED: AtomicBool = AtomicBool::new(false);

/// Decide what to do with a console event. Returns true if the event was handled (the process
/// keeps running so the operation can stop cleanly), false to let Windows apply its default.
pub(crate) fn handle_console_event(event: u32, token: &CancelToken) -> bool {
    match event {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => {
            if token.is_cancelled() {
                false
            } else {
                token.cancel();
                true
            }
        }
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => {
            token.cancel();
            false
        }
        _ => false,
    }
}

unsafe extern "system" fn console_handler(event: u32) -> BOOL {
    let handled = match TOKEN.lock() {
        Ok(guard) => guard
            .as_ref()
            .is_some_and(|token| handle_console_event(event, token)),
        Err(_) => false,
    };
    BOOL::from(handled)
}

/// Make the first Ctrl-C (or Ctrl-Break) cancel `token` instead of killing the process. A second
/// press still ends the process. Calling again replaces the token.
pub fn cancel_on_ctrl_c(token: &CancelToken) -> Result<(), TransportError> {
    *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(token.clone());
    if REGISTERED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    // SAFETY: `console_handler` is a valid handler routine that lives for the whole process.
    unsafe { SetConsoleCtrlHandler(Some(console_handler), true) }.map_err(|e| {
        REGISTERED.store(false, Ordering::SeqCst);
        TransportError::Io(format!("cannot install the Ctrl-C handler: {e}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cancel::CancelToken;

    const CTRL_C: u32 = 0;
    const CTRL_BREAK: u32 = 1;
    const CTRL_CLOSE: u32 = 2;

    #[test]
    fn the_first_ctrl_c_cancels_and_is_handled() {
        let token = CancelToken::new();
        assert!(handle_console_event(CTRL_C, &token));
        assert!(token.is_cancelled());
    }

    #[test]
    fn a_second_ctrl_c_is_left_to_windows_so_a_stuck_process_can_still_be_killed() {
        let token = CancelToken::new();
        assert!(handle_console_event(CTRL_C, &token));
        assert!(!handle_console_event(CTRL_C, &token));
        assert!(token.is_cancelled());
    }

    #[test]
    fn ctrl_break_behaves_like_ctrl_c() {
        let token = CancelToken::new();
        assert!(handle_console_event(CTRL_BREAK, &token));
        assert!(token.is_cancelled());
        assert!(!handle_console_event(CTRL_BREAK, &token));
    }

    #[test]
    fn closing_the_console_cancels_but_cannot_be_prevented() {
        let token = CancelToken::new();
        assert!(!handle_console_event(CTRL_CLOSE, &token));
        assert!(token.is_cancelled());
    }

    #[test]
    fn unrelated_events_are_ignored() {
        let token = CancelToken::new();
        assert!(!handle_console_event(99, &token));
        assert!(!token.is_cancelled());
    }
}
