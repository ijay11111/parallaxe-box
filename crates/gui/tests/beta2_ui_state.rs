//! beta2 优化1 GUI 状态机与逻辑回归测试：
//! 覆盖 F1 统一选集、D1 扩展名联动、服务状态 4 桶筛选、以及 C2 CommandBus 按 run 取消隔离。

use std::collections::BTreeSet;
use std::sync::Arc;

use parallaxe_core::contracts::State;
use parallaxe_core::runtime::{run_check, CheckOptions};
use parallaxe_core::targets::Registry;
use parallaxe_gui::commands::{CommandBus, ExportFormat, GuiCommand, WorkerMessage};
use parallaxe_gui::state::{AppState, ServiceFilterBucket};
use parallaxe_gui::theme::CheckState;
use parallaxe_gui::views::check_panel::{active_scope_run_action, ScopeMode};
use parallaxe_gui::views::timeline_view::sync_export_path_extension;
use parallaxe_gui::views::UiAction;

#[test]
fn f1_active_scope_action_matches_custom_vs_preset() {
    let mut checked = BTreeSet::new();
    checked.insert("google.books".to_string());
    checked.insert("google.gemini".to_string());

    // Custom 模式提交精确手选目标
    match active_scope_run_action(ScopeMode::Custom, "simple", &checked) {
        UiAction::RunCustomTargets(ids) => {
            assert_eq!(ids.len(), 2);
            assert!(ids.contains(&"google.books".to_string()));
            assert!(ids.contains(&"google.gemini".to_string()));
        }
        other => panic!("expected RunCustomTargets, got {other:?}"),
    }

    // 切回 Preset 模式时保留草稿但提交预设
    match active_scope_run_action(ScopeMode::Preset, "simple", &checked) {
        UiAction::RunProfile(p) => assert_eq!(p, "simple"),
        other => panic!("expected RunProfile, got {other:?}"),
    }
    assert_eq!(checked.len(), 2);
}

#[test]
fn d1_export_path_extension_preserves_dir_and_stem() {
    let mut p = r"reports\run-01.md".to_string();
    sync_export_path_extension(&mut p, ExportFormat::Csv);
    assert!(p.ends_with("run-01.csv"), "got {p}");
    sync_export_path_extension(&mut p, ExportFormat::Jsonl);
    assert!(p.ends_with("run-01.jsonl"), "got {p}");

    let mut empty = String::new();
    sync_export_path_extension(&mut empty, ExportFormat::Html);
    assert_eq!(empty, "parallaxe-report.html");
}

#[tokio::test]
async fn service_status_buckets_filter_without_mutating_totals() {
    let registry = Registry::embedded().expect("registry");
    let opts = CheckOptions {
        fixture: Some("books-missing".to_string()),
        run_id: Some("run-bucket-test".to_string()),
        ..Default::default()
    };
    let out = run_check(&registry, &opts, None, false, None)
        .await
        .expect("fixture run");
    let mut state = AppState::from_events(&out.events);
    let run = state.active_run().expect("active run");
    let total = run.ordered_results().len();
    assert!(total >= 1);

    let ok_n = run
        .ordered_results()
        .into_iter()
        .filter(|r| r.state == State::Ok)
        .count();
    let attn_n = total - ok_n;

    state.filter_bucket = ServiceFilterBucket::Ok;
    assert_eq!(
        state.filtered_results(state.active_run().unwrap()).len(),
        ok_n
    );
    state.filter_bucket = ServiceFilterBucket::Attention;
    assert_eq!(
        state.filtered_results(state.active_run().unwrap()).len(),
        attn_n
    );
    state.filter_bucket = ServiceFilterBucket::All;
    assert_eq!(
        state.filtered_results(state.active_run().unwrap()).len(),
        total
    );
}

