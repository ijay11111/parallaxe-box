//! Beta2 优化1 回归测试（Batch 2 & Batch 3）：
//! 覆盖 B2, B3, B4, B5, C1, C4, C5, D2, D3, D4, D5, E1, E2, E3, E5。

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parallaxe_core::ai_bridge::{AiScope, BridgePaths, BridgeRequest, BridgeResult, ResultStatus};
use parallaxe_core::contracts::{
    Attempt, AttemptFamily, EventName, Mode, ObservedFamily, RedirectHop, Report, Termination,
};
use parallaxe_core::guard_export::{self, ExportArtifact, ExportBundle};
use parallaxe_core::import_bundle;
use parallaxe_core::linkcheck;
use parallaxe_core::plugins;
use parallaxe_core::probe::{self, BoxFuture, FetchOutcome, FetchRequest, Transport};
use parallaxe_core::proxy::{self, ProxyMode};
use parallaxe_core::reports;
use parallaxe_core::runtime::{self, CheckOptions};
use parallaxe_core::schedule;
use parallaxe_core::settings;
use parallaxe_core::signals::{self, Sample};
use parallaxe_core::targets::{Budget, Registry};
use parallaxe_core::verdict::{self, VerdictInput};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "parallaxe-beta2-opt23-{tag}-{}-{}",
        std::process::id(),
        time::OffsetDateTime::now_utc().unix_timestamp_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// B2：302 跳转后落地 200 时仍保留首跳 `redirect_hops`、`redirect_host` 与 `redirect_param` 证据，
/// 且被边界拦截的跳转会写入 `REDIRECT_BLOCKED` 风险标记。
#[test]
fn b2_redirect_302_to_200_preserves_hops_and_signals() {
    let reg = Registry::embedded().expect("registry");
    let target = reg.get("google.news").expect("google.news");
    let hops = vec![
        RedirectHop {
            hop: 0,
            status: 302,
            host: "news.google.com".to_string(),
            location_host: Some("news.google.com".to_string()),
            location_path: Some("/home".to_string()),
            blocked_reason: None,
        },
        RedirectHop {
            hop: 1,
            status: 200,
            host: "news.google.com".to_string(),
            location_host: None,
            location_path: None,
            blocked_reason: None,
        },
    ];
    let outcome = FetchOutcome {
        destination: Default::default(),
        status: Some(200),
        content_type: Some("text/html; charset=utf-8".to_string()),
        location: Some("https://news.google.com/home?hl=ja&gl=JP&ceid=JP:ja".to_string()),
        body: b"<html><title>Google News</title></html>".to_vec(),
        complete: true,
        truncated: false,
        attempts: vec![Attempt {
            family: AttemptFamily::V4,
            phase: "HTTP_RESPONSE".to_string(),
            connect_ms: Some(1),
            first_byte_ms: Some(5),
            http_status: Some(200),
            fallback: false,
            request_sent: true,
        }],
        request_count: 2,
        error: None,
        observed_family: Some(ObservedFamily::V4),
        redirect_hops: hops.clone(),
    };
    let sample = Sample::from_outcome(&outcome);
    let eval = signals::evaluate(
        &reg,
        target,
        &sample,
        "path-system",
        "2026-12-01T00:00:00Z",
        true,
    );
    assert!(
        eval.evidence
            .iter()
            .any(|e| e.claim == "edition.gl" && e.value == "JP"),
        "302 → 200 后首跳 gl=JP 仍须提取：{:?}",
        eval.evidence
    );

    // 越界跳转被拦截时标记 REDIRECT_BLOCKED。
    let mut blocked_outcome = outcome.clone();
    blocked_outcome.redirect_hops = vec![RedirectHop {
        hop: 0,
        status: 302,
        host: "news.google.com".to_string(),
        location_host: Some("evil.example".to_string()),
        location_path: Some("/trap".to_string()),
        blocked_reason: Some("REDIRECT_OUT_OF_SCOPE".to_string()),
    }];
    let store = parallaxe_core::state::NullStore::default();
    let result = verdict::decide(VerdictInput {
        registry: &reg,
        target,
        evaluation: &eval,
        outcome: &blocked_outcome,
        path: &parallaxe_core::Path::system("path-system"),
        path_diagnostic: parallaxe_core::network::PathDiagnostic::System,
        fixture: true,
        now: time::OffsetDateTime::now_utc(),
        store: &store,
        expectation: None,
        capability_unsupported: None,
        cancelled: false,
        global_timeout: false,
    });
    assert_eq!(result.transport.redirect_hops.len(), 1);
    assert!(result
        .risk_signal
        .markers
        .iter()
        .any(|m| m == "REDIRECT_BLOCKED"));
}

