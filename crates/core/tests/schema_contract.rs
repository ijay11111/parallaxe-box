//! 报告 schema 与三格式投影：字段集合、枚举、七层顺序、CSV/HTML 安全。

use parallaxe_core::contracts::{Mode, Report, State};
use parallaxe_core::reports;
use parallaxe_core::runtime::{self, CheckOptions};
use parallaxe_core::targets::Registry;

fn keys(value: &serde_json::Value) -> Vec<String> {
    value
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn report_matches_schema_field_sets() {
    let registry = Registry::embedded().expect("registry");
    let options = CheckOptions {
        fixture: Some("gemini-positive".to_string()),
        run_id: Some("run-schema".to_string()),
        ..Default::default()
    };
    let output = runtime::run_check(&registry, &options, None, false, None)
        .await
        .expect("fixture run");
    let report = serde_json::to_value(&output.report).expect("serialize");
    let mut top = keys(&report);
    top.sort();
    let expected_top = [
        "coverage",
        "exit_code",
        "generated_at",
        "mode",
        "network_request_count",
        "plans",
        "results",
        "run_id",
        "schema",
        "simulated_request_count",
        "termination",
        "tool",
        "version",
        "wall_duration_ms",
    ];
    let mut expected_top = expected_top.to_vec();
    if cfg!(target_os = "android") {
        expected_top.push("scope");
        expected_top.sort_unstable();
        assert_eq!(report["scope"], "ANDROID_SIMULATED_USER");
    }
    assert_eq!(top, expected_top);
    assert_eq!(report["schema"], "parallaxe.report/v1");
    assert_eq!(report["tool"], "parallaxe-box");
    assert_eq!(report["mode"], "FIXTURE");
    assert_eq!(report["network_request_count"], 0);
    assert_eq!(report["simulated_request_count"], 1);
    assert_eq!(report["exit_code"], 0);

    let result = &report["results"][0];
    let required = [
        "destination",
        "target",
        "state",
        "reason",
        "confidence",
        "source",
        "path",
        "duration_ms",
        "request_count",
        "evidence",
        "region_layers",
        "observed",
        "conflicts",
        "agreement",
        "transport",
        "service_observed",
        "risk_signal",
        "local_policy",
    ];
    for key in required {
        assert!(result.get(key).is_some(), "result 缺少 {key}");
    }
    let allowed: Vec<&str> = required
        .iter()
        .copied()
        .chain(
            [
                "expectation",
                "origin",
                "consent_version",
                "imported_at",
                "rule_digest",
                "eligibility_notes",
            ]
            .into_iter(),
        )
        .collect();
    for key in keys(result) {
        assert!(allowed.contains(&key.as_str()), "result 多余字段 {key}");
    }
    assert_eq!(result["state"], "OK");
    assert_eq!(result["path"]["requested_family"], "AUTO");
    assert_eq!(result["path"]["bind_status"], "NOT_REQUESTED");
    let layers = result["region_layers"].as_array().expect("layers");
    assert_eq!(layers.len(), 7);
    let names: Vec<&str> = layers
        .iter()
        .map(|layer| layer["layer"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        names,
        vec![
            "EGRESS_NETWORK",
            "SERVICE_POLICY",
            "ACCOUNT",
            "PAYMENTS",
            "PREFERENCE",
            "DEVICE",
            "CLOUD"
        ]
    );
    assert_eq!(layers[2]["value"], serde_json::Value::Null);
    assert_eq!(layers[2]["reason"], "NOT_OBSERVABLE_ANONYMOUSLY");

    let evidence = &result["evidence"][0];
    let evidence_keys = [
        "id",
        "target_id",
        "sample_id",
        "rule_id",
        "rule_version",
        "observed_at",
        "layer",
        "claim",
        "value",
        "source_type",
        "source_ref",
        "confidence",
        "path_id",
        "origin",
        "reason",
        "fixture",
        "freshness",
    ];
    for key in evidence_keys {
        assert!(evidence.get(key).is_some(), "evidence 缺少 {key}");
    }
    assert_eq!(evidence["fixture"], true);

    for event in &output.events {
        let value = serde_json::to_value(event).expect("event");
        assert_eq!(value["schema"], "parallaxe.event/v1");
        assert!(value["seq"].as_u64().unwrap_or(0) >= 1);
        assert_eq!(value["is_fixture"], true);
    }
}

#[tokio::test]
async fn empty_admission_report_is_well_formed() {
    let registry = Registry::embedded().expect("registry");
    let options = CheckOptions {
        profile: Some("google-all".to_string()),
        run_id: Some("run-empty".to_string()),
        ..Default::default()
    };
    let output = runtime::run_check(&registry, &options, None, false, None)
        .await
        .expect("check");
    let report = &output.report;
    assert!(report.results.is_empty());
    assert_eq!(report.coverage.selected_count, 107);
    assert_eq!(report.coverage.uncovered.len(), 135);
    assert!(report
        .coverage
        .uncovered
        .iter()
        .filter(|item| item.selected)
        .all(|item| item.reason != "NOT_SELECTED"));
    assert_eq!(report.network_request_count, 0);
    assert_eq!(report.exit_code, 3);
    assert_eq!(report.termination, parallaxe_core::Termination::Complete);
    // 覆盖集合互斥且覆盖全部目录 ID。
    let mut ids: Vec<&str> = report
        .coverage
        .uncovered
        .iter()
        .map(|item| item.target.as_str())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 135);
}

#[test]
fn csv_is_formula_safe_and_html_is_offline() {
    let mut report = Report::new("0.1.0", "2026-11-21T00:00:00Z", "run-format", Mode::Online);
    report.exit_code = 0;
    let mut record = parallaxe_core::contracts::ResultRecord {
        destination: Default::default(),
        target: "=cmd|<script>alert(1)</script>".to_string(),
        state: State::ReachableOnly,
        reason: Some("NO_REGION_SIGNAL".to_string()),
        confidence: parallaxe_core::Confidence::Low,
        source: Some(parallaxe_core::Source::DirectAnonymousObservation),
        path: parallaxe_core::Path::system("path-format"),
        duration_ms: 1,
        request_count: 0,
        evidence: Vec::new(),
        region_layers: parallaxe_core::verdict::all_layers_null(),
        observed: Vec::new(),
        conflicts: Vec::new(),
        agreement: Vec::new(),
        transport: parallaxe_core::TransportLayerResult {
            attempts: Vec::new(),
            path_diagnostic: Some("SYSTEM_PATH".to_string()),
            redirect_hops: Vec::new(),
        },
        service_observed: parallaxe_core::ServiceObserved {
            surface: "<script>alert(1)</script>".to_string(),
            observed_country: None,
            evidence_ids: Vec::new(),
            reason: None,
            method: None,
        },
        risk_signal: parallaxe_core::RiskSignal {
            markers: Vec::new(),
            evidence_ids: Vec::new(),
            reason: None,
        },
        local_policy: parallaxe_core::LocalPolicy {
            protected: false,
            guard_eligible: false,
            plan_id: None,
            reason: None,
        },
        expectation: None,
        origin: None,
        consent_version: None,
        imported_at: None,
        rule_digest: None,
        eligibility_notes: Vec::new(),
    };
    record.region_layers[0].value = Some("US".to_string());
    report.results.push(record);
    report.exit_code = 0;
    let csv = reports::to_csv(&report);
    assert!(csv.starts_with("target,state,reason"));
    assert!(csv.contains("\"'=cmd"), "CSV 必须防公式注入：{csv}");
    let html = reports::to_html(&report);
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(!html.contains("<script src"));
    assert!(!html.contains("fonts.googleapis.com"));
    assert!(!html.contains("cdn.jsdelivr.net"));
    assert!(html.contains("&lt;script&gt;"), "不可信文本必须转义");
    assert!(html.contains("本次未覆盖"));
    assert!(reports::to_jsonl(&[]).is_empty());
    assert_eq!(reports::usage_error_code(), 1);
}

#[test]
fn empty_selection_is_not_vacuous_success() {
    let mut report = Report::new("test", "2026-11-21T00:00:00Z", "empty", Mode::Online);
    assert_eq!(reports::aggregate_report(&report), 3);
    report.termination = parallaxe_core::Termination::Failed;
    assert_eq!(reports::aggregate_report(&report), 1);
}

fn assert_object_matches_schema_node(
    ctx: &str,
    value: &serde_json::Value,
    node: &serde_json::Value,
) {
    let obj = value
        .as_object()
        .unwrap_or_else(|| panic!("{ctx}: expected JSON object"));
    let props = node["properties"]
        .as_object()
        .unwrap_or_else(|| panic!("{ctx}: schema missing properties"));
    if let Some(req) = node.get("required").and_then(|v| v.as_array()) {
        for r in req {
            let key = r.as_str().expect("required key string");
            assert!(
                obj.contains_key(key),
                "{ctx}: serialized output missing required key '{key}'"
            );
        }
    }
    if node.get("additionalProperties").and_then(|v| v.as_bool()) == Some(false) {
        for key in obj.keys() {
            assert!(
                props.contains_key(key),
                "{ctx}: serialized key '{key}' is not declared in report-v1.schema.json"
            );
        }
    }
}

fn assert_report_matches_versioned_schema(ctx: &str, report: &Report, schema: &serde_json::Value) {
    let val = serde_json::to_value(report).expect("serialize report");
    let defs = &schema["$defs"];
    assert_object_matches_schema_node(ctx, &val, schema);
    assert_object_matches_schema_node(
        &format!("{ctx}.coverage"),
        &val["coverage"],
        &defs["coverage"],
    );
    if let Some(results) = val["results"].as_array() {
        let res_schema = &defs["result"];
        for (i, row) in results.iter().enumerate() {
            let rctx = format!("{ctx}.results[{i}]");
            assert_object_matches_schema_node(&rctx, row, res_schema);
            assert_object_matches_schema_node(&format!("{rctx}.path"), &row["path"], &defs["path"]);
            if let Some(dest) = row.get("destination") {
                assert_object_matches_schema_node(
                    &format!("{rctx}.destination"),
                    dest,
                    &defs["destination"],
                );
            }
            assert_object_matches_schema_node(
                &format!("{rctx}.transport"),
                &row["transport"],
                &res_schema["properties"]["transport"],
            );
            if let Some(attempts) = row["transport"]["attempts"].as_array() {
                for (j, a) in attempts.iter().enumerate() {
                    assert_object_matches_schema_node(
                        &format!("{rctx}.transport.attempts[{j}]"),
                        a,
                        &defs["attempt"],
                    );
                }
            }
            if let Some(hops) = row["transport"]
                .get("redirect_hops")
                .and_then(|v| v.as_array())
            {
                for (j, hop) in hops.iter().enumerate() {
                    assert_object_matches_schema_node(
                        &format!("{rctx}.transport.redirect_hops[{j}]"),
                        hop,
                        &defs["redirect_hop"],
                    );
                }
            }
            assert_object_matches_schema_node(
                &format!("{rctx}.service_observed"),
                &row["service_observed"],
                &res_schema["properties"]["service_observed"],
            );
            assert_object_matches_schema_node(
                &format!("{rctx}.risk_signal"),
                &row["risk_signal"],
                &res_schema["properties"]["risk_signal"],
            );
            assert_object_matches_schema_node(
                &format!("{rctx}.local_policy"),
                &row["local_policy"],
                &res_schema["properties"]["local_policy"],
            );
            if let Some(evs) = row["evidence"].as_array() {
                for (j, ev) in evs.iter().enumerate() {
                    assert_object_matches_schema_node(
                        &format!("{rctx}.evidence[{j}]"),
                        ev,
                        &defs["evidence"],
                    );
                    assert_object_matches_schema_node(
                        &format!("{rctx}.evidence[{j}].freshness"),
                        &ev["freshness"],
                        &defs["freshness"],
                    );
                }
            }
        }
    }
    if let Some(ledger) = val.get("transport_ledger").and_then(|v| v.as_array()) {
        for entry in ledger {
            assert_object_matches_schema_node(ctx, entry, &defs["transport_ledger_entry"]);
            for hop in entry["exchanges"].as_array().unwrap() {
                assert_object_matches_schema_node(ctx, hop, &defs["http_exchange"]);
            }
        }
    }
    if let Some(ledger) = val.get("source_ledger").and_then(|v| v.as_array()) {
        for (i, entry) in ledger.iter().enumerate() {
            assert_object_matches_schema_node(
                &format!("{ctx}.source_ledger[{i}]"),
                entry,
                &defs["source_ledger_entry"],
            );
        }
    }
    if let Some(plans) = val["plans"].as_array() {
        for (i, plan) in plans.iter().enumerate() {
            assert_object_matches_schema_node(&format!("{ctx}.plans[{i}]"), plan, &defs["plan"]);
        }
    }
}

#[test]
fn versioned_schema_file_matches_doc_and_real_rust_reports() {
    let schema_raw = include_str!("../../../docs/architecture/report-v1.schema.json");
    let schema: serde_json::Value =
        serde_json::from_str(schema_raw).expect("parse report-v1.schema.json");

    // 1) docs/architecture/02-data-model.md 嵌入的 JSON 代码块必须与版本化 schema 文件完全一致。
    let doc_raw = include_str!("../../../docs/architecture/02-data-model.md");
    let json_start = doc_raw
        .rfind("```json")
        .expect("02-data-model.md must contain ```json block");
    let after_fence = &doc_raw[json_start + "```json".len()..];
    let json_end = after_fence
        .find("\n```")
        .expect("02-data-model.md ```json block must terminate");
    let doc_schema: serde_json::Value =
        serde_json::from_str(after_fence[..json_end].trim()).expect("parse doc schema");
    assert_eq!(
        doc_schema, schema,
        "docs/architecture/02-data-model.md 与 report-v1.schema.json 发生漂移"
    );
    assert_eq!(
        schema["properties"]["schema"]["const"], "parallaxe.report/v1",
        "报告 schema 版本标识必须保持 parallaxe.report/v1 不变"
    );

    // 2) 离线回放所有内置样本，核对真实 Rust 序列化输出完全匹配 schema。
    let registry = Registry::embedded().expect("registry");
    let now = time::macros::datetime!(2026-12-14 12:00 UTC);
    for case in [
        "gemini-positive",
        "books-missing",
        "drive-login",
        "legacy-region-negative",
    ] {
        let out = runtime::replay_fixture(&registry, case, &format!("run-{case}"), now)
            .expect("replay fixture");
        let serialized = serde_json::to_value(&out.report).expect("serialize fixture report");
        assert!(
            serialized.get("source_ledger").is_none(),
            "单轮检测报告必须省略 source_ledger：{case}"
        );
        assert_report_matches_versioned_schema(case, &out.report, &schema);
    }

    // 3) 构造包含全部可选字段（scope / origin / autonomous_mode / redirect_hops / method / source_ledger）的真实 Report。
    let mut rich = runtime::replay_fixture(&registry, "gemini-positive", "run-rich", now)
        .expect("rich fixture")
        .report;
    rich.scope = Some(parallaxe_core::contracts::ObservationScope::AndroidSimulatedUser);
    rich.origin = Some(parallaxe_core::contracts::ORIGIN_AGENT_AUTONOMOUS.to_string());
    rich.autonomous_mode = Some(true);
    rich.results[0]
        .transport
        .redirect_hops
        .push(parallaxe_core::contracts::RedirectHop {
            hop: 0,
            status: 302,
            host: "gemini.google.com".to_string(),
            location_host: Some("gemini.google.com".to_string()),
            location_path: Some("/app".to_string()),
            blocked_reason: None,
        });
    let ev_refs: Vec<String> = rich.results[0]
        .evidence
        .iter()
        .map(|e| e.id.clone())
        .collect();
    rich.transport_ledger
        .push(parallaxe_core::contracts::TransportLedgerEntry {
            owner: rich.results[0].target.clone(),
            dns_lookups: 1,
            exchanges: vec![parallaxe_core::contracts::HttpExchange {
                family: parallaxe_core::AttemptFamily::Auto,
                hop: 0,
                submitted_ms: 0,
                headers_ms: Some(20),
                status: Some(302),
            }],
        });
    rich.source_ledger
        .push(parallaxe_core::contracts::SourceLedgerEntry {
            target_id: rich.results[0].target.clone(),
            source_run_id: rich.run_id.clone(),
            observed_at: "2026-12-14T11:50:00Z".to_string(),
            path_id: Some(rich.results[0].path.path_id.clone()),
            evidence_refs: ev_refs,
        });
    assert_report_matches_versioned_schema("rich-optional-fields", &rich, &schema);

    // 4) 旧报告省略 service_observed.method 同样满足 schema。
    let mut legacy = runtime::replay_fixture(&registry, "gemini-positive", "run-legacy", now)
        .expect("legacy fixture")
        .report;
    legacy.results[0].service_observed.method = None;
    let legacy_json = serde_json::to_value(&legacy).expect("serialize legacy");
    assert!(legacy_json["results"][0]["service_observed"]
        .get("method")
        .is_none());
    assert_report_matches_versioned_schema("legacy-omit-method", &legacy, &schema);
}

#[test]
fn validate_imported_report_checks_integrity_and_source_ledger() {
    let registry = Registry::embedded().expect("registry");
    let now = time::macros::datetime!(2026-12-14 12:00 UTC);
    let base = runtime::replay_fixture(&registry, "gemini-positive", "run-v1", now)
        .expect("fixture")
        .report;

    // 1) 无 source_ledger 的旧报告可正常导入，缺来源时优雅降级为「原始轮次未记录」。
    let legacy_raw = serde_json::to_string(&base).expect("serialize legacy");
    let imported_legacy = reports::validate_imported_report(&legacy_raw).expect("accept legacy");
    assert!(!imported_legacy.is_merged_view());
    assert_eq!(
        reports::source_run_label(
            &imported_legacy,
            "google.gemini",
            parallaxe_core::Locale::ZhCn
        ),
        "原始轮次未记录"
    );
    assert_eq!(
        reports::source_run_label(
            &imported_legacy,
            "google.gemini",
            parallaxe_core::Locale::EnUs
        ),
        "Original run not recorded"
    );

    // 2) 重复目标拒绝。
    let mut dup_target = base.clone();
    dup_target.results.push(base.results[0].clone());
    assert!(
        reports::validate_imported_report(&serde_json::to_string(&dup_target).unwrap()).is_err(),
        "重复目标必须拒绝"
    );

    // 3) 悬空证据引用拒绝。
    let mut dangling_ev = base.clone();
    dangling_ev.results[0]
        .observed
        .push("ev-does-not-exist".to_string());
    assert!(
        reports::validate_imported_report(&serde_json::to_string(&dangling_ev).unwrap()).is_err(),
        "悬空证据引用必须拒绝"
    );

    // 4) 覆盖集合重叠拒绝。
    let mut overlap_cov = base.clone();
    let covered_target = overlap_cov.coverage.covered[0].target.clone();
    overlap_cov
        .coverage
        .uncovered
        .push(parallaxe_core::contracts::Uncovered {
            target: covered_target,
            selected: true,
            reason: "NO_ADMISSION".to_string(),
        });
    assert!(
        reports::validate_imported_report(&serde_json::to_string(&overlap_cov).unwrap()).is_err(),
        "覆盖集合重叠必须拒绝"
    );

    // 5) 含合法 source_ledger 的合并视图报告通过校验并明确标注历史合并，本轮计数不变。
    let mut merged = base.clone();
    let ev_refs: Vec<String> = merged.results[0]
        .evidence
        .iter()
        .map(|e| e.id.clone())
        .collect();
    merged
        .source_ledger
        .push(parallaxe_core::contracts::SourceLedgerEntry {
            target_id: merged.results[0].target.clone(),
            source_run_id: "run-origin-0".to_string(),
            observed_at: "2026-12-14T11:00:00Z".to_string(),
            path_id: Some(merged.results[0].path.path_id.clone()),
            evidence_refs: ev_refs,
        });
    let validated = reports::validate_imported_report(&serde_json::to_string(&merged).unwrap())
        .expect("valid merged report");
    assert!(validated.is_merged_view());
    assert_eq!(validated.inherited_source_count(), 1);
    assert_eq!(validated.current_run_source_count(), 0);
    assert_eq!(
        reports::source_run_label(&validated, "google.gemini", parallaxe_core::Locale::ZhCn),
        "run-origin-0"
    );
    let md = reports::to_markdown(&validated, parallaxe_core::Locale::ZhCn);
    assert!(
        md.contains("历史合并视图"),
        "Markdown 必须标明历史合并视图：{md}"
    );
    assert!(
        md.contains("run-origin-0"),
        "Markdown 必须包含逐项来源：{md}"
    );
    let txt = reports::to_text(&validated, parallaxe_core::Locale::EnUs);
    assert!(
        txt.contains("Historical merged view"),
        "Text 必须标明历史合并视图：{txt}"
    );
    let html = reports::to_html(&validated);
    assert!(
        html.contains("逐项来源表"),
        "HTML 必须包含逐项来源表：{html}"
    );

    // 6) source_ledger 指向不存在的目标或悬空证据引用时拒绝。
    let mut bad_ledger = merged.clone();
    bad_ledger.source_ledger[0].target_id = "google.nonexistent".to_string();
    assert!(
        reports::validate_imported_report(&serde_json::to_string(&bad_ledger).unwrap()).is_err(),
        "来源表引用不存在目标必须拒绝"
    );
    let mut bad_ledger_ev = merged;
    bad_ledger_ev.source_ledger[0]
        .evidence_refs
        .push("ev-missing".to_string());
    assert!(
        reports::validate_imported_report(&serde_json::to_string(&bad_ledger_ev).unwrap()).is_err(),
        "来源表悬空证据引用必须拒绝"
    );
}
