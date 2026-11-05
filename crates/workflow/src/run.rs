//! The step runner: runs the steps of a disc in their fixed order, skips what cannot or must not
//! run, and stops at the first thing that needs a person or fails.

use crate::summary::{RequestEntry, StepEntry};

/// What one step came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome {
    Done {
        detail: String,
        files: Vec<String>,
        /// Network requests this step sent (host and purpose only).
        requests: Vec<RequestEntry>,
    },
    /// Nothing to do, or not possible; the run goes on. The text says why.
    Skipped(String),
    /// A person has to choose before anything more is done; the run stops.
    NeedsChoice(String),
    /// The step failed; the run stops.
    Failed(String),
}

/// One step of the plan. `C` is whatever the steps share (paths, the chosen album, ...).
pub trait Step<C> {
    fn name(&self) -> &'static str;
    /// The step sends network requests, so it runs only with `--online`.
    fn needs_network(&self) -> bool;
    fn run(&mut self, ctx: &mut C) -> StepOutcome;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Completed,
    NeedsChoice { step: String, message: String },
    Failed { step: String, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport {
    pub steps: Vec<StepEntry>,
    pub requests: Vec<RequestEntry>,
    pub end: End,
}

impl RunReport {
    /// 0 when every step that ran finished, 2 when a choice is needed, 3 after a failure.
    pub fn exit_code(&self) -> u8 {
        match self.end {
            End::Completed => 0,
            End::NeedsChoice { .. } => 2,
            End::Failed { .. } => 3,
        }
    }
}

fn entry(name: &str, outcome: &str, detail: String, files: Vec<String>) -> StepEntry {
    StepEntry {
        name: name.to_string(),
        outcome: outcome.to_string(),
        detail,
        files,
    }
}

/// Run `steps` in order. A step that needs the network is not run unless `online`. After a
/// choice or a failure the remaining steps are recorded as not run.
pub fn run_steps<C>(steps: Vec<Box<dyn Step<C>>>, ctx: &mut C, online: bool) -> RunReport {
    run_steps_observed(steps, ctx, online, &mut |_, _, _| {})
}

/// Like [`run_steps`], and tells `observer` (step name, state, detail) as it goes: `started`
/// before a step runs, then its outcome; a step the runner skips is reported once.
pub fn run_steps_observed<C>(
    mut steps: Vec<Box<dyn Step<C>>>,
    ctx: &mut C,
    online: bool,
    observer: &mut dyn FnMut(&str, &str, &str),
) -> RunReport {
    let mut report = RunReport {
        steps: Vec::new(),
        requests: Vec::new(),
        end: End::Completed,
    };
    for step in &mut steps {
        let name = step.name();
        if report.end != End::Completed {
            let by = match &report.end {
                End::NeedsChoice { step, .. } | End::Failed { step, .. } => step.clone(),
                End::Completed => String::new(),
            };
            let why = format!("not run: the run stopped at {by}");
            observer(name, "skipped", &why);
            report.steps.push(entry(name, "skipped", why, vec![]));
            continue;
        }
        if step.needs_network() && !online {
            let why = "sends network requests; run with --online to allow them".to_string();
            observer(name, "skipped", &why);
            report.steps.push(entry(name, "skipped", why, vec![]));
            continue;
        }
        observer(name, "started", "");
        let outcome = step.run(ctx);
        match &outcome {
            StepOutcome::Done { detail, .. } => observer(name, "done", detail),
            StepOutcome::Skipped(why) => observer(name, "skipped", why),
            StepOutcome::NeedsChoice(why) => observer(name, "needs_choice", why),
            StepOutcome::Failed(why) => observer(name, "failed", why),
        }
        match outcome {
            StepOutcome::Done {
                detail,
                files,
                requests,
            } => {
                report.requests.extend(requests);
                report.steps.push(entry(name, "done", detail, files));
            }
            StepOutcome::Skipped(why) => report.steps.push(entry(name, "skipped", why, vec![])),
            StepOutcome::NeedsChoice(message) => {
                report
                    .steps
                    .push(entry(name, "needs_choice", message.clone(), vec![]));
                report.end = End::NeedsChoice {
                    step: name.to_string(),
                    message,
                };
            }
            StepOutcome::Failed(message) => {
                report
                    .steps
                    .push(entry(name, "failed", message.clone(), vec![]));
                report.end = End::Failed {
                    step: name.to_string(),
                    message,
                };
            }
        }
    }
    report
}
