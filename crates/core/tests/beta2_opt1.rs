//! beta2 优化1 回归测试：覆盖 RunManifest/A2、A4 许可绑定、A6 显式离线、B1 跳转复验、C3 错误终态、E4 规则回收。

use parallaxe_core::contracts::{reason, EventName, Termination};
use parallaxe_core::manifest::{admitted_hosts, preflight};
use parallaxe_core::probe::redirect_host_allowed;
use parallaxe_core::runtime::{preflight_gate, run_check_streaming, CheckOptions};
use parallaxe_core::targets::{Registry, UserTargetImportInput};

fn load_registry() -> Registry {
    Registry::embedded().expect("embedded registry")
}

#[test]
fn b1_redirect_host_validation_blocks_private_and_third_party() {
    // 同主机与子域允许
    assert!(redirect_host_allowed(
        "user.example",
        "example.com",
        "example.com"
    ));
    assert!(redirect_host_allowed(
        "user.example",
        "example.com",
        "sub.example.com"
    ));
    // 自定义目标不得跳到第三方或 Google
    assert!(!redirect_host_allowed(
        "user.example",
        "example.com",
        "evil.com"
    ));
    assert!(!redirect_host_allowed(
        "user.example",
        "example.com",
        "accounts.google.com"
    ));
    // 内置 Google 目标允许官方域族（含 YouTube）
    assert!(redirect_host_allowed(
        "google.drive",
        "drive.google.com",
        "accounts.google.com"
    ));
    assert!(redirect_host_allowed(
        "google.youtube",
        "www.youtube.com",
        "consent.youtube.com"
    ));
    assert!(!redirect_host_allowed(
        "google.youtube",
        "www.youtube.com",
        "notyoutube.com"
    ));
    // 本机、私有、CGNAT 与 IPv6 回环一律拒绝
    for forbidden in [
        "localhost",
        "foo.localhost",
        "127.0.0.1",
        "10.0.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "[::1]",
        "[fe80::1]",
        "[fc00::1]",
    ] {
        assert!(
            !redirect_host_allowed("google.home", "www.google.com", forbidden),
            "should block private/loopback host {forbidden}"
        );
    }
}

#[test]
fn a2_and_a6_preflight_zero_hosts_when_offline_or_unadmitted() {
    let mut reg = load_registry();
    reg.set_distribution_mode(false);
    let now = time::OffsetDateTime::now_utc();
    let opts = CheckOptions {
        profile: Some("simple".to_string()),
        ..Default::default()
    };
    let pf = preflight(&reg, &opts, now).expect("preflight");
    assert!(pf.manifest.admitted_ids.is_empty());
    assert!(admitted_hosts(&pf.manifest).is_empty());
    assert!(!pf.requires_confirmation);

    // 即使在发行模式下，显式 offline_only 也必须返回零获准、零准备主机：
    // 原本会获准的 Google 目标标为 AGENT_OFFLINE_ONLY，原本未获准的对照目标保留其真实原因。
    reg.set_distribution_mode(true);
    let offline_opts = CheckOptions {
        profile: Some("simple".to_string()),
        offline_only: true,
        ..Default::default()
    };
    let pf_off = preflight(&reg, &offline_opts, now).expect("offline preflight");
    assert!(pf_off.manifest.admitted_ids.is_empty());
    assert!(pf_off.manifest.prepared_hosts.is_empty());
    assert!(pf_off
        .manifest
        .skipped
        .iter()
        .any(|(_, r)| r == reason::AGENT_OFFLINE_ONLY));
}

#[tokio::test]
async fn a6_distribution_offline_only_returns_clean_zero_network_report() {
    let mut reg = load_registry();
    reg.set_distribution_mode(true);
    let opts = CheckOptions {
        profile: Some("simple".to_string()),
        offline_only: true,
        run_id: Some("run-agent-offline".to_string()),
        ..Default::default()
    };
    let (_, cancel_rx) = tokio::sync::watch::channel(false);
    let out = run_check_streaming(&reg, &opts, None, false, None, cancel_rx, None)
        .await
        .expect("offline_only should succeed without transport");
    assert_eq!(out.report.network_request_count, 0);
    assert_eq!(out.report.termination, Termination::Complete);
    assert!(out.events.iter().any(|e| e.event == EventName::RunStarted));
    assert!(out.events.iter().any(|e| e.event == EventName::RunFinished));
}