async fn spawn_http_once(response: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });
    format!("http://{addr}/proxy.pac?token=secret-pac-token")
}

/// B3 + D3：PAC 按精确 URL 区分同主机不同路径；禁止重定向；SOCKS 与含凭据代理显式拒绝不静默直连；
/// 且 note 中绝不泄露原始 PAC URL 或查询凭据。
#[tokio::test]
async fn b3_pac_exact_url_same_host_and_no_silent_downgrade() {
    // 1) 同主机两条不同路径分流到不同路由。
    let pac_body = r#"function FindProxyForURL(url, host) {
        if (shExpMatch(url, "*/alpha*")) return "PROXY 127.0.0.1:7890";
        return "DIRECT";
    }"#;
    let resp = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            pac_body.len(),
            pac_body
        )
        .into_boxed_str(),
    );
    let pac_url = spawn_http_once(resp).await;
    let targets = vec![
        (
            "same.example".to_string(),
            "https://same.example/alpha".to_string(),
        ),
        (
            "same.example".to_string(),
            "https://same.example/beta".to_string(),
        ),
    ];
    let prep = proxy::prepare_for_urls(ProxyMode::Pac, None, Some(&pac_url), &targets)
        .await
        .expect("pac exact url prep");
    assert_eq!(
        prep.url_routes
            .get("https://same.example/alpha")
            .cloned()
            .flatten()
            .as_deref(),
        Some("http://127.0.0.1:7890")
    );
    assert_eq!(
        prep.url_routes
            .get("https://same.example/beta")
            .cloned()
            .flatten(),
        None
    );
    // D3：note 已脱敏，不含原始 PAC URL 或 secret-pac-token。
    assert!(
        !prep.note.contains("secret-pac-token") && !prep.note.contains("127.0.0.1"),
        "PAC note 不应泄露原始 URL 或代理端点：{}",
        prep.note
    );

    // 2) PAC 返回 302 重定向 → 必须拒绝。
    let redir_url = spawn_http_once(
        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1/other.pac\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    )
    .await;
    let err = proxy::prepare_for_urls(ProxyMode::Pac, None, Some(&redir_url), &targets)
        .await
        .expect_err("PAC 重定向必须拒绝");
    assert!(err.to_string().contains("重定向"), "{err}");

    // 3) PAC 返回 SOCKS → 必须显式报错停止，不能静默回退直连。
    let socks_pac = r#"function FindProxyForURL(url, host) { return "SOCKS5 127.0.0.1:1080"; }"#;
    let socks_resp = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            socks_pac.len(),
            socks_pac
        )
        .into_boxed_str(),
    );
    let socks_url = spawn_http_once(socks_resp).await;
    let err = proxy::prepare_for_urls(ProxyMode::Pac, None, Some(&socks_url), &targets)
        .await
        .expect_err("PAC SOCKS 必须显式拒绝");
    assert!(err.to_string().contains("SOCKS"), "{err}");

    // 4) PAC 返回带凭据代理 → 必须显式拒绝。
    let cred_pac =
        r#"function FindProxyForURL(url, host) { return "PROXY user:pass@127.0.0.1:7890"; }"#;
    let cred_resp = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            cred_pac.len(),
            cred_pac
        )
        .into_boxed_str(),
    );
    let cred_url = spawn_http_once(cred_resp).await;
    assert!(
        proxy::prepare_for_urls(ProxyMode::Pac, None, Some(&cred_url), &targets)
            .await
            .is_err(),
        "PAC 含凭据代理必须拒绝"
    );
}

