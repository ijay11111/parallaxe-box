//! All requests end in this in-memory transport. No sockets, DNS, or proxy preparation.
use parallaxe_core::{
    contracts::{reason, Attempt, EventName, State, Termination},
    probe::{
        BoxFuture, FetchOutcome, FetchRequest, Transport, TransportError, TransportErrorKind,
        TransportProgress,
    },
    runtime::{self, RunOutput},
    CheckOptions, Registry,
};
use std::{collections::HashMap, sync::Arc, time::Duration};
use time::OffsetDateTime;
use tokio::{
    sync::{mpsc, watch},
    time::{sleep, Instant},
};

#[derive(Clone, Copy)]
enum Step {
    Reply(u16, u64),
    Hang,
    Fail,
    Panic,
}

struct Script(HashMap<&'static str, Step>);
impl Transport for Script {
    fn fetch<'a>(&'a self, _: FetchRequest) -> BoxFuture<'a, FetchOutcome> {
        unreachable!()
    }

    fn fetch_tracked<'a>(
        &'a self,
        req: FetchRequest,
        progress: &'a TransportProgress,
    ) -> BoxFuture<'a, FetchOutcome> {
        Box::pin(async move {
            let start = Instant::now();
            progress.resolving();
            let step = self.0[req.target_id.as_str()];
            if matches!(step, Step::Fail) {
                return FetchOutcome::failure(
                    TransportError {
                        kind: TransportErrorKind::Resolve,
                        stage: "RESOLVE",
                    },
                    vec![],
                    0,
                );
            }
            progress.submitted(req.family, 0);
            sleep(Duration::from_millis(20)).await;
            let (status, body_ms) = match step {
                Step::Reply(code, ms) => (code, ms),
                Step::Panic => panic!("private-panic-payload"),
                Step::Hang => std::future::pending().await,
                Step::Fail => unreachable!(),
            };
            let first_byte_ms = start.elapsed().as_millis() as u64;
            progress.headers(status);
            if body_ms != 0 {
                sleep(Duration::from_millis(body_ms)).await;
            }
            FetchOutcome {
                destination: Default::default(),
                status: Some(status),
                content_type: Some("text/html".into()),
                location: None,
                body: b"<html><title>Google Books</title></html>".to_vec(),
                complete: true,
                truncated: false,
                attempts: vec![Attempt {
                    family: req.family,
                    phase: "HTTP_RESPONSE".into(),
                    connect_ms: None,
                    first_byte_ms: Some(first_byte_ms),
                    http_status: Some(status),
                    fallback: false,
                    request_sent: true,
                }],
                request_count: 1,
                error: None,
                observed_family: None,
                redirect_hops: vec![],
            }
        })
    }
}

