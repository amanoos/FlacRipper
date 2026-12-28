//! Running a rip or an export for the window: one job at a time, on its own thread, with a cancel
//! token the window can trip. The job reports through events; this module only starts it, refuses a
//! second one, and cleans up when it ends, even if it panics.

use std::sync::{Arc, Mutex};

use mmc_transport::CancelToken;

use crate::events::{Event, EventSink};

#[derive(Clone, Default)]
pub struct JobRunner {
    running: Arc<Mutex<Option<CancelToken>>>,
}

/// Clears the running mark when the job's thread ends, however it ends.
struct Clear(Arc<Mutex<Option<CancelToken>>>);

impl Drop for Clear {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = None;
        }
    }
}

impl JobRunner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_running(&self) -> bool {
        self.running.lock().map(|s| s.is_some()).unwrap_or(true)
    }

    /// Start `job` on a new thread with a fresh cancel token. Refused while another job runs.
    pub fn start<F>(&self, job: F) -> Result<(), String>
    where
        F: FnOnce(CancelToken) + Send + 'static,
    {
        let token = CancelToken::new();
        {
            let mut slot = self
                .running
                .lock()
                .map_err(|_| "the job state is unavailable".to_string())?;
            if slot.is_some() {
                return Err(
                    "a rip or an export is already running; cancel it or wait for it".to_string(),
                );
            }
            *slot = Some(token.clone());
        }
        let guard = Clear(self.running.clone());
        std::thread::spawn(move || {
            let _clear = guard;
            job(token);
        });
        Ok(())
    }

    /// Ask the running job to stop. False when nothing is running.
    pub fn cancel(&self) -> bool {
        match self.running.lock() {
            Ok(slot) => match slot.as_ref() {
                Some(token) => {
                    token.cancel();
                    true
                }
                None => false,
            },
            Err(_) => false,
        }
    }
}

/// Passes events on, but drops `Pass` events that would show the same whole percent again for
/// the same track and pass, so a window is told about a hundred steps, not thousands.
pub fn throttled(inner: EventSink) -> EventSink {
    let last: Mutex<Option<(u8, u8, u32)>> = Mutex::new(None);
    Arc::new(move |event| {
        if let Event::Pass {
            track,
            pass,
            done,
            total,
        } = event
        {
            let percent = (u64::from(*done) * 100 / u64::from((*total).max(1))) as u32;
            let key = (*track, *pass, percent);
            if let Ok(mut seen) = last.lock() {
                if *seen == Some(key) {
                    return;
                }
                *seen = Some(key);
            }
        }
        inner(event);
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::events::collecting_sink;

    #[test]
    fn a_job_runs_with_a_token_and_the_runner_is_free_again_afterwards() {
        let runner = JobRunner::new();
        let (tx, rx) = mpsc::channel();
        runner.start(move |_| tx.send(()).unwrap()).unwrap();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        for _ in 0..200 {
            if !runner.is_running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!runner.is_running());
        assert!(runner.start(|_| {}).is_ok());
    }

    #[test]
    fn a_second_job_is_refused_while_one_runs_and_cancel_reaches_it() {
        let runner = JobRunner::new();
        let (started_tx, started_rx) = mpsc::channel();
        let (seen_tx, seen_rx) = mpsc::channel();
        runner
            .start(move |token| {
                started_tx.send(()).unwrap();
                while !token.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                seen_tx.send(()).unwrap();
            })
            .unwrap();
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(runner.is_running());
        let err = runner.start(|_| {}).unwrap_err();
        assert!(err.contains("already running"), "{err}");
        assert!(runner.cancel());
        seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn cancel_with_nothing_running_says_so() {
        assert!(!JobRunner::new().cancel());
    }

    #[test]
    fn a_job_that_panics_does_not_leave_the_runner_stuck() {
        let runner = JobRunner::new();
        runner.start(|_| panic!("a job failed")).unwrap();
        for _ in 0..200 {
            if !runner.is_running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!runner.is_running());
    }

    #[test]
    fn progress_is_passed_on_once_per_whole_percent() {
        let (sink, seen) = collecting_sink();
        let t = throttled(sink);
        for done in 0..=1000u32 {
            t(&Event::Pass {
                track: 1,
                pass: 1,
                done,
                total: 1000,
            });
        }
        t(&Event::Encoding { track: 1 });
        let got = seen.lock().unwrap();
        let passes = got
            .iter()
            .filter(|e| matches!(e, Event::Pass { .. }))
            .count();
        assert_eq!(passes, 101, "0% to 100%, once each");
        assert_eq!(got.last(), Some(&Event::Encoding { track: 1 }));
    }

    #[test]
    fn a_new_pass_or_track_is_reported_even_at_the_same_percent() {
        let (sink, seen) = collecting_sink();
        let t = throttled(sink);
        let pass = |track, pass| Event::Pass {
            track,
            pass,
            done: 50,
            total: 100,
        };
        t(&pass(1, 1));
        t(&pass(1, 1));
        t(&pass(1, 2));
        t(&pass(2, 2));
        assert_eq!(seen.lock().unwrap().len(), 3);
    }
}