/// B4：零准入下的 `network_plan` 明确输出 0 获准、0 逻辑探测、0 预计新连接、无需预算确认。
#[test]
fn b4_network_plan_zero_admission_reports_zero_allowed_actions() {
    let reg = Registry::embedded().expect("registry");
    let options = CheckOptions {
        profile: Some("google-all".to_string()),
        plan: true,
        ..Default::default()
    };
    let preview = runtime::network_plan(&reg, &options).expect("plan");
    assert_eq!(preview.target_count, 107);
    assert_eq!(preview.selected_count, 107);
    assert_eq!(preview.admitted_count, 0);
    assert_eq!(preview.skipped_count, 107);
    assert_eq!(preview.logical_probes, 0);
    assert_eq!(preview.estimated_new_connections, 0);
    assert_eq!(preview.estimated_admitted_wall_ms, 0);
    assert!(!preview.requires_confirmation);
}

struct PeakTrackerTransport {
    in_flight: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

impl Transport for PeakTrackerTransport {
    fn allows_synthetic_admission(&self) -> bool {
        true
    }
    fn fetch<'a>(&'a self, _req: FetchRequest) -> BoxFuture<'a, FetchOutcome> {
        let in_flight = Arc::clone(&self.in_flight);
        let peak = Arc::clone(&self.peak);
        Box::pin(async move {
            let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(30)).await;
            in_flight.fetch_sub(1, Ordering::SeqCst);
            FetchOutcome {
                destination: Default::default(),
                status: Some(200),
                content_type: Some("text/plain".to_string()),
                location: None,
                body: Vec::new(),
                complete: true,
                truncated: false,
                attempts: Vec::new(),
                request_count: 1,
                error: None,
                observed_family: Some(ObservedFamily::V4),
                redirect_hops: Vec::new(),
            }
        })
    }
}

/// B5：同一主机后续任务不得早于首条任务，且 `tcp_concurrency = 1` 实际峰值严格为 1。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn b5_schedule_same_host_monotonic_and_tcp_concurrency_cap() {
    let make_req = |id: &str, host: &str| FetchRequest {
        target_id: id.to_string(),
        url: format!("https://{host}/{id}"),
        host: host.to_string(),
        method: "GET".to_string(),
        family: AttemptFamily::Auto,
        protocol: parallaxe_core::forensics::ProbeProtocol::TcpHttp,
        timeout_ms: 2000,
        max_body_bytes: 1024,
        max_redirects: 0,
    };
    let reqs = vec![
        make_req("a1", "a.example"),
        make_req("b1", "b.example"),
        make_req("b2", "b.example"),
    ];
    let budget = Budget {
        inter_target_interval_ms: 2_000,
        min_interval_ms: 100,
        max_concurrency: 4,
        tcp_concurrency: 1,
        per_host: 2,
        ..Budget::default()
    };
    let slots = schedule::plan_slots(&reqs, &budget);
    assert_eq!(slots[0].offset_ms, 0);
    assert_eq!(slots[1].offset_ms, 2_000);
    assert_eq!(
        slots[2].offset_ms, 2_100,
        "同主机第二条任务必须在首条之后（host_rank * inter_target + ordinal * min_interval）"
    );

    // tcp_concurrency = 1 时跨 3 个不同主机峰值严格为 1。
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let transport = Arc::new(PeakTrackerTransport {
        in_flight: Arc::clone(&in_flight),
        peak: Arc::clone(&peak),
    });
    let batch_reqs = vec![
        make_req("h1", "h1.example"),
        make_req("h2", "h2.example"),
        make_req("h3", "h3.example"),
    ];
    let cap_budget = Budget {
        max_concurrency: 4,
        tcp_concurrency: 1,
        min_interval_ms: 0,
        inter_target_interval_ms: 0,
        ..Budget::default()
    };
    let (_tx, rx) = watch::channel(false);
    let results = probe::run_batch(transport, batch_reqs, cap_budget, rx).await;
    assert_eq!(results.len(), 3);
    assert_eq!(
        peak.load(Ordering::SeqCst),
        1,
        "tcp_concurrency=1 峰值必须为 1"
    );
}