async fn run(
    steps: &[(&'static str, Step)],
    interval: u64,
    timeout: u64,
    cancel_after: Option<u64>,
) -> RunOutput {
    let mut registry = Registry::embedded().unwrap();
    registry.set_distribution_mode(true);
    let options = CheckOptions {
        targets: steps.iter().rev().map(|(id, _)| id.to_string()).collect(),
        timeout_ms: Some(timeout),
        min_interval_ms: Some(0),
        inter_target_interval_ms: Some(interval),
        ..Default::default()
    };
    let (cancel, rx) = watch::channel(false);
    if let Some(ms) = cancel_after {
        let tx = cancel.clone();
        tokio::spawn(async move {
            sleep(Duration::from_millis(ms)).await;
            tx.send_replace(true);
        });
    }
    let (events, mut stream) = mpsc::unbounded_channel();
    let out = runtime::run_check_streaming(
        &registry,
        &options,
        Some(Arc::new(Script(steps.iter().copied().collect()))),
        true,
        None,
        rx,
        Some(events),
    )
    .await
    .unwrap();
    let mut streamed = Vec::new();
    while let Some(event) = stream.recv().await {
        streamed.push(event);
    }
    assert_eq!(
        serde_json::to_value(&out.events).unwrap(),
        serde_json::to_value(&streamed).unwrap()
    );
    assert_eq!(out.events[0].event, EventName::RunStarted);
    assert_eq!(
        out.events
            .iter()
            .filter(|e| matches!(e.event, EventName::RunFinished | EventName::RunCancelled))
            .count(),
        1
    );
    let last = out.events.last().unwrap();
    assert_eq!(
        last.event,
        if out.report.termination == Termination::Cancelled {
            EventName::RunCancelled
        } else {
            EventName::RunFinished
        }
    );
    assert_eq!(
        last.payload["report"],
        serde_json::to_value(&out.report).unwrap()
    );
    let coverage = &out.events[out.events.len() - 2];
    assert_eq!(coverage.event, EventName::CoverageUpdated);
    assert_eq!(
        coverage.payload["coverage"],
        serde_json::to_value(&out.report.coverage).unwrap()
    );
    assert_eq!(out.report.coverage.selected_count as usize, steps.len());
    assert_eq!(out.report.results.len(), steps.len());
    for (i, event) in out.events.iter().enumerate() {
        assert_eq!(event.seq, (i + 1) as u64);
    }
    for (result, (id, _)) in out.report.results.iter().zip(steps) {
        assert_eq!(result.target, *id);
        assert_eq!(
            out.events
                .iter()
                .filter(|e| e.event == EventName::TargetFinished
                    && e.payload["result"]["target"] == *id)
                .count(),
            1
        );
    }
    out
}

fn started(out: &RunOutput) -> Vec<&str> {
    out.events
        .iter()
        .filter(|e| e.event == EventName::TargetStarted)
        .map(|e| e.payload["target"].as_str().unwrap())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn headers_stop_dispatch_before_slow_body_and_keep_trigger() {
    for status in [403, 429] {
        // Search has already submitted, Scholar would start during the delayed body.
        let out = run(
            &[
                ("google.search", Step::Hang),
                ("google.books", Step::Reply(status, 800)),
                ("google.scholar", Step::Hang),
            ],
            50,
            2000,
            None,
        )
        .await;
        assert_eq!(out.report.termination, Termination::Partial);
        assert_eq!(out.report.exit_code, 3);
        assert_eq!(started(&out), ["google.search", "google.books"]);
        let results = &out.report.results;
        assert_eq!(out.report.network_request_count, 2);
        assert_eq!(results[0].request_count, 1);
        assert_eq!(results[2].request_count, 0);
        for i in [0, 2] {
            assert_eq!(results[i].reason.as_deref(), Some(reason::QOS_HTTP_STOP));
        }
        let trigger = &results[1];
        assert_eq!(trigger.state, State::Unknown);
        assert_eq!(trigger.transport.attempts[0].http_status, Some(status));
        assert_eq!(trigger.transport.attempts[0].first_byte_ms, Some(20));
        assert_eq!(trigger.duration_ms, 820);
        let finished = out
            .events
            .iter()
            .find(|e| {
                e.event == EventName::TargetFinished
                    && e.payload["result"]["target"] == "google.books"
            })
            .unwrap();
        assert_eq!(finished.payload["queue_ms"], 50);
        let exchange = &out.report.transport_ledger[1].exchanges[0];
        assert_eq!(exchange.headers_ms.unwrap() - exchange.submitted_ms, 20);
        assert_eq!(results[0].duration_ms, 70);
        assert_eq!(results[2].duration_ms, 0);
        assert_eq!(out.report.wall_duration_ms, 870);
        assert_eq!(out.report.coverage.covered.len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn first_effective_stop_survives_later_cancel_or_timeout() {
    let steps = [
        ("google.books", Step::Reply(429, 800)),
        ("google.scholar", Step::Hang),
    ];
    for (timeout, cancel) in [(1000, Some(40)), (40, None)] {
        let out = run(&steps, 50, timeout, cancel).await;
        assert_eq!(out.report.termination, Termination::Partial);
        assert_eq!(
            out.report.results[0].reason.as_deref(),
            Some(reason::RATE_LIMITED)
        );
        assert_eq!(
            out.report.results[0].transport.attempts[0].http_status,
            Some(429)
        );
        assert_eq!(
            out.report.results[1].reason.as_deref(),
            Some(reason::QOS_HTTP_STOP)
        );
        assert_eq!(out.report.network_request_count, 1);
        assert_eq!(started(&out), ["google.books"]);
    }
    let cancelled = run(&steps, 50, 15, Some(10)).await;
    assert_eq!(cancelled.report.termination, Termination::Cancelled);
    assert!(cancelled.events.last().unwrap().payload["cancel_wait_ms"].is_u64());
    assert_eq!(
        cancelled.report.results[0].reason.as_deref(),
        Some(reason::CANCELLED)
    );
    let expired = run(&steps, 50, 10, Some(15)).await;
    assert_eq!(expired.report.termination, Termination::GlobalTimeout);
    assert_eq!(
        expired.report.results[0].reason.as_deref(),
        Some(reason::GLOBAL_TIMEOUT)
    );
    assert_eq!(expired.report.exit_code, 3);
}

#[tokio::test(start_paused = true)]
async fn worker_failure_drains_prior_evidence_and_outweighs_anomaly() {
    let out = run(
        &[
            ("google.search", Step::Fail),
            ("google.books", Step::Reply(200, 0)),
            ("google.drive", Step::Hang),
            ("google.youtube", Step::Panic),
            ("google.play", Step::Hang),
        ],
        50,
        2000,
        None,
    )
    .await;
    assert_eq!(out.report.termination, Termination::Failed);
    assert_eq!(out.report.exit_code, 1);
    assert_eq!(out.report.results[0].state, State::LocalPathError);
    assert!(!out.report.results[1].evidence.is_empty());
    assert_eq!(out.report.network_request_count, 3);
    assert_eq!(out.report.coverage.covered.len(), 2);
    assert_eq!(out.report.wall_duration_ms, 120);
    assert!(!started(&out).contains(&"google.play"));
    let missing: Vec<_> = out
        .report
        .coverage
        .uncovered
        .iter()
        .filter(|u| u.selected)
        .collect();
    assert_eq!(missing.len(), 3);
    for (i, row) in missing.iter().enumerate() {
        assert_eq!(row.reason, reason::TRANSPORT_TASK_FAILED);
        assert_eq!(row.target, out.report.results[i + 2].target);
    }
    let errors: Vec<_> = out
        .events
        .iter()
        .filter(|e| e.event == EventName::Error)
        .collect();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].payload["code"], reason::TRANSPORT_TASK_FAILED);
    assert!(!serde_json::to_string(&out.events)
        .unwrap()
        .contains("private-panic-payload"));
}

#[tokio::test(start_paused = true)]
async fn cancellation_keeps_completed_anomaly_and_its_exit_code() {
    let out = run(
        &[
            ("google.search", Step::Fail),
            ("google.scholar", Step::Hang),
        ],
        50,
        200,
        Some(90),
    )
    .await;
    assert_eq!(out.report.termination, Termination::Cancelled);
    assert_eq!(out.report.exit_code, 2);
    assert_eq!(out.report.results[0].state, State::LocalPathError);
    assert_eq!(
        out.report.results[1].reason.as_deref(),
        Some(reason::CANCELLED)
    );
}

#[tokio::test(start_paused = true)]
async fn duration_excludes_queue_and_fixture_utc_stays_injected() {
    let out = run(&[("google.books", Step::Reply(200, 800))], 0, 2000, None).await;
    let result = &out.report.results[0];
    assert_eq!(out.report.termination, Termination::Complete);
    assert_eq!(out.report.exit_code, 0);
    assert_eq!(result.transport.attempts[0].first_byte_ms, Some(20));
    assert_eq!(result.duration_ms, 820);
    let finish = out
        .events
        .iter()
        .find(|e| e.event == EventName::TargetFinished)
        .unwrap();
    assert_eq!(finish.payload["queue_ms"], 0);
    assert!(finish.payload["parse_ms"].is_u64());
    let timestamp =
        |s: &str| OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).unwrap();
    let observed = timestamp(&result.evidence[0].observed_at);
    assert!(observed > timestamp(&out.events[0].ts));
    assert!(observed <= timestamp(&finish.ts));
    assert_ne!(out.events[0].ts, out.events.last().unwrap().ts);
    let now = OffsetDateTime::UNIX_EPOCH;
    let replay = runtime::replay_fixture(
        &Registry::embedded().unwrap(),
        "gemini-positive",
        "fixed",
        now,
    )
    .unwrap();
    let fixed = parallaxe_core::state::format_time(now);
    assert!(replay.events.iter().all(|e| e.ts == fixed));
    assert!(replay.report.results[0]
        .evidence
        .iter()
        .all(|ev| ev.observed_at == fixed));
}

#[test]
fn event_log_resists_late_writes_and_does_not_reuse_online_start_utc() {
    use parallaxe_core::{events::EventLog, Mode, Report};
    let future = OffsetDateTime::now_utc() + time::Duration::days(1);
    let start = parallaxe_core::state::format_time(future);
    let mut log = EventLog::new("clock", false, future);
    log.run_started("ONLINE", None, "test", &[]);
    let report = Report::new("0.1.0", &start, "clock", Mode::Online);
    log.run_finished(&report);
    log.run_cancelled(&report);
    log.error("global", "LATE", "late", false, None);
    assert_eq!(log.events().len(), 2);
    assert!(log.events().iter().all(|e| e.ts != start));
    assert_eq!(log.events()[1].event, EventName::RunFinished);
}
