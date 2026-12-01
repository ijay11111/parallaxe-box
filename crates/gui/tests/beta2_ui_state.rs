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
