use std::cell::RefCell;
use std::rc::Rc;

use workflow::{run_steps, run_steps_observed, End, RequestEntry, Step, StepOutcome};

type Log = Rc<RefCell<Vec<String>>>;

struct Fake {
    name: &'static str,
    network: bool,
    outcome: Option<StepOutcome>,
    log: Log,
}

impl Step<()> for Fake {
    fn name(&self) -> &'static str {
        self.name
    }
    fn needs_network(&self) -> bool {
        self.network
    }
    fn run(&mut self, _ctx: &mut ()) -> StepOutcome {
        self.log.borrow_mut().push(self.name.to_string());
        self.outcome.take().expect("a step runs once")
    }
}

fn done(detail: &str) -> StepOutcome {
    StepOutcome::Done {
        detail: detail.to_string(),
        files: vec![format!("{detail}.file")],
        requests: vec![],
    }
}

fn step(log: &Log, name: &'static str, network: bool, outcome: StepOutcome) -> Box<dyn Step<()>> {
    Box::new(Fake {
        name,
        network,
        outcome: Some(outcome),
        log: log.clone(),
    })
}

#[test]
fn steps_run_in_the_given_order_and_are_recorded() {
    let log: Log = Rc::default();
    let steps = vec![
        step(&log, "toc", false, done("a")),
        step(&log, "rip", false, done("b")),
    ];
    let report = run_steps(steps, &mut (), true);
    assert_eq!(*log.borrow(), ["toc", "rip"]);
    assert!(matches!(report.end, End::Completed));
    let names: Vec<_> = report.steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["toc", "rip"]);
    assert!(report.steps.iter().all(|s| s.outcome == "done"));
    assert_eq!(report.steps[0].files, ["a.file"]);
    assert_eq!(report.exit_code(), 0);
}

#[test]
fn a_network_step_is_not_run_without_online() {
    let log: Log = Rc::default();
    let steps = vec![
        step(&log, "lookup", true, done("never")),
        step(&log, "rip", false, done("b")),
    ];
    let report = run_steps(steps, &mut (), false);
    assert_eq!(*log.borrow(), ["rip"]);
    assert_eq!(report.steps[0].outcome, "skipped");
    assert!(report.steps[0].detail.contains("--online"));
    assert!(report.requests.is_empty());
    assert!(matches!(report.end, End::Completed));
}

#[test]
fn a_skipped_step_does_not_stop_the_run() {
    let log: Log = Rc::default();
    let steps = vec![
        step(
            &log,
            "scan",
            false,
            StepOutcome::Skipped("probe failed".into()),
        ),
        step(&log, "rip", false, done("b")),
    ];
    let report = run_steps(steps, &mut (), true);
    assert_eq!(*log.borrow(), ["scan", "rip"]);
    assert_eq!(report.steps[0].outcome, "skipped");
    assert_eq!(report.steps[0].detail, "probe failed");
}

#[test]
fn a_choice_stops_the_run_and_later_steps_are_recorded_as_not_run() {
    let log: Log = Rc::default();
    let steps = vec![
        step(
            &log,
            "lookup",
            true,
            StepOutcome::NeedsChoice("3 candidates".into()),
        ),
        step(&log, "rip", false, done("b")),
        step(&log, "cue", false, done("c")),
    ];
    let report = run_steps(steps, &mut (), true);
    assert_eq!(*log.borrow(), ["lookup"]);
    assert_eq!(report.steps[0].outcome, "needs_choice");
    assert_eq!(report.steps[1].outcome, "skipped");
    assert!(
        report.steps[1].detail.contains("lookup"),
        "{:?}",
        report.steps[1]
    );
    assert_eq!(report.steps.len(), 3);
    assert!(matches!(report.end, End::NeedsChoice { .. }));
    assert_eq!(report.exit_code(), 2);
}

#[test]
fn a_failure_stops_the_run() {
    let log: Log = Rc::default();
    let steps = vec![
        step(&log, "rip", false, StepOutcome::Failed("no offset".into())),
        step(&log, "cue", false, done("c")),
    ];
    let report = run_steps(steps, &mut (), true);
    assert_eq!(*log.borrow(), ["rip"]);
    assert_eq!(report.steps[0].outcome, "failed");
    assert_eq!(report.steps[1].outcome, "skipped");
    assert!(matches!(report.end, End::Failed { .. }));
    assert_eq!(report.exit_code(), 3);
}

#[test]
fn requests_a_step_made_are_collected() {
    let log: Log = Rc::default();
    let out = StepOutcome::Done {
        detail: "x".into(),
        files: vec![],
        requests: vec![RequestEntry {
            host: "musicbrainz.org".into(),
            purpose: "disc lookup".into(),
        }],
    };
    let report = run_steps(vec![step(&log, "lookup", true, out)], &mut (), true);
    assert_eq!(report.requests.len(), 1);
    assert_eq!(report.requests[0].host, "musicbrainz.org");
}

#[test]
fn an_observer_sees_each_step_start_and_finish_in_order() {
    let log: Log = Rc::default();
    let steps = vec![
        step(&log, "a", false, done("x")),
        step(&log, "net", true, done("never")),
        step(&log, "b", false, StepOutcome::Failed("boom".into())),
        step(&log, "c", false, done("y")),
    ];
    let mut seen: Vec<(String, String, String)> = Vec::new();
    run_steps_observed(steps, &mut (), false, &mut |n, st, d| {
        seen.push((n.to_string(), st.to_string(), d.to_string()))
    });
    let states: Vec<(&str, &str)> = seen
        .iter()
        .map(|(n, s, _)| (n.as_str(), s.as_str()))
        .collect();
    assert_eq!(
        states,
        [
            ("a", "started"),
            ("a", "done"),
            ("net", "skipped"),
            ("b", "started"),
            ("b", "failed"),
            ("c", "skipped"),
        ]
    );
    assert_eq!(seen[1].2, "x");
    assert_eq!(seen[4].2, "boom");
    assert!(seen[5].2.contains("stopped at b"));
}
