use std::collections::VecDeque;
use std::sync::Mutex;

use crate::allowlist;
use crate::cancel::CancelToken;
use crate::cdb::Cdb;
use crate::sense::Sense;
use crate::transport::{Command, Response, Transport, TransportError, STATUS_CHECK_CONDITION};

/// One scripted device answer.
#[derive(Debug)]
pub enum Reply {
    Data(Vec<u8>),
    /// Like [`Reply::Data`], but the "device" takes `delay` to answer (to simulate a slow read).
    Slow {
        delay: std::time::Duration,
        data: Vec<u8>,
    },
    CheckCondition(Sense),
    Error(TransportError),
}

#[derive(Default)]
struct State {
    script: VecDeque<Reply>,
    executed: Vec<u8>,
    cdbs: Vec<Cdb>,
}

/// In-memory transport that replays scripted replies, for tests that must not touch hardware.
#[derive(Default)]
pub struct FakeTransport {
    state: Mutex<State>,
}

impl FakeTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, reply: Reply) {
        self.state.lock().unwrap().script.push_back(reply);
    }

    /// The full CDBs that actually reached the "device", in order.
    pub fn executed_cdbs(&self) -> Vec<Cdb> {
        self.state.lock().unwrap().cdbs.clone()
    }

    /// Opcodes of the commands that actually reached the "device", in order.
    pub fn executed_opcodes(&self) -> Vec<u8> {
        self.state.lock().unwrap().executed.clone()
    }
}

impl Transport for FakeTransport {
    fn execute(&self, cmd: &Command, cancel: &CancelToken) -> Result<Response, TransportError> {
        allowlist::check(&cmd.cdb)?;
        if cancel.is_cancelled() {
            return Err(TransportError::Cancelled);
        }
        let mut state = self.state.lock().unwrap();
        state.executed.push(cmd.cdb.opcode());
        state.cdbs.push(cmd.cdb.clone());
        match state.script.pop_front() {
            Some(Reply::Data(mut data)) => {
                data.truncate(cmd.alloc_len);
                Ok(Response {
                    data,
                    scsi_status: 0,
                    sense: None,
                })
            }
            Some(Reply::Slow { delay, mut data }) => {
                data.truncate(cmd.alloc_len);
                drop(state);
                std::thread::sleep(delay);
                Ok(Response {
                    data,
                    scsi_status: 0,
                    sense: None,
                })
            }
            Some(Reply::CheckCondition(sense)) => Ok(Response {
                data: Vec::new(),
                scsi_status: STATUS_CHECK_CONDITION,
                sense: Some(sense),
            }),
            Some(Reply::Error(e)) => Err(e),
            None => Err(TransportError::Io("no scripted reply left".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cdb::Cdb;

    #[test]
    fn forbidden_opcode_is_rejected_before_reaching_the_device() {
        let fake = FakeTransport::new();
        fake.push(Reply::Data(vec![0; 8]));
        // WRITE(10)
        let write = Command::new(Cdb::from_raw(&[0x2A, 0, 0, 0, 0, 0, 0, 0, 1, 0]), 0, 1000);
        let err = fake.execute(&write, &CancelToken::new()).unwrap_err();
        assert!(matches!(err, TransportError::Rejected { opcode: 0x2A }));
        assert!(fake.executed_opcodes().is_empty());
    }
}
