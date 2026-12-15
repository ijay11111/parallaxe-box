//! No sockets. Cancel deterministically at the transport boundary.
use parallaxe_core::{
    contracts::{EventName, Termination},
    probe::{BoxFuture, FetchOutcome, FetchRequest, Transport, TransportProgress},
    reports, runtime, CheckOptions, Registry,
};
use std::sync::Arc;
use tokio::sync::watch;

struct Interrupt {
    submitted: u32,
    cancel: watch::Sender<bool>,
}
impl Transport for Interrupt {
    fn fetch<'a>(&'a self, _: FetchRequest) -> BoxFuture<'a, FetchOutcome> {
        unreachable!()
    }
    fn fetch_tracked<'a>(
        &'a self,
        req: FetchRequest,
        progress: &'a TransportProgress,
    ) -> BoxFuture<'a, FetchOutcome> {
        Box::pin(async move {
            progress.resolving();
            for hop in 0..self.submitted {
                progress.submitted(req.family, hop);
                if hop + 1 < self.submitted {
                    progress.headers(302);
                }
            }
            self.cancel.send_replace(true);
            std::future::pending().await
        })
    }
}

#[tokio::test]
async fn cancelled_during_dns_waiting_for_headers_and_second_hop() {
    let mut reg = Registry::embedded().unwrap();
    reg.set_distribution_mode(true);
    let opts = CheckOptions {
        targets: vec!["google.books".into(), "google.drive".into()],
        inter_target_interval_ms: Some(2000),
        ..Default::default()
    };
    for submitted in 0..=2 {
        let (cancel, rx) = watch::channel(false);
        let out = runtime::run_check_streaming(
            &reg,
            &opts,
            Some(Arc::new(Interrupt { submitted, cancel })),
            true,
            None,
            rx,
            None,
        )
        .await
        .unwrap();
        let report = out.report;
        assert_eq!(report.termination, Termination::Cancelled);
        assert_eq!(report.network_request_count, submitted as u64);
        assert_eq!(report.transport_ledger.len(), 1);
        let group = &report.transport_ledger[0];
        assert_eq!(group.owner, "google.books");
        assert_eq!(group.dns_lookups, 1);
        assert_eq!(group.submissions(), submitted as u64);
        assert_eq!(group.responses(), submitted.saturating_sub(1) as u64);
        if submitted > 0 {
            let last = group.exchanges.last().unwrap();
            assert_eq!(last.hop, submitted - 1);
            assert!(last.status.is_none() && last.headers_ms.is_none());
        }
        if submitted == 2 {
            assert_eq!(group.exchanges[0].status, Some(302));
        }
        assert_eq!(report.results[1].request_count, 0);
        assert_eq!(
            out.events
                .iter()
                .filter(|e| e.event == EventName::TargetStarted)
                .count(),
            1
        );
        let json = serde_json::to_string(&report).unwrap();
        assert_eq!(
            reports::validate_imported_report(&json)
                .unwrap()
                .transport_ledger,
            report.transport_ledger
        );
        let mut bad = report;
        bad.transport_ledger[0].owner = "not-in-report".into();
        assert!(reports::validate_imported_report(&serde_json::to_string(&bad).unwrap()).is_err());
    }
}

#[tokio::test]
async fn empty_admission_skips_prep_dns_http_and_rejects_changed_scope() {
    let mut registry = Registry::embedded().unwrap();
    let mut opts = CheckOptions {
        targets: vec!["google.books".into()],
        run_id: Some("scope".into()),
        ..Default::default()
    };
    let manifest = runtime::preflight_gate(&registry, &opts).unwrap().manifest;
    assert!(manifest.admitted_ids.is_empty() && manifest.prepared_urls.is_empty());
    opts.confirmed_manifest = Some(Arc::new(manifest));
    let prep = runtime::prepare_network(&registry, &opts).await.unwrap();
    assert!(prep.candidates.is_empty() && prep.routes.is_empty());
    let report = runtime::run_check(&registry, &opts, None, true, None)
        .await
        .unwrap()
        .report;
    assert!(report.transport_ledger.is_empty());
    assert_eq!(report.network_request_count, 0);
    assert_eq!(report.coverage.selected_count, 1);
    assert_eq!(report.exit_code, 3);
    registry.set_distribution_mode(true);
    assert!(runtime::preflight_gate(&registry, &opts).is_err());
    assert!(runtime::run_check(&registry, &opts, None, true, None)
        .await
        .is_err());
}

fn confirmed_pair() -> (Registry, CheckOptions) {
    let mut registry = Registry::embedded().unwrap();
    registry.set_distribution_mode(true);
    let owner = "google.drive".to_owned();
    let alias = registry
        .import_user_target_replacing(
            parallaxe_core::targets::UserTargetImportInput {
                id: Some("user.shared".into()),
                url: registry.get(&owner).unwrap().raw.url.clone(),
                surface: None,
                signals: vec!["rule.http".into()],
                allow_insecure_http: false,
                user_group: None,
            },
            true,
            true,
        )
        .unwrap();
    let mut opts = CheckOptions {
        run_id: Some("shared".into()),
        targets: vec![owner, alias.id.clone()],
        ..Default::default()
    };
    registry
        .authorize_session_once_for_run(&[alias.id], true, opts.run_id.clone(), 60, None)
        .unwrap();
    let manifest = runtime::preflight_gate(&registry, &opts).unwrap().manifest;
    assert_eq!(manifest.admitted_ids, opts.targets);
    assert_eq!(manifest.prepared_urls.len(), 1);
    opts.confirmed_manifest = Some(Arc::new(manifest));
    (registry, opts)
}

#[tokio::test]
async fn interrupted_shared_request_bills_only_owner() {
    let (registry, opts) = confirmed_pair();
    assert_eq!(
        runtime::network_plan(&registry, &opts)
            .unwrap()
            .logical_probes,
        1
    );
    let (cancel, rx) = watch::channel(false);
    let out = runtime::run_check_streaming(
        &registry,
        &opts,
        Some(Arc::new(Interrupt {
            submitted: 1,
            cancel,
        })),
        true,
        None,
        rx,
        None,
    )
    .await
    .unwrap();
    let report = out.report;
    assert_eq!(report.termination, Termination::Cancelled);
    assert_eq!(report.transport_ledger.len(), 1);
    assert_eq!(report.transport_ledger[0].owner, opts.targets[0]);
    assert_eq!(report.network_request_count, 1);
    assert_eq!(report.results.len(), 2);
    assert_eq!(report.results[0].request_count, 1);
    assert_eq!(report.results[1].request_count, 0);
    assert!(registry.active_session_grant_snapshot().is_none());
}

#[tokio::test]
async fn revoked_confirmation_rejects_before_preparation_and_run_started() {
    let (registry, opts) = confirmed_pair();
    registry.revoke_session_grant_for_run("shared");
    assert!(runtime::preflight_gate(&registry, &opts).is_err());
    assert!(runtime::prepare_network(&registry, &opts).await.is_err());
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let (cancel, rx) = watch::channel(false);
    let err = runtime::run_check_streaming(
        &registry,
        &opts,
        Some(Arc::new(Interrupt {
            submitted: 1,
            cancel,
        })),
        true,
        None,
        rx,
        Some(tx),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("preflight"));
    assert!(events.try_recv().is_err());
}