struct StaggeredTransport;
impl Transport for StaggeredTransport {
    fn fetch_tracked<'a>(
        &'a self,
        req: FetchRequest,
        progress: &'a probe::TransportProgress,
    ) -> BoxFuture<'a, FetchOutcome> {
        progress.submitted(req.family, 0);
        self.fetch(req)
    }
    fn allows_synthetic_admission(&self) -> bool {
        true
    }
    fn fetch<'a>(&'a self, req: FetchRequest) -> BoxFuture<'a, FetchOutcome> {
        Box::pin(async move {
            // google.books 慢（600ms），google.drive 快（15ms），google.gemini 排在队列后。
            let delay = if req.target_id == "google.books" {
                Duration::from_millis(600)
            } else {
                Duration::from_millis(15)
            };
            tokio::time::sleep(delay).await;
            FetchOutcome {
                destination: Default::default(),
                status: Some(200),
                content_type: Some("text/html".to_string()),
                location: None,
                body: b"<html>ok</html>".to_vec(),
                complete: true,
                truncated: false,
                attempts: Vec::new(),
                request_count: 1,
                error: None,
                observed_family: Some(ObservedFamily::V4),
                redirect_hops: Vec::new(),
            }
        })
    }
}

/// C1 + C4：快目标早于慢目标实时发出 TargetFinished；排队中取消的目标不伪造 TargetStarted；
/// 在途取消的慢请求保留已发计数；桥接回执对非 Complete 终态标为 Partial。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn c1_c4_realtime_streaming_and_inflight_cancel_accounting() {
    let reg = Registry::embedded().expect("registry");
    // 先跑一次完整运行（离线替身），确认不同主机上快目标 google.gemini 在事件流里早于慢目标 google.books 完成。
    let complete_opts = CheckOptions {
        targets: vec!["google.books".to_string(), "google.gemini".to_string()],
        min_interval_ms: Some(0),
        inter_target_interval_ms: Some(0),
        run_id: Some("run-c1-order".to_string()),
        ..Default::default()
    };
    let complete_admitted: HashSet<String> = complete_opts.targets.iter().cloned().collect();
    let (_c1_tx, c1_rx) = watch::channel(false);
    let out_complete = runtime::run_check_streaming(
        &reg,
        &complete_opts,
        Some(Arc::new(StaggeredTransport)),
        false,
        Some(complete_admitted),
        c1_rx,
        None,
    )
    .await
    .expect("complete");
    let finished_order: Vec<String> = out_complete
        .events
        .iter()
        .filter(|e| e.event == EventName::TargetFinished)
        .filter_map(|e| {
            e.payload
                .get("result")
                .and_then(|r| r.get("target"))
                .and_then(|t| t.as_str())
                .map(str::to_string)
        })
        .collect();
    assert_eq!(
        finished_order,
        vec!["google.gemini".to_string(), "google.books".to_string()],
        "快目标必须早于慢目标发出 TargetFinished"
    );
    // 报告仍保持确定性目录顺序。
    assert_eq!(out_complete.report.results[0].target, "google.books");
    assert_eq!(out_complete.report.results[1].target, "google.gemini");

    // 再测试取消（发行模式真实准入 + network=true）：
    // 用 inter_target_interval_ms=2000 使第 2/3 个目标尚在排队时被取消。
    let mut reg_online = Registry::embedded().expect("registry");
    reg_online.set_distribution_mode(true);
    let cancel_targets = vec![
        "google.books".to_string(),
        "google.drive".to_string(),
        "google.gemini".to_string(),
    ];

    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let cancel_opts = CheckOptions {
        targets: cancel_targets,
        inter_target_interval_ms: Some(2_000),
        run_id: Some("run-c1-cancel".to_string()),
        ..Default::default()
    };
    let handle = tokio::spawn(async move {
        runtime::run_check_streaming(
            &reg_online,
            &cancel_opts,
            Some(Arc::new(StaggeredTransport)),
            true,
            None,
            cancel_rx,
            Some(event_tx),
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(80)).await;
    let _ = cancel_tx.send(true);
    let out_cancel = handle.await.expect("join").expect("cancel run");
    let _ = event_rx.try_recv();

    assert_eq!(out_cancel.report.termination, Termination::Cancelled);
    let started_targets: Vec<String> = out_cancel
        .events
        .iter()
        .filter(|e| e.event == EventName::TargetStarted)
        .filter_map(|e| {
            e.payload
                .get("target")
                .and_then(|t| t.as_str())
                .map(str::to_string)
        })
        .collect();
    assert!(
        started_targets.contains(&"google.books".to_string()),
        "已开始执行的慢目标应有 TargetStarted"
    );
    assert!(
        !started_targets.contains(&"google.gemini".to_string()),
        "排队中被取消的目标不得伪造 TargetStarted：{started_targets:?}"
    );
    // C4：在途被取消的 google.books 已发出请求，结果与全局 network_request_count 均须保留计数。
    let books_rec = out_cancel
        .report
        .results
        .iter()
        .find(|r| r.target == "google.books")
        .expect("books result");
    assert_eq!(
        books_rec.request_count, 1,
        "在途取消的慢目标须保留 request_count=1"
    );
    assert!(
        out_cancel.report.network_request_count >= 1,
        "在途被取消的请求不得少计：{}",
        out_cancel.report.network_request_count
    );

    // C4 桥接回执：Partial 终态报告必须回传 ResultStatus::Partial，而非 Completed。
    let req = BridgeRequest::new(AiScope::for_profile("simple", "test"), 3_500, 5).expect("req");
    let mut partial_report =
        Report::new("0.1.0", "2026-12-01T00:00:00Z", "run-partial", Mode::Online);
    partial_report.termination = Termination::GlobalTimeout;
    let bridge_res = BridgeResult::completed(&req, partial_report, false);
    assert_eq!(bridge_res.status, ResultStatus::Partial);
    assert_eq!(bridge_res.termination, Some(Termination::GlobalTimeout));
}

/// C5：链路体检在传入多目标历史报告与单目标选集时，严格只保留选中目标行。
#[test]
fn c5_linkcheck_scoped_restricts_rows_to_selected_targets() {
    let reg = Registry::embedded().expect("registry");
    let mut rep = Report::new("0.1.0", "2026-12-01T00:00:00Z", "run-hist", Mode::Online);
    for id in ["google.books", "google.drive", "google.gemini"] {
        let out = runtime::replay_fixture(
            &reg,
            "books-missing",
            &format!("r-{id}"),
            time::OffsetDateTime::now_utc(),
        )
        .expect("fixture");
        let mut r = out.report.results[0].clone();
        r.target = id.to_string();
        rep.results.push(r);
    }
    let scoped = linkcheck::analyze_scoped(
        &reg,
        &rep,
        &["google.books".to_string()],
        "2026-12-01T00:00:00Z".to_string(),
        false,
    );
    assert_eq!(scoped.rows.len(), 1);
    assert_eq!(scoped.rows[0].target, "google.books");
}

/// D2：Guard 批量导出中途失败时完整恢复原有用户文件且不留临时文件。
#[test]
fn d2_guard_write_bundle_atomic_preserves_existing_files_on_failure() {
    let dir = temp_dir("d2");
    let existing = dir.join("parallaxe-block.yaml");
    std::fs::write(&existing, "USER_ORIGINAL_CONFIG\n").expect("seed existing");
    // 制造第二个工件的同名目录，强制第二项提交失败以验证回滚恢复。
    std::fs::create_dir_all(dir.join("parallaxe-block-merge.yaml")).expect("seed dir conflict");

    let bundle = ExportBundle {
        schema: guard_export::EXPORT_SCHEMA.to_string(),
        generated_at: "2026-12-01T00:00:00Z".to_string(),
        plan_id: "plan-d2".to_string(),
        source_run_id: Some("run-d2".to_string()),
        format: "CLASH".to_string(),
        mode: "PROVIDER".to_string(),
        applied: false,
        domains: vec!["books.google.com".to_string()],
        warnings: Vec::new(),
        warning_codes: Vec::new(),
        note: String::new(),
        artifacts: vec![
            ExportArtifact {
                name: "parallaxe-block.yaml".to_string(),
                content: "NEW_CONTENT\n".to_string(),
                warning: None,
            },
            ExportArtifact {
                name: "parallaxe-block-merge.yaml".to_string(),
                content: "SECOND_CONTENT\n".to_string(),
                warning: None,
            },
        ],
    };

    let err =
        guard_export::write_bundle_atomic(&dir, &bundle).expect_err("must fail on dir conflict");
    assert!(!err.is_empty());
    assert_eq!(
        std::fs::read_to_string(&existing).expect("read restored"),
        "USER_ORIGINAL_CONFIG\n",
        "原有用户文件必须原样恢复，绝不可被删除或损坏"
    );
    // 确认无残留 .tmp- / .bak- 文件。
    for entry in std::fs::read_dir(&dir).expect("read dir").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(
            !name.contains(".tmp-") && !name.contains(".bak-"),
            "发现残留临时文件：{name}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// D3 + D4：统一脱敏投影与外部报告校验（拒绝非法 schema/时间戳，剥离外部 plans）。
#[test]
fn d3_d4_unified_redaction_and_imported_report_validation() {
    assert_eq!(
        reports::sanitize_url_for_public("https://user:pass@example.com/a/b?token=123#frag"),
        "https://example.com/a/b"
    );

    let reg = Registry::embedded().expect("registry");
    let mut rep = runtime::replay_fixture(
        &reg,
        "gemini-positive",
        "r-d4",
        time::OffsetDateTime::now_utc(),
    )
    .expect("fixture")
    .report;
    rep.results[0].path.proxy_ref = Some("http://127.0.0.1:7890".to_string());
    rep.results[0].path.reason = Some("PAC http://127.0.0.1:9999/secret.pac".to_string());
    rep.plans.push(parallaxe_core::guard::preview_plan(
        "r-d4",
        Some("r-d4"),
        &["google.gemini".to_string()],
        &rep.results,
        false,
    ));

    let raw = serde_json::to_string(&rep).expect("serialize");
    let validated = reports::validate_imported_report(&raw).expect("valid report");
    assert!(
        validated.plans.is_empty(),
        "外部报告自带的 plans 必须被剥离"
    );
    assert!(validated.results[0].path.proxy_ref.is_none());
    assert!(!validated.results[0]
        .path
        .reason
        .as_deref()
        .unwrap_or("")
        .contains("secret.pac"));

    // 非法 schema 必须拒绝。
    let bad_schema = raw.replace("parallaxe.report/v1", "evil.report/v99");
    assert!(reports::validate_imported_report(&bad_schema).is_err());

    // 非法时间戳必须拒绝。
    let bad_ts = raw.replace(&rep.generated_at, "not-a-timestamp");
    assert!(reports::validate_imported_report(&bad_ts).is_err());
}

/// D5：ZIP 单角色文件超过 4 MiB 拒绝；目录插件单句柄读取校验。
#[test]
fn d5_zip_single_entry_cap_and_plugin_single_handle() {
    // 构造一个包含 4 MiB + 16 字节 targets.txt 的最小 STORED ZIP。
    let name = b"targets.txt";
    let payload = vec![b'a'; (import_bundle::MAX_TEXT_FILE_BYTES as usize) + 16];
    let crc = crc32fast::hash(&payload);
    let size = payload.len() as u32;
    let mut zip = Vec::new();
    // LFH
    zip.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes()); // STORED
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&crc.to_le_bytes());
    zip.extend_from_slice(&size.to_le_bytes());
    zip.extend_from_slice(&size.to_le_bytes());
    zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(name);
    zip.extend_from_slice(&payload);
    let cd_offset = zip.len() as u32;
    // CDH
    zip.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&crc.to_le_bytes());
    zip.extend_from_slice(&size.to_le_bytes());
    zip.extend_from_slice(&size.to_le_bytes());
    zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(name);
    let cd_size = (zip.len() as u32) - cd_offset;
    // EOCD
    zip.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&1u16.to_le_bytes());
    zip.extend_from_slice(&1u16.to_le_bytes());
    zip.extend_from_slice(&cd_size.to_le_bytes());
    zip.extend_from_slice(&cd_offset.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());

    let err = import_bundle::parse_import_zip_bytes(&zip).expect_err("超 4 MiB 单条目必须拒绝");
    assert!(err.to_string().contains("单文件上限"), "{err}");

    // 插件单句柄读取正常与超限。
    let pdir = temp_dir("d5-plugin");
    let valid_manifest = r#"{"schema":"parallaxe.plugin/v1","id":"demo-d5","name":"Demo","version":"1","author":"Test","license":"MIT","source":"https://example.com/","permissions":["report_counts"],"operations":[{"type":"coverage_badge","prefix":"Cov "}]}"#;
    std::fs::write(pdir.join("manifest.json"), valid_manifest).expect("write manifest");
    let (_bytes, manifest) = plugins::read_directory(&pdir).expect("read plugin");
    assert_eq!(manifest.id, "demo-d5");
    let _ = std::fs::remove_dir_all(&pdir);
}