#[test]
fn c2_cancel_unknown_run_id_reports_mismatch() {
    let registry = Registry::embedded().expect("registry");
    let bus = CommandBus::spawn(registry, Arc::new(|| {}));
    assert!(bus.send(GuiCommand::CancelRun {
        run_id: "nonexistent-run-999".to_string(),
    }));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut ack_status = None;
    while std::time::Instant::now() < deadline {
        for msg in bus.drain() {
            if let WorkerMessage::CancelAck { run_id, status } = msg {
                if run_id == "nonexistent-run-999" {
                    ack_status = Some(status);
                }
            }
        }
        if ack_status.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(ack_status, Some("CANCEL_RUN_ID_MISMATCH"));
}

#[test]
fn reprobe_selection_toggles_multiple_targets_and_is_stable_sorted() {
    let mut state = AppState::default();
    assert!(state.reprobe_targets().is_empty());

    // 用户主动勾选多个结果
    state.toggle_reprobe("google.gemini");
    state.toggle_reprobe("google.books");
    assert_eq!(
        state.reprobe_targets(),
        vec!["google.books", "google.gemini"]
    );

    // 再次点击同一个目标只移除它，不影响其它勾选
    state.toggle_reprobe("google.gemini");
    assert_eq!(state.reprobe_targets(), vec!["google.books"]);

    // 重测不覆盖历史：勾选集合与运行历史互不干扰
    state.run_order.push("run-old".to_string());
    assert_eq!(state.run_order.len(), 1);
    assert_eq!(state.reprobe_targets(), vec!["google.books"]);

    state.reprobe_selection.clear();
    assert!(state.reprobe_targets().is_empty());
    assert_eq!(state.run_order.len(), 1, "清空勾选不得影响历史运行");
}

#[test]
fn reprobe_visible_tristate_and_hidden_filter_preservation() {
    let mut state = AppState::default();
    let visible = vec!["google.books".to_string(), "google.gemini".to_string()];

    // 空选 -> 点击全选当前：选中所有可见项
    assert_eq!(
        CheckState::from_counts(0, visible.len()),
        CheckState::Unchecked
    );
    assert_eq!(CheckState::from_counts(0, 0), CheckState::Unchecked);
    state.toggle_reprobe_visible(&visible);
    assert_eq!(
        state.reprobe_targets(),
        vec!["google.books", "google.gemini"]
    );
    assert_eq!(state.reprobe_selection_counts(&visible), (2, 2, 0));
    assert_eq!(
        CheckState::from_counts(2, visible.len()),
        CheckState::Checked
    );

    // 新增一个在当前筛选之外的已选项
    state.toggle_reprobe("google.search");
    assert_eq!(state.reprobe_selection_counts(&visible), (3, 2, 1));

    // 当可见项已全选时，再次点击全选当前：仅取消可见项，绝不误删筛选外的已选项
    state.toggle_reprobe_visible(&visible);
    assert_eq!(state.reprobe_targets(), vec!["google.search"]);
    assert_eq!(state.reprobe_selection_counts(&visible), (1, 0, 1));

    // 部分选中（1/2 可见）：点击全选当前 -> 补齐剩余可见项
    state.toggle_reprobe("google.books");
    assert_eq!(state.reprobe_selection_counts(&visible), (2, 1, 1));
    assert_eq!(
        CheckState::from_counts(1, visible.len()),
        CheckState::Indeterminate
    );
    state.toggle_reprobe_visible(&visible);
    assert_eq!(
        state.reprobe_targets(),
        vec!["google.books", "google.gemini", "google.search"]
    );

    // 「仅保留当前」替换选集为可见已选项
    state.replace_reprobe_selection(&["google.books".to_string()]);
    assert_eq!(state.reprobe_targets(), vec!["google.books"]);

    // 失效目标清理（例如用户删除自定义导入目标后）
    state.set_reprobe_many(
        &[
            "google.books".to_string(),
            "user.deleted.target".to_string(),
        ],
        true,
    );
    state.prune_reprobe_selection(|id| id != "user.deleted.target");
    assert_eq!(state.reprobe_targets(), vec!["google.books"]);
}

#[test]
fn edition_only_result_shows_edition_instead_of_blank_region() {
    // 真实网络实测：google.news 302 → edition.gl=US，判定 EDITION_ONLY_NO_EGRESS。
    // 界面必须把已观察到的版次展示出来（对照优化1原型「仅观察到版次 CN」），
    // 不能让用户误以为完全没有结果；但绝不能把版次冒充地区。
    let json = include_str!("fixtures/edition_only_record.json");
    let record: parallaxe_core::contracts::ResultRecord =
        serde_json::from_str(json).expect("edition record fixture");

    assert_eq!(
        record.reason.as_deref(),
        Some(parallaxe_core::contracts::reason::EDITION_ONLY)
    );
    assert_eq!(
        parallaxe_gui::views::service_matrix::edition_observance(&record).as_deref(),
        Some("US")
    );
    assert!(record.service_observed.observed_country.is_none());

    let zh =
        parallaxe_gui::views::service_matrix::summary(&record, parallaxe_core::i18n::Locale::ZhCn);
    assert!(zh.contains("US"), "摘要应展示版次：{zh}");
    assert!(zh.contains("未观测"), "摘要须明确地区未观测：{zh}");
}

#[tokio::test]
async fn partial_reprobe_merges_reprobed_subset_preserving_remaining_and_history() {
    use parallaxe_core::contracts::{Event, EventName, Mode, Report, ResultRecord};

    let template: ResultRecord =
        serde_json::from_str(include_str!("fixtures/edition_only_record.json"))
            .expect("template record");
    let registry = Registry::embedded().expect("registry");
    let base_report = run_check(
        &registry,
        &CheckOptions {
            fixture: Some("books-missing".to_string()),
            run_id: Some("template-run".to_string()),
            ..Default::default()
        },
        None,
        false,
        None,
    )
    .await
    .expect("template report")
    .report;

    let make_record =
        |target: &str, state: State, country: Option<&str>, observed_at: &str| -> ResultRecord {
            let mut r = template.clone();
            r.target = target.to_string();
            r.state = state;
            r.service_observed.observed_country = country.map(str::to_string);
            r.service_observed.method = Some("HTTP".to_string());
            r.request_count = 1;
            for e in &mut r.evidence {
                e.observed_at = observed_at.to_string();
            }
            r.observed = r.evidence.iter().map(|e| e.id.clone()).collect();
            r
        };

    let make_report = |run_id: &str, results: Vec<ResultRecord>, net_reqs: u64| -> Report {
        let mut rep = base_report.clone();
        rep.run_id = run_id.to_string();
        rep.mode = Mode::Online;
        rep.network_request_count = net_reqs;
        rep.simulated_request_count = 0;
        rep.results = results;
        rep
    };

    fn ev(run_id: &str, seq: u64, event: EventName, payload: serde_json::Value) -> Event {
        Event {
            schema: "parallaxe.event/v1".to_string(),
            run_id: run_id.to_string(),
            seq,
            ts: "2026-12-04T10:00:00Z".to_string(),
            event,
            is_fixture: false,
            payload,
        }
    }

    let mut state = AppState::default();
    let targets10: Vec<String> = (1..=10).map(|i| format!("google.svc{i}")).collect();
    let run1_results: Vec<ResultRecord> = targets10
        .iter()
        .enumerate()
        .map(|(idx, tid)| {
            let st = if idx == 1 || idx == 4 {
                State::Unknown
            } else {
                State::Ok
            };
            let cc = if st == State::Ok { Some("US") } else { None };
            make_record(tid, st, cc, "2026-12-04T10:00:00Z")
        })
        .collect();

    // 1) 首轮跑 10 项
    state.apply(&ev(
        "run-1",
        1,
        EventName::RunStarted,
        serde_json::json!({ "mode": "ONLINE", "selected_ids": targets10 }),
    ));
    for (i, rec) in run1_results.iter().enumerate() {
        state.apply(&ev(
            "run-1",
            (i + 2) as u64,
            EventName::TargetFinished,
            serde_json::json!({ "result": rec }),
        ));
    }
    state.apply(&ev(
        "run-1",
        12,
        EventName::RunFinished,
        serde_json::json!({ "report": make_report("run-1", run1_results, 10) }),
    ));
    assert_eq!(state.active_run().unwrap().ordered_results().len(), 10);

    // G3: a new selection with one denied item keeps A's OK only as evidence.
    let mut skipped = state.clone();
    let pair = vec![targets10[0].clone(), targets10[2].clone()];
    let (a, b) = (&pair[0], &pair[1]);
    skipped.register_reprobe_lineage("B".into(), "run-1".into(), pair.clone());
    skipped.apply(&ev(
        "B",
        1,
        EventName::RunStarted,
        serde_json::json!({"selected_ids":pair}),
    ));
    skipped.apply(&ev(
        "B",
        2,
        EventName::PreflightReady,
        serde_json::json!({"admitted_ids":[a],"skipped":[{"target":b,"reason":"NO_ADMISSION"}]}),
    ));
    use parallaxe_gui::views::service_matrix::visible_target_order;
    let registry = Registry::embedded().unwrap();
    let visible = visible_target_order(&registry, &skipped, None);
    assert_eq!(visible.len(), 10);
    assert!(visible.contains(a) && visible.contains(b));
    skipped.apply(&ev(
        "B",
        3,
        EventName::TargetStarted,
        serde_json::json!({"target":a}),
    ));
    let running = &skipped.runs["B"];
    assert!(running.in_progress_targets.contains(a));
    assert!(running.result_for(a).is_none() && running.result_for(b).is_none());
    assert_eq!(running.current_run_results().len(), 0);
    assert_eq!(running.state_counts().ok, 0);
    assert_eq!(running.effective_skipped().len(), 1);
    assert_eq!(running.request_counts(), (0, 0));
    skipped.filter_bucket = ServiceFilterBucket::IdleOrSkipped;
    let pending = visible_target_order(&registry, &skipped, None);
    assert_eq!(pending.len(), 2);
    assert!(pending.contains(a) && pending.contains(b));
    skipped.filter_bucket = ServiceFilterBucket::All;
    let mut partial = make_report(
        "B",
        vec![make_record(
            a,
            State::Ok,
            Some("JP"),
            "2026-12-04T10:05:00Z",
        )],
        1,
    );
    partial.coverage = parallaxe_core::Coverage::empty(2);
    partial.coverage.selected_count = 2;
    partial.coverage.uncovered.push(parallaxe_core::Uncovered {
        target: b.clone(),
        selected: true,
        reason: "NO_ADMISSION".into(),
    });
    partial
        .coverage
        .covered
        .push(parallaxe_core::verdict::covered(&partial.results[0], true));
    skipped.apply(&ev(
        "B",
        4,
        EventName::TargetFinished,
        serde_json::json!({"result":partial.results[0]}),
    ));
    let visible = visible_target_order(&registry, &skipped, None);
    assert_eq!(visible.len(), 10);
    assert_eq!(visible.iter().filter(|id| *id == a).count(), 1);
    skipped.apply(&ev(
        "B",
        5,
        EventName::RunFinished,
        serde_json::json!({"report":partial}),
    ));
    let assert_partial = |r: &parallaxe_gui::state::RunView| {
        assert_eq!(r.selected_ids.len(), 2);
        assert_eq!(r.admitted_ids.as_slice(), std::slice::from_ref(a));
        assert_eq!(r.state_counts().ok, 1);
        assert_eq!(r.current_run_results().len(), 1);
        assert_eq!(r.effective_skipped()[0].reason, "NO_ADMISSION");
        assert!(r.result_for(b).is_none());
        assert_eq!(r.historical_result_for(b).unwrap().state, State::Ok);
        assert_eq!(r.source_run_id_for(b), "run-1");
        assert_eq!(r.ordered_results().len() + r.effective_skipped().len(), 10);
        assert_eq!(r.request_counts(), (1, 0));
    };
    assert_partial(&skipped.runs["B"]);
    assert_eq!(
        skipped
            .build_export_report("B", false, false)
            .unwrap()
            .results
            .len(),
        1
    );
    let history = skipped.build_export_report("B", true, false).unwrap();
    assert_eq!(history.results.len(), 10);
    let imported = parallaxe_core::reports::validate_imported_report(
        &serde_json::to_string(&history).unwrap(),
    )
    .unwrap();
    assert_partial(&parallaxe_gui::state::RunView::from_imported_report(
        imported,
    ));
    skipped.register_reprobe_lineage("C".into(), "B".into(), vec![b.clone()]);
    skipped.apply(&ev(
        "C",
        1,
        EventName::RunStarted,
        serde_json::json!({"selected_ids":[b]}),
    ));
    let last = make_report(
        "C",
        vec![make_record(
            b,
            State::Ok,
            Some("JP"),
            "2026-12-04T10:06:00Z",
        )],
        1,
    );
    skipped.apply(&ev(
        "C",
        2,
        EventName::RunFinished,
        serde_json::json!({"report":last}),
    ));
    let last = &skipped.runs["C"];
    assert_eq!(last.ordered_results().len(), 10);
    assert_eq!(last.source_run_id_for(a), "B");
    assert_eq!(last.source_run_id_for(b), "C");
    assert_eq!(last.source_run_id_for(&targets10[3]), "run-1");
    assert_eq!(skipped.runs["run-1"].ordered_results().len(), 10);

    // 2) 重测其中 2 项（svc2、svc5），登记局部重测继承关系
    let reprobe2 = vec!["google.svc2".to_string(), "google.svc5".to_string()];
    state.register_reprobe_lineage("run-2".to_string(), "run-1".to_string(), reprobe2.clone());
    let fresh_svc2 = make_record("google.svc2", State::Ok, Some("JP"), "2026-12-04T10:05:00Z");
    let fresh_svc5 = make_record("google.svc5", State::Ok, Some("JP"), "2026-12-04T10:05:00Z");
    state.apply(&ev(
        "run-2",
        1,
        EventName::RunStarted,
        serde_json::json!({ "mode": "ONLINE", "selected_ids": reprobe2 }),
    ));
    state.apply(&ev(
        "run-2",
        2,
        EventName::TargetFinished,
        serde_json::json!({ "result": fresh_svc2 }),
    ));
    state.apply(&ev(
        "run-2",
        3,
        EventName::TargetFinished,
        serde_json::json!({ "result": fresh_svc5 }),
    ));
    state.apply(&ev(
        "run-2",
        4,
        EventName::RunFinished,
        serde_json::json!({ "report": make_report("run-2", vec![fresh_svc2, fresh_svc5], 2) }),
    ));

    // 验证：结果页仍为完整 10 项；2 项为新值，8 项为原值且来源标识保留 run-1
    let r2 = state.active_run().expect("run-2 active");
    assert_eq!(r2.run_id, "run-2");
    assert_eq!(r2.reprobe_from.as_deref(), Some("run-1"));
    assert_eq!(r2.ordered_results().len(), 10);
    assert_eq!(r2.request_counts(), (2, 0));

    for tid in ["google.svc2", "google.svc5"] {
        let rec = r2.result_for(tid).expect("reprobed target present");
        assert_eq!(rec.state, State::Ok);
        assert_eq!(rec.service_observed.observed_country.as_deref(), Some("JP"));
        assert_eq!(rec.evidence[0].observed_at, "2026-12-04T10:05:00Z");
        assert!(!r2.is_inherited_result(tid));
        assert_eq!(r2.source_run_id_for(tid), "run-2");
    }
    for idx in [1, 3, 4, 6, 7, 8, 9, 10] {
        let tid = format!("google.svc{idx}");
        let rec = r2.result_for(&tid).expect("untouched target preserved");
        assert_eq!(rec.state, State::Ok);
        assert_eq!(rec.service_observed.observed_country.as_deref(), Some("US"));
        assert_eq!(rec.evidence[0].observed_at, "2026-12-04T10:00:00Z");
        assert!(r2.is_inherited_result(&tid));
        assert_eq!(r2.source_run_id_for(&tid), "run-1");
    }

    // 3) 链式二次重测（基于 run-2 再重测 svc7）：svc2/5 仍溯源 run-2，svc7 溯源 run-3，其余 7 项仍溯源 run-1
    state.register_reprobe_lineage(
        "run-3".to_string(),
        "run-2".to_string(),
        vec!["google.svc7".to_string()],
    );
    let fresh_svc7 = make_record(
        "google.svc7",
        State::Restricted,
        Some("CN"),
        "2026-12-04T10:09:00Z",
    );
    state.apply(&ev(
        "run-3",
        1,
        EventName::RunStarted,
        serde_json::json!({ "mode": "ONLINE", "selected_ids": ["google.svc7"] }),
    ));
    state.apply(&ev(
        "run-3",
        2,
        EventName::TargetFinished,
        serde_json::json!({ "result": fresh_svc7 }),
    ));
    state.apply(&ev(
        "run-3",
        3,
        EventName::RunFinished,
        serde_json::json!({ "report": make_report("run-3", vec![fresh_svc7], 1) }),
    ));
    let r3 = state.active_run().expect("run-3 active");
    assert_eq!(r3.ordered_results().len(), 10);
    assert_eq!(r3.source_run_id_for("google.svc7"), "run-3");
    assert_eq!(r3.source_run_id_for("google.svc2"), "run-2");
    assert_eq!(r3.source_run_id_for("google.svc1"), "run-1");

    // 4) 历史 run-1 完整保留、零覆盖，随时可切回查看
    let r1 = state.runs.get("run-1").expect("run-1 preserved");
    assert_eq!(r1.ordered_results().len(), 10);
    assert_eq!(r1.result_for("google.svc2").unwrap().state, State::Unknown);
    assert_eq!(r1.result_for("google.svc5").unwrap().state, State::Unknown);

    // 5) beta3 G2：单轮导出省略 source_ledger；合并视图导出逐项溯源且不替代本轮请求数/覆盖率，导出回读可追到原始轮次
    let single_export = state
        .build_export_report("run-3", false, false)
        .expect("single-run export");
    assert_eq!(single_export.results.len(), 1);
    assert_eq!(single_export.results[0].target, "google.svc7");
    assert!(single_export.source_ledger.is_empty());
    let single_json = parallaxe_core::reports::to_json(&single_export);
    assert!(
        !single_json.contains("\"source_ledger\""),
        "单轮导出 JSON 必须省略 source_ledger"
    );

    let merged_export = state
        .build_export_report("run-3", true, false)
        .expect("merged export");
    assert_eq!(merged_export.results.len(), 10);
    assert_eq!(merged_export.source_ledger.len(), 10);
    // 红线：合并视图不得用历史汇总替代本轮 network_request_count / coverage
    assert_eq!(merged_export.network_request_count, 1);
    assert_eq!(merged_export.simulated_request_count, 0);
    assert_eq!(
        merged_export.coverage.covered.len(),
        r3.report.as_ref().unwrap().coverage.covered.len()
    );
    assert_eq!(merged_export.current_run_source_count(), 1);
    assert_eq!(merged_export.inherited_source_count(), 9);

    let merged_json = parallaxe_core::reports::to_json(&merged_export);
    let validated = parallaxe_core::reports::validate_imported_report(&merged_json)
        .expect("merged export must pass strict report import validation");
    let mut readback_state = AppState::default();
    let imported_key = readback_state.import_validated_report(validated);
    let imported_run = readback_state
        .runs
        .get(&imported_key)
        .expect("imported merged run");
    assert_eq!(imported_run.ordered_results().len(), 10);
    assert_eq!(imported_run.inherited_count(), 9);
    // Guard 输入红线：current_run_results() 仅返回本轮项，不含历史继承行
    assert_eq!(imported_run.current_run_results().len(), 1);
    assert_eq!(imported_run.current_run_results()[0].target, "google.svc7");

    // 两次链式重测（10 -> 重测2 -> 重测1）回读来源校验：
    // svc7 -> run-3, svc2/svc5 -> run-2, 其余 7 项 -> run-1
    assert_eq!(
        imported_run.recorded_source_run_id("google.svc7"),
        Some("run-3")
    );
    assert!(!imported_run.is_inherited_result("google.svc7"));
    assert_eq!(
        imported_run
            .imported_source_ledger
            .get("google.svc7")
            .unwrap()
            .observed_at,
        "2026-12-04T10:09:00Z"
    );
    for tid in ["google.svc2", "google.svc5"] {
        assert_eq!(imported_run.recorded_source_run_id(tid), Some("run-2"));
        assert!(imported_run.is_inherited_result(tid));
        assert_eq!(
            imported_run
                .imported_source_ledger
                .get(tid)
                .unwrap()
                .observed_at,
            "2026-12-04T10:05:00Z"
        );
    }
    for idx in [1, 3, 4, 6, 8, 9, 10] {
        let tid = format!("google.svc{idx}");
        assert_eq!(imported_run.recorded_source_run_id(&tid), Some("run-1"));
        assert!(imported_run.is_inherited_result(&tid));
        assert_eq!(
            imported_run
                .imported_source_ledger
                .get(&tid)
                .unwrap()
                .observed_at,
            "2026-12-04T10:00:00Z"
        );
    }

    // 相同 run_id 再次导入并列隔离，绝不覆盖已有运行
    let validated_dup = parallaxe_core::reports::validate_imported_report(&merged_json)
        .expect("re-import same run_id");
    let isolated_key = readback_state.import_validated_report(validated_dup);
    assert_ne!(isolated_key, imported_key);
    assert!(readback_state.runs.contains_key(&imported_key));
    assert!(readback_state.runs.contains_key(&isolated_key));

    // 6) 缺来源旧报告导入回读优雅降级显示「原始轮次未记录」
    let legacy_report = state
        .build_export_report("run-1", false, false)
        .expect("legacy single-run report");
    let legacy_json = parallaxe_core::reports::to_json(&legacy_report);
    assert!(!legacy_json.contains("\"source_ledger\""));
    let legacy_validated = parallaxe_core::reports::validate_imported_report(&legacy_json)
        .expect("legacy report accepted");
    let legacy_key = readback_state.import_validated_report(legacy_validated);
    let legacy_run = readback_state.runs.get(&legacy_key).expect("legacy run");
    assert_eq!(legacy_run.recorded_source_run_id("google.svc1"), None);
    assert_eq!(
        legacy_run.source_label("google.svc1", parallaxe_core::Locale::ZhCn),
        "原始轮次未记录"
    );
    assert_eq!(
        legacy_run.source_label("google.svc1", parallaxe_core::Locale::EnUs),
        "Original run not recorded"
    );
}