#[tokio::test]
async fn c3_missing_transport_errors_before_run_started() {
    let mut reg = load_registry();
    reg.set_distribution_mode(true);
    let opts = CheckOptions {
        profile: Some("simple".to_string()),
        run_id: Some("run-no-transport".to_string()),
        ..Default::default()
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let (_, cancel_rx) = tokio::sync::watch::channel(false);
    let err = run_check_streaming(&reg, &opts, None, false, None, cancel_rx, Some(tx))
        .await
        .expect_err("missing transport should error when admitted > 0");
    assert!(err.to_string().contains("缺少传输端口"));
    // 关键断言（C3）：未受理错误前绝不发射 RunStarted，不留下悬空运行中记录
    assert!(
        rx.try_recv().is_err(),
        "no events should be emitted on pre-start rejection"
    );
}

#[test]
fn a4_session_grant_binds_run_id_and_expiry() {
    let mut reg = load_registry();
    reg.set_distribution_mode(false);
    let meta = reg
        .import_user_target(
            UserTargetImportInput {
                id: Some("user.demo-a4".to_string()),
                url: "https://example.com/health".to_string(),
                surface: Some("health".to_string()),
                signals: vec!["rule.http".to_string()],
                allow_insecure_http: false,
                user_group: Some("group-a".to_string()),
            },
            true,
        )
        .expect("import user target");

    let grant = reg
        .authorize_session_once_for_run(
            std::slice::from_ref(&meta.id),
            true,
            Some("run-bound-1".to_string()),
            60,
            Some("1 target".to_string()),
        )
        .expect("grant");
    assert_eq!(grant.run_id.as_deref(), Some("run-bound-1"));
    assert!(grant.expires_at.is_some());

    let now = time::OffsetDateTime::now_utc();
    // 其他 run_id 不能在预检或执行中消费该许可
    let wrong_opts = CheckOptions {
        targets: vec![meta.id.clone()],
        run_id: Some("run-other-2".to_string()),
        ..Default::default()
    };
    let pf_wrong = preflight(&reg, &wrong_opts, now).expect("pf wrong");
    assert!(pf_wrong.manifest.admitted_ids.is_empty());
    assert!(reg.take_session_grant_for_run("run-other-2", now).is_none());

    // 匹配 run_id 在有效期内可预检且被原子消费一次
    let right_opts = CheckOptions {
        targets: vec![meta.id.clone()],
        run_id: Some("run-bound-1".to_string()),
        ..Default::default()
    };
    let pf_right = preflight(&reg, &right_opts, now).expect("pf right");
    assert_eq!(pf_right.manifest.admitted_ids, vec![meta.id.clone()]);
    assert!(reg.take_session_grant_for_run("run-bound-1", now).is_some());
    assert!(reg.take_session_grant_for_run("run-bound-1", now).is_none());

    // 过期许可自动作废
    reg.authorize_session_once_for_run(
        std::slice::from_ref(&meta.id),
        true,
        Some("run-exp".to_string()),
        1,
        None,
    )
    .expect("grant exp");
    let future = now + time::Duration::seconds(120);
    assert!(reg.take_session_grant_for_run("run-exp", future).is_none());
    assert!(reg.active_session_grant_snapshot().is_none());
}

#[test]
fn a5_budget_gate_blocks_over_30_without_confirmation() {
    let mut reg = load_registry();
    reg.set_distribution_mode(true);
    let opts = CheckOptions {
        profile: Some("google-all".to_string()),
        ..Default::default()
    };
    assert!(preflight_gate(&reg, &opts).is_err());
    let confirmed = CheckOptions {
        confirm_budget: true,
        ..opts
    };
    let pf = preflight_gate(&reg, &confirmed).expect("confirmed should pass gate");
    assert!(pf.manifest.admission_count > 30);
}

#[test]
fn invalid_budget_is_rejected_before_network_preparation() {
    let registry = load_registry();
    let options = CheckOptions {
        max_concurrency: Some(0),
        ..Default::default()
    };
    assert!(preflight_gate(&registry, &options).is_err());
}