/// E1 + E2 + E3 + E5：授权文件原子持久化、设置日志 1 MiB 自动压缩、新鲜度路径隔离与故障保报告、桥接原子替换。
#[tokio::test]
async fn e1_e2_e3_e5_persistence_resilience() {
    // E1：损坏的默认规则包授权文件返回显式错误。
    let e1_dir = temp_dir("e1");
    std::fs::write(e1_dir.join("default-bundle-consent.json"), "{broken json").expect("seed bad");
    let mut reg = Registry::embedded().expect("registry");
    reg.set_distribution_mode(true);
    assert!(
        reg.restore_default_bundle_state(&e1_dir).is_err(),
        "损坏的授权文件必须返回显式错误"
    );
    let _ = std::fs::remove_dir_all(&e1_dir);

    // E2：设置日志在达到 1 MiB 压缩阈值时自动压缩为单条最新记录，不会触顶 8 MiB 失败。
    let e2_dir = temp_dir("e2");
    let settings_path = e2_dir.join("settings.jsonl");
    let first = settings::update(&settings_path, |s| {
        s.theme = "light".to_string();
        Ok(())
    })
    .expect("first update");
    assert_eq!(first.theme, "light");
    let single_line = std::fs::read(&settings_path).expect("read single");
    let repeat_count = (settings::COMPACT_THRESHOLD_BYTES / single_line.len()) + 5;
    let mut big = Vec::with_capacity(single_line.len() * repeat_count);
    for _ in 0..repeat_count {
        big.extend_from_slice(&single_line);
    }
    std::fs::write(&settings_path, &big).expect("seed large log");
    assert!(big.len() >= settings::COMPACT_THRESHOLD_BYTES);

    let existing_backup = settings_path.with_extension("jsonl.bak");
    std::fs::write(&existing_backup, b"user backup").unwrap();
    let after = settings::update(&settings_path, |s| {
        s.theme = "dark".to_string();
        Ok(())
    })
    .expect("compacting update must succeed");
    assert_eq!(after.theme, "dark");
    assert_eq!(std::fs::read(existing_backup).unwrap(), b"user backup");
    let compacted_len = std::fs::metadata(&settings_path).expect("meta").len() as usize;
    assert!(
        compacted_len < 16 * 1024,
        "压缩后设置日志应缩回单条快照大小，实际为 {compacted_len} 字节"
    );
    assert_eq!(
        settings::load(&settings_path).expect("reload").theme,
        "dark"
    );
    let _ = std::fs::remove_dir_all(&e2_dir);

    // E3：残留固定 `.tmp` 不阻断新鲜度写入，且不同代理路径产生不同 path_id 指纹。
    let e3_dir = temp_dir("e3");
    std::fs::write(e3_dir.join("freshness-v1.json.tmp"), b"stale").expect("seed stale tmp");
    let reg_src = Registry::embedded().expect("registry");
    let opts_a = CheckOptions {
        targets: vec!["google.books".to_string()],
        proxy_mode: ProxyMode::Http,
        proxy: Some("http://127.0.0.1:7890".to_string()),
        proxy_path: Some("HTTP".to_string()),
        state_dir: Some(e3_dir.clone()),
        run_id: Some("run-e3-a".to_string()),
        ..Default::default()
    };
    let opts_b = CheckOptions {
        targets: vec!["google.books".to_string()],
        proxy_mode: ProxyMode::Http,
        proxy: Some("http://127.0.0.1:7891".to_string()),
        proxy_path: Some("HTTP".to_string()),
        state_dir: Some(e3_dir.clone()),
        run_id: Some("run-e3-b".to_string()),
        ..Default::default()
    };
    let admitted: HashSet<String> = ["google.books".to_string()].into_iter().collect();
    let out_a = runtime::run_check(
        &reg_src,
        &opts_a,
        Some(Arc::new(StaggeredTransport)),
        false,
        Some(admitted.clone()),
    )
    .await
    .expect("run a");
    let out_b = runtime::run_check(
        &reg_src,
        &opts_b,
        Some(Arc::new(StaggeredTransport)),
        false,
        Some(admitted),
    )
    .await
    .expect("run b");
    assert_ne!(
        out_a.report.results[0].path.path_id, out_b.report.results[0].path.path_id,
        "不同代理路线必须使用独立 path_id 指纹以隔离新鲜度历史"
    );
    let _ = std::fs::remove_dir_all(&e3_dir);

    // E5：桥接连续覆盖写与清理保持可读。
    let e5_dir = temp_dir("e5");
    let bridge = BridgePaths::with_root(&e5_dir);
    let req = BridgeRequest::new(AiScope::for_profile("simple", "e5"), 3_500, 5).expect("req");
    bridge.write_request(&req).expect("write req");
    let rep1 = Report::new("0.1.0", "2026-12-01T00:00:00Z", "r1", Mode::Online);
    let rep2 = Report::new("0.1.0", "2026-12-01T00:00:01Z", "r2", Mode::Online);
    bridge
        .write_result(&BridgeResult::completed(&req, rep1, false))
        .expect("write res 1");
    bridge
        .write_result(&BridgeResult::completed(&req, rep2, false))
        .expect("write res 2");
    let latest = bridge.read_result(&req.request_id).expect("read latest");
    assert_eq!(latest.run_id.as_deref(), Some("r2"));
    bridge.cleanup_expired();
    assert!(bridge.read_result(&req.request_id).is_some());
    let _ = std::fs::remove_dir_all(&e5_dir);
}
