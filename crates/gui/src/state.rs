//! 纯事件驱动状态机（`AppState::apply(&mut self, event: &Event)`）。
//!
//! 铁律：
//! - 零 `egui` / 零网络 / 零判定计算：所有 state、冲突、覆盖、退出码与 Guard 理由原样投影自 `parallaxe-core`。
//! - 按 `(run_id, seq)` 去重并检测缺口；终结事件（`RunFinished` / `RunCancelled`）后不再接纳迟到事件。
//! - 全局统计（冲突数、明确异常数、不确定数、覆盖数）永远基于全量数据计算，不受 UI 筛选/搜索/密度/主题影响。

use std::collections::{BTreeMap, BTreeSet, HashMap};

use parallaxe_core::contracts::{
    Coverage, Event, EventName, Evidence, GuardPlan, Mode, Path, Report, ResultRecord,
    SourceLedgerEntry, State, Termination,
};
use parallaxe_core::i18n::Locale;
use serde_json::Value;

/// 预检中因准入或策略被跳过的目标项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedEntry {
    pub target: String,
    pub reason: String,
}

/// 作用域内错误记录（原样保存脱敏信息）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunErrorRecord {
    pub seq: u64,
    pub ts: String,
    pub scope: String,
    pub code: String,
    pub message_safe: String,
    pub recoverable: bool,
    pub target: Option<String>,
}

/// 时间线条目（只读投影）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEntry {
    pub seq: u64,
    pub ts: String,
    pub event: EventName,
    pub target: Option<String>,
    pub summary: String,
}

/// 单次运行终结形态（`RunFinished` 与 `RunCancelled` 互斥）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    Finished,
    Cancelled,
}

/// 9 态精确计数（按 `State` 枚举原样累计，不含伪精确总分）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StateCounts {
    pub ok: usize,
    pub restricted: usize,
    pub blocked: usize,
    pub reachable_only: usize,
    pub local_path_error: usize,
    pub conflict: usize,
    pub unknown: usize,
    pub signal_stale: usize,
    pub unsupported: usize,
}

impl StateCounts {
    /// 穷举累加（禁止 `_ =>`）。
    pub fn record(&mut self, state: State) {
        match state {
            State::Ok => self.ok += 1,
            State::Restricted => self.restricted += 1,
            State::Blocked => self.blocked += 1,
            State::ReachableOnly => self.reachable_only += 1,
            State::LocalPathError => self.local_path_error += 1,
            State::Conflict => self.conflict += 1,
            State::Unknown => self.unknown += 1,
            State::SignalStale => self.signal_stale += 1,
            State::Unsupported => self.unsupported += 1,
        }
    }

    /// 明确异常总数（对应退出码 2 类：`RESTRICTED + BLOCKED + LOCAL_PATH_ERROR`）。
    pub fn definite_anomalies(&self) -> usize {
        self.restricted + self.blocked + self.local_path_error
    }

    /// 不确定总数（对应退出码 3 类：`UNKNOWN + CONFLICT + SIGNAL_STALE + UNSUPPORTED`）。
    pub fn uncertain_total(&self) -> usize {
        self.unknown + self.conflict + self.signal_stale + self.unsupported
    }
}

/// 单次运行的完整只读视图模型。
#[derive(Debug, Clone)]
pub struct RunView {
    pub run_id: String,
    pub is_fixture: bool,
    pub mode_label: String,
    pub mode: Option<Mode>,
    pub profile: Option<String>,
    pub catalog_revision: String,
    pub selected_ids: Vec<String>,
    pub admitted_ids: Vec<String>,
    pub skipped: Vec<SkippedEntry>,
    pub budget: Option<Value>,
    pub preflight_path: Option<Path>,
    pub preflight_ready: bool,
    pub running: bool,
    pub terminal: Option<TerminalKind>,
    pub in_progress_targets: BTreeSet<String>,
    pub live_evidence: BTreeMap<String, Vec<Evidence>>,
    /// 目录/提交序的结果表（按 target ID 索引，保持顺序）。
    pub result_order: Vec<String>,
    pub results_by_target: HashMap<String, ResultRecord>,
    /// beta2 部分重测可追溯继承：若本轮是由上一轮局部重测派生，记录来源 run_id 与本次重测目标集合。
    /// 未被重测的其余目标原样继承来源轮次的 ResultRecord（保留原 observed_at 与来源 run_id，不伪造）。
    pub reprobe_from: Option<String>,
    pub reprobe_targets: BTreeSet<String>,
    pub inherited_order: Vec<String>,
    pub inherited_results: HashMap<String, ResultRecord>,
    pub inherited_result_sources: HashMap<String, String>,
    pub inherited_skipped: Vec<SkippedEntry>,
    /// beta3 G2：是否由外部/历史报告回读导入，以及报告自带的逐项来源表（旧报告为空）。
    pub imported: bool,
    pub imported_source_ledger: HashMap<String, SourceLedgerEntry>,
    pub coverage: Option<Coverage>,
    pub plans: Vec<GuardPlan>,
    pub guard_audit: Option<parallaxe_core::guard::GuardAudit>,
    pub errors: Vec<RunErrorRecord>,
    pub timeline: Vec<TimelineEntry>,
    pub raw_events: Vec<Event>,
    pub report: Option<Report>,
    pub last_seq: u64,
    pub seen_seqs: BTreeSet<u64>,
    pub seq_gap_detected: bool,
    pub ignored_duplicate_events: usize,
    pub ignored_late_events: usize,
    pub cancel_requested: bool,
}

impl RunView {
    pub fn new(run_id: String, is_fixture: bool) -> Self {
        RunView {
            run_id,
            is_fixture,
            mode_label: if is_fixture {
                "FIXTURE".to_string()
            } else {
                "ONLINE".to_string()
            },
            mode: None,
            profile: None,
            catalog_revision: String::new(),
            selected_ids: Vec::new(),
            admitted_ids: Vec::new(),
            skipped: Vec::new(),
            budget: None,
            preflight_path: None,
            preflight_ready: false,
            running: true,
            terminal: None,
            in_progress_targets: BTreeSet::new(),
            live_evidence: BTreeMap::new(),
            result_order: Vec::new(),
            results_by_target: HashMap::new(),
            reprobe_from: None,
            reprobe_targets: BTreeSet::new(),
            inherited_order: Vec::new(),
            inherited_results: HashMap::new(),
            inherited_result_sources: HashMap::new(),
            inherited_skipped: Vec::new(),
            imported: false,
            imported_source_ledger: HashMap::new(),
            coverage: None,
            plans: Vec::new(),
            guard_audit: None,
            errors: Vec::new(),
            timeline: Vec::new(),
            raw_events: Vec::new(),
            report: None,
            last_seq: 0,
            seen_seqs: BTreeSet::new(),
            seq_gap_detected: false,
            ignored_duplicate_events: 0,
            ignored_late_events: 0,
            cancel_requested: false,
        }
    }

    /// beta3 G2：从已校验的 `Report` 构造只读回读视图（支持含 `source_ledger` 的合并视图与无来源旧报告）。
    pub fn from_imported_report(report: Report) -> Self {
        let is_fixture = report.mode == Mode::Fixture;
        let mut run = RunView::new(report.run_id.clone(), is_fixture);
        run.running = false;
        run.imported = true;
        run.terminal = Some(if report.termination == Termination::Cancelled {
            TerminalKind::Cancelled
        } else {
            TerminalKind::Finished
        });
        run.mode = Some(report.mode);
        run.mode_label = match report.mode {
            Mode::Online => "ONLINE".to_string(),
            Mode::Fixture => "FIXTURE".to_string(),
        };
        for entry in &report.source_ledger {
            run.imported_source_ledger
                .insert(entry.target_id.clone(), entry.clone());
        }
        // The coverage snapshot belongs to this run, even for a merged export.
        // Historical rows must not turn a selected-but-skipped target into a success.
        for row in &report.results {
            if !run.is_inherited_result(&row.target) {
                run.selected_ids.push(row.target.clone());
                if row.state != State::Unsupported {
                    run.admitted_ids.push(row.target.clone());
                }
            }
        }
        for u in report.coverage.uncovered.iter().filter(|u| u.selected) {
            if !run.selected_ids.contains(&u.target) {
                run.selected_ids.push(u.target.clone());
                run.skipped.push(SkippedEntry {
                    target: u.target.clone(),
                    reason: u.reason.clone(),
                });
            }
        }
        sync_terminal_report(&mut run, report);
        run
    }

    /// 仅返回本轮自身产出的结果（排除局部重测继承的历史行，供单轮导出与 Guard 输入使用）。
    pub fn current_run_results(&self) -> Vec<&ResultRecord> {
        if self.imported {
            if let Some(report) = &self.report {
                return report
                    .results
                    .iter()
                    .filter(|r| !self.is_inherited_result(&r.target))
                    .collect();
            }
        }
        if let Some(report) = &self.report {
            return report.results.iter().collect();
        }
        self.result_order
            .iter()
            .filter_map(|id| self.results_by_target.get(id))
            .collect()
    }

    /// 是否包含从更早轮次保留的继承结果。
    pub fn has_inherited_results(&self) -> bool {
        (self.reprobe_from.is_some() && !self.inherited_results.is_empty())
            || self
                .imported_source_ledger
                .values()
                .any(|entry| entry.source_run_id != self.run_id)
    }

    /// 由来源元数据统计的保留历史项数（独立于本轮请求数与覆盖率）。
    pub fn inherited_count(&self) -> usize {
        self.merged_results()
            .into_iter()
            .filter(|r| self.is_inherited_result(&r.target))
            .count()
    }

    /// 查找本轮新产出的结果（不含从上一轮继承的结果）。
    pub fn fresh_result_for(&self, target_id: &str) -> Option<&ResultRecord> {
        if self.imported && self.is_inherited_result(target_id) {
            return None;
        }
        if let Some(report) = &self.report {
            return report.results.iter().find(|r| r.target == target_id);
        }
        self.results_by_target.get(target_id)
    }

    /// 终态以 `report.results`（目录顺序）为准，进行中按已收到的 `result_order` 返回；
    /// 若本轮为局部重测（`reprobe_from.is_some()`），则按来源轮次顺序合并展示：
    /// 被重测项优先展示本轮新结果，未重测项原样保留继承结果（不缩水、不覆盖历史 run）。
    pub fn ordered_results(&self) -> Vec<&ResultRecord> {
        self.merged_results()
            .into_iter()
            .filter(|r| {
                !self.is_inherited_result(&r.target) || !self.selected_ids.contains(&r.target)
            })
            .collect()
    }

    /// The complete historical snapshot, including older evidence for a skipped row.
    /// Only lineage and explicitly merged exports use this as a source.
    fn merged_results(&self) -> Vec<&ResultRecord> {
        if self.reprobe_from.is_none() {
            if let Some(report) = &self.report {
                return report.results.iter().collect();
            }
            return self
                .result_order
                .iter()
                .filter_map(|id| self.results_by_target.get(id))
                .collect();
        }
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for id in &self.inherited_order {
            if let Some(rec) = self
                .fresh_result_for(id)
                .or_else(|| self.historical_result_for(id))
            {
                if seen.insert(rec.target.as_str()) {
                    out.push(rec);
                }
            }
        }
        if let Some(report) = &self.report {
            for rec in &report.results {
                if seen.insert(rec.target.as_str()) {
                    out.push(rec);
                }
            }
        } else {
            for id in &self.result_order {
                if let Some(rec) = self.results_by_target.get(id) {
                    if seen.insert(rec.target.as_str()) {
                        out.push(rec);
                    }
                }
            }
        }
        out
    }

    /// Keep an older observation accessible without presenting it as the new result.
    pub fn historical_result_for(&self, target_id: &str) -> Option<&ResultRecord> {
        if self.imported && self.is_inherited_result(target_id) {
            return self.results_by_target.get(target_id);
        }
        self.inherited_results.get(target_id)
    }

    pub fn result_for(&self, target_id: &str) -> Option<&ResultRecord> {
        self.fresh_result_for(target_id).or_else(|| {
            if self.selected_ids.iter().any(|id| id == target_id) {
                None
            } else {
                self.historical_result_for(target_id)
            }
        })
    }

    /// 该目标当前展示的结果是否来自上一轮继承（本轮未产生新结果）。
    pub fn is_inherited_result(&self, target_id: &str) -> bool {
        if self.imported {
            return self
                .imported_source_ledger
                .get(target_id)
                .is_some_and(|entry| entry.source_run_id != self.run_id);
        }
        self.fresh_result_for(target_id).is_none() && self.inherited_results.contains_key(target_id)
    }

    /// 该目标当前展示结果的真实来源 `run_id`（继承结果保留原 run_id，不伪造为本轮）。
    pub fn source_run_id_for(&self, target_id: &str) -> &str {
        if self.imported {
            return self
                .imported_source_ledger
                .get(target_id)
                .map(|entry| entry.source_run_id.as_str())
                .unwrap_or(&self.run_id);
        }
        if self.fresh_result_for(target_id).is_some() {
            return &self.run_id;
        }
        self.inherited_result_sources
            .get(target_id)
            .map(String::as_str)
            .unwrap_or(&self.run_id)
    }

    /// 返回明确记录的来源 `run_id`；导入的旧报告若无 `source_ledger` 则返回 `None`。
    pub fn recorded_source_run_id(&self, target_id: &str) -> Option<&str> {
        if self.imported {
            return self
                .imported_source_ledger
                .get(target_id)
                .map(|entry| entry.source_run_id.as_str());
        }
        Some(self.source_run_id_for(target_id))
    }

    /// 供展示/回读使用的来源轮次文案；缺来源旧报告优雅降级为「原始轮次未记录」。
    pub fn source_label(&self, target_id: &str, locale: Locale) -> String {
        match self.recorded_source_run_id(target_id) {
            Some(src_id) => src_id.to_string(),
            None => parallaxe_core::i18n::translate(locale, "report.source.unrecorded", &[]),
        }
    }

    /// 重测结果返回前保留本轮占位，历史记录只在详情中展示。
    pub fn pending_reprobe_label(&self, id: &str) -> Option<&'static str> {
        if !self.running
            || !self.reprobe_targets.contains(id)
            || self.fresh_result_for(id).is_some()
            || self.skipped.iter().any(|s| s.target == id)
        {
            return None;
        }
        Some(if self.in_progress_targets.contains(id) {
            "gui.matrix.exec.running"
        } else {
            "gui.matrix.exec.waiting"
        })
    }

    /// 合并后的有效跳过列表（本轮跳过 + 继承自来源轮次且尚未产出新结果的跳过项）。
    pub fn effective_skipped(&self) -> Vec<&SkippedEntry> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for s in &self.skipped {
            if self.fresh_result_for(&s.target).is_none() && seen.insert(s.target.as_str()) {
                out.push(s);
            }
        }
        if self.reprobe_from.is_some() {
            for s in &self.inherited_skipped {
                if self.result_for(&s.target).is_none() && seen.insert(s.target.as_str()) {
                    out.push(s);
                }
            }
        }
        out
    }

    /// 9 态全局计数（永远基于全量结果，不受筛选影响）。
    pub fn state_counts(&self) -> StateCounts {
        let mut counts = StateCounts::default();
        for result in self.current_run_results() {
            counts.record(result.state);
        }
        counts
    }

    /// 全局冲突总数（包含 `state == Conflict` 或 `conflicts` 非空的目标；不受筛选影响）。
    pub fn total_conflict_targets(&self) -> usize {
        self.current_run_results()
            .into_iter()
            .filter(|r| r.state == State::Conflict || !r.conflicts.is_empty())
            .count()
    }

    /// 全局未知项总数（`state == Unknown`；不受筛选影响）。
    pub fn total_unknown_targets(&self) -> usize {
        self.current_run_results()
            .into_iter()
            .filter(|r| r.state == State::Unknown)
            .count()
    }

    /// 全局已观察请求计数（优先读终态报告字段；运行中仅按本轮新完结目标累加，不重复计入继承结果）。
    pub fn request_counts(&self) -> (u64, u64) {
        if let Some(report) = &self.report {
            return (report.network_request_count, report.simulated_request_count);
        }
        let sum: u64 = self
            .results_by_target
            .values()
            .map(|r| r.request_count)
            .sum();
        if self.is_fixture {
            (0, sum)
        } else {
            (sum, 0)
        }
    }

    /// 退出码（严格取自 core 终态报告；未终结返回 None，绝不猜测）。
    pub fn exit_code(&self) -> Option<u8> {
        self.report.as_ref().map(|r| r.exit_code)
    }

    /// 终止原因（严格取自 core 终态报告）。
    pub fn termination(&self) -> Option<Termination> {
        self.report.as_ref().map(|r| r.termination)
    }

    /// 是否处于「选中但零准入、未发请求」状态（文档 08 明确要求如实提示）。
    pub fn is_zero_admission_online(&self) -> bool {
        !self.is_fixture
            && self.preflight_ready
            && !self.selected_ids.is_empty()
            && self.admitted_ids.is_empty()
    }
}

/// 服务结果页顶部 4 卡状态快捷筛选桶（参考优化1原型，不改变全局统计）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceFilterBucket {
    #[default]
    All,
    Attention,
    Ok,
    IdleOrSkipped,
}

/// 服务结果排序口径（N11：异常优先 / 选集顺序 / 名称顺序 / 新记录优先；纯 GUI 排序不碰判定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceSortOrder {
    #[default]
    AttentionFirst,
    SelectionOrder,
    NameOrder,
    NewestFirst,
}

/// 服务结果视图形态（极简卡片 / 完整列表，共享同一筛选/排序/详情上下文）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceViewMode {
    Cards,
    #[default]
    Table,
}

/// 顶层 GUI 事件状态机（无头可测）。
#[derive(Debug, Clone, Default)]
pub struct AppState {
    /// 全部已知运行（含历史，按启动先后保留，重测永不覆盖旧记录）。
    pub run_order: Vec<String>,
    pub runs: HashMap<String, RunView>,
    /// 当前正在查看的运行 ID。
    pub active_run_id: Option<String>,
    /// 当前选中的目标 ID（供右侧证据解释抽屉显示）。
    pub selected_target_id: Option<String>,
    /// 列表筛选：快捷状态桶（全部 / 需关注 / 通过 / 待测或跳过）。
    pub filter_bucket: ServiceFilterBucket,
    /// 列表筛选：精确 9 态（None 表示不限；不影响顶部固定全局摘要）。
    pub filter_state: Option<State>,
    /// 列表筛选：关键字（匹配服务名、目标 ID、地区码、原因；不影响全局统计）。
    pub search_query: String,
    /// 列表排序：异常优先 / 选集顺序。
    pub sort_order: ServiceSortOrder,
    /// 服务结果展示形态（极简卡片 vs 完整列表）。
    pub service_view_mode: ServiceViewMode,
    /// 最近一次命令级脱敏错误（run 之外，如非法参数）。
    pub last_command_error: Option<String>,
    /// 当前界面语言（与主题/密度正交，仅影响界面文案，绝不改变机器码或判定）。
    pub locale: Locale,
    /// 服务矩阵中用户已展开内联资格说明（ⓘ）的目标 ID 集合。
    pub expanded_eligibility: BTreeSet<String>,
    /// beta2 网络稳定性：用户在结果页/详情页主动勾选、待重测的目标 ID 集合。
    /// 重测由用户显式触发（不自动重试），每次生成新 run_id，不覆盖历史证据。
    pub reprobe_selection: BTreeSet<String>,
    /// 待绑定继承关系的部分重测登记：`new_run_id -> (parent_run_id, reprobe_targets)`。
    pub pending_reprobe_lineage: HashMap<String, (String, Vec<String>)>,
}

impl AppState {
    /// 登记一次即将发起的局部重测继承关系；当该 `new_run_id` 收到 `RunStarted` 时，
    /// 新 `RunView` 自动继承 `parent_run_id` 的完整顺序与结果（保留原来源与时间戳），
    /// 并在本轮重测目标完成时用新结果平滑替换对应条目。
    pub fn register_reprobe_lineage(
        &mut self,
        new_run_id: String,
        parent_run_id: String,
        reprobe_targets: Vec<String>,
    ) {
        self.pending_reprobe_lineage
            .insert(new_run_id, (parent_run_id, reprobe_targets));
    }

    /// 返回指定 `run_id` 在本地运行历史中的 1-based 轮次号（供标题/详情/时间线可追溯展示）。
    pub fn run_ordinal(&self, run_id: &str) -> Option<usize> {
        self.run_order
            .iter()
            .position(|id| id == run_id)
            .map(|idx| idx + 1)
    }

    /// 切换一个目标的重测勾选状态。
    pub fn toggle_reprobe(&mut self, target_id: &str) {
        if !self.reprobe_selection.insert(target_id.to_string()) {
            self.reprobe_selection.remove(target_id);
        }
    }

    /// 批量勾选或取消勾选一组目标（如当前筛选可见项）。
    pub fn set_reprobe_many(&mut self, ids: &[String], selected: bool) {
        if selected {
            for id in ids {
                self.reprobe_selection.insert(id.clone());
            }
        } else {
            for id in ids {
                self.reprobe_selection.remove(id);
            }
        }
    }

    /// 三态全选切换（F1 同源语义）：
    /// - 当前可见项为空选或部分选中时 → 全选当前可见项；
    /// - 当前可见项已全部选中时 → 取消勾选当前可见项（不影响其他筛选外的已有勾选）。
    pub fn toggle_reprobe_visible(&mut self, visible_ids: &[String]) {
        if visible_ids.is_empty() {
            return;
        }
        let all_selected = visible_ids
            .iter()
            .all(|id| self.reprobe_selection.contains(id));
        self.set_reprobe_many(visible_ids, !all_selected);
    }

    /// 替换为指定目标集合（如「仅勾选异常项」「仅保留当前可见」）。
    pub fn replace_reprobe_selection(&mut self, ids: &[String]) {
        self.reprobe_selection.clear();
        for id in ids {
            self.reprobe_selection.insert(id.clone());
        }
    }

    /// 按有效目录/运行范围裁剪失效目标 ID，防止已删除导入目标残留。
    pub fn prune_reprobe_selection<F>(&mut self, mut keep: F) -> usize
    where
        F: FnMut(&str) -> bool,
    {
        let before = self.reprobe_selection.len();
        self.reprobe_selection.retain(|id| keep(id));
        before.saturating_sub(self.reprobe_selection.len())
    }

    /// 统计当前重测选集与当前可见行的交集：`(总数, 可见已选, 筛选外已选)`。
    pub fn reprobe_selection_counts(&self, visible_ids: &[String]) -> (usize, usize, usize) {
        let total = self.reprobe_selection.len();
        let visible_selected = visible_ids
            .iter()
            .filter(|id| self.reprobe_selection.contains(*id))
            .count();
        let hidden_selected = total.saturating_sub(visible_selected);
        (total, visible_selected, hidden_selected)
    }

    /// 当前勾选的重测目标（稳定排序，供执行端使用）。
    pub fn reprobe_targets(&self) -> Vec<String> {
        self.reprobe_selection.iter().cloned().collect()
    }

    /// beta3 G2：构造导出报告副本（GUI 零判定：只搬运已有元数据，不重新判定）。
    ///
    /// - `include_merged_history == false` 或单轮检测报告：保持当前轮原始 `Report`，`source_ledger` 为空并省略。
    /// - `include_merged_history == true` 且存在局部重测保留项：填充逐项 `source_ledger` 并输出合并结果行，
    ///   同时严格保持本轮 `network_request_count`、`simulated_request_count`、`coverage`、`wall_duration_ms`、
    ///   `termination`、`exit_code` 与 `plans` 原样不变（不以历史数据替代本轮口径）。
    pub fn build_export_report(
        &self,
        run_id: &str,
        include_merged_history: bool,
        show_ip: bool,
    ) -> Option<Report> {
        let run = self.runs.get(run_id)?;
        let report = run.report.as_ref()?;
        let mut copy = report.clone();
        if !include_merged_history || !run.has_inherited_results() {
            if run.imported && !copy.source_ledger.is_empty() {
                copy.results
                    .retain(|row| !run.is_inherited_result(&row.target));
            }
            copy.source_ledger.clear();
            for row in &mut copy.results {
                row.destination.set_show_ip(show_ip);
            }
            return Some(copy);
        }

        let ordered = run.merged_results();
        let mut merged_results = Vec::with_capacity(ordered.len());
        let mut ledger = Vec::with_capacity(ordered.len());
        for rec in ordered {
            let mut row = rec.clone();
            row.destination.set_show_ip(show_ip);
            let source_run_id = run.source_run_id_for(&row.target).to_string();
            let observed_at = run
                .imported_source_ledger
                .get(&row.target)
                .map(|entry| entry.observed_at.clone())
                .or_else(|| {
                    row.evidence
                        .iter()
                        .map(|e| e.observed_at.as_str())
                        .find(|ts| !ts.trim().is_empty())
                        .map(str::to_string)
                })
                .or_else(|| {
                    self.runs
                        .get(&source_run_id)
                        .and_then(|src| src.report.as_ref())
                        .map(|rep| rep.generated_at.clone())
                })
                .unwrap_or_else(|| copy.generated_at.clone());
            let path_id = (!row.path.path_id.is_empty()).then(|| row.path.path_id.clone());
            let evidence_refs: Vec<String> = row.evidence.iter().map(|e| e.id.clone()).collect();
            ledger.push(SourceLedgerEntry {
                target_id: row.target.clone(),
                source_run_id,
                observed_at,
                path_id,
                evidence_refs,
            });
            merged_results.push(row);
        }
        copy.results = merged_results;
        copy.source_ledger = ledger;
        Some(copy)
    }

    /// beta3 G2：将通过 `reports::validate_imported_report` 校验的报告回读到状态机；
    /// 若存在同 `run_id` 的历史记录，自动并列隔离，绝不覆盖已有运行。
    pub fn import_validated_report(&mut self, report: Report) -> String {
        let storage_key = if !self.runs.contains_key(&report.run_id) {
            report.run_id.clone()
        } else {
            let mut seq = 2usize;
            loop {
                let candidate = format!("{}#import-{seq}", report.run_id);
                if !self.runs.contains_key(&candidate) {
                    break candidate;
                }
                seq += 1;
            }
        };
        let run = RunView::from_imported_report(report);
        self.run_order.push(storage_key.clone());
        self.runs.insert(storage_key.clone(), run);
        self.active_run_id = Some(storage_key.clone());
        storage_key
    }
}

impl AppState {
    pub fn new() -> Self {
        Self::default()
    }

    /// 返回当前生效的界面语言。
    pub fn current_locale(&self) -> Locale {
        self.locale
    }

    /// 切换界面语言（只更新展示文案，不影响任何运行结果或判定）。
    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
    }

    /// 切换指定目标在服务矩阵中的资格说明内联展开态。
    pub fn toggle_eligibility_expanded(&mut self, target_id: &str) {
        if !self.expanded_eligibility.remove(target_id) {
            self.expanded_eligibility.insert(target_id.to_string());
        }
    }

    /// 从完整事件序列重放状态机（供无头一致性测试直接调用）。
    pub fn from_events(events: &[Event]) -> Self {
        let mut state = Self::new();
        for event in events {
            state.apply(event);
        }
        state
    }

    /// 当前激活运行视图。
    pub fn active_run(&self) -> Option<&RunView> {
        self.active_run_id
            .as_deref()
            .and_then(|id| self.runs.get(id))
    }

    /// 当前激活运行的可变引用。
    pub fn active_run_mut(&mut self) -> Option<&mut RunView> {
        let id = self.active_run_id.clone()?;
        self.runs.get_mut(&id)
    }

    /// 清除所有列表筛选。
    pub fn clear_filters(&mut self) {
        self.filter_bucket = ServiceFilterBucket::All;
        self.filter_state = None;
        self.search_query.clear();
    }

    /// 是否有生效的列表筛选。
    pub fn has_active_filters(&self) -> bool {
        self.filter_bucket != ServiceFilterBucket::All
            || self.filter_state.is_some()
            || !self.search_query.trim().is_empty()
    }

    /// 过滤后的结果列表（仅用于表格/卡片显示；绝不用于顶部统计）。
    pub fn filtered_results<'a>(&self, run: &'a RunView) -> Vec<&'a ResultRecord> {
        let query = self.search_query.trim().to_ascii_lowercase();
        run.ordered_results()
            .into_iter()
            .filter(|result| {
                if self.filter_bucket != ServiceFilterBucket::All
                    && run.is_inherited_result(&result.target)
                {
                    return false;
                }
                match self.filter_bucket {
                    ServiceFilterBucket::All => {}
                    ServiceFilterBucket::Ok => {
                        if result.state != State::Ok {
                            return false;
                        }
                    }
                    ServiceFilterBucket::Attention => {
                        if result.state == State::Ok {
                            return false;
                        }
                    }
                    ServiceFilterBucket::IdleOrSkipped => {
                        // 已产出结果项不属于未测/跳过桶（除非后续需要展示未测跳过项，由视图层单独并入）
                        return false;
                    }
                }
                if let Some(state) = self.filter_state {
                    if result.state != state {
                        return false;
                    }
                }
                if !query.is_empty() {
                    let hit_id = result.target.to_ascii_lowercase().contains(&query);
                    let hit_display = crate::views::service_matrix::service_name(&result.target)
                        .to_ascii_lowercase()
                        .contains(&query);
                    let hit_reason = result
                        .reason
                        .as_deref()
                        .is_some_and(|r| r.to_ascii_lowercase().contains(&query));
                    let hit_country = result
                        .service_observed
                        .observed_country
                        .as_deref()
                        .is_some_and(|c| c.to_ascii_lowercase().contains(&query));
                    if !hit_id && !hit_display && !hit_reason && !hit_country {
                        return false;
                    }
                }
                true
            })
            .collect()
    }

    /// 标记指定运行已请求取消（仅 UI 状态提示，真实终结仍以 `RunCancelled` / `RunFinished` 为准）。
    pub fn mark_cancel_requested(&mut self, run_id: &str) {
        if let Some(run) = self.runs.get_mut(run_id) {
            if run.running {
                run.cancel_requested = true;
            }
        }
    }

    /// 纯函数式事件投影：消费 `parallaxe-core` 单条 `Event`。
    ///
    /// - 按 `(run_id, seq)` 严格去重。
    /// - 终结事件后拒绝迟到事件，不重复计数。
    /// - 不做任何判定推导，完全信任并原样投影 `event.payload`。
    pub fn apply(&mut self, event: &Event) {
        let run_id = event.run_id.clone();
        let is_new_run = !self.runs.contains_key(&run_id);
        if is_new_run {
            self.run_order.push(run_id.clone());
            self.runs.insert(
                run_id.clone(),
                RunView::new(run_id.clone(), event.is_fixture),
            );
        }

        // 若本轮是局部重测（已登记来源 run），在收到 RunStarted 前把来源轮次的完整选集快照提取出来。
        let pending_lineage_snapshot = if event.event == EventName::RunStarted {
            self.pending_reprobe_lineage
                .remove(&run_id)
                .and_then(|(parent_id, target_ids)| {
                    if parent_id == run_id {
                        return None;
                    }
                    let parent = self.runs.get(&parent_id)?;
                    let parent_ordinal = self.run_ordinal(&parent_id);
                    let reprobe_set: BTreeSet<String> = target_ids.iter().cloned().collect();
                    let mut inherited_order: Vec<String> = Vec::new();
                    let mut seen_order = BTreeSet::new();
                    let mut inherited_results: HashMap<String, ResultRecord> = HashMap::new();
                    let mut inherited_result_sources: HashMap<String, String> = HashMap::new();
                    for rec in parent.merged_results() {
                        if seen_order.insert(rec.target.clone()) {
                            inherited_order.push(rec.target.clone());
                        }
                        inherited_result_sources.insert(
                            rec.target.clone(),
                            parent.source_run_id_for(&rec.target).to_string(),
                        );
                        inherited_results.insert(rec.target.clone(), rec.clone());
                    }
                    let mut inherited_skipped: Vec<SkippedEntry> = Vec::new();
                    for skip in parent.effective_skipped() {
                        if seen_order.insert(skip.target.clone()) {
                            inherited_order.push(skip.target.clone());
                        }
                        if !reprobe_set.contains(&skip.target)
                            && !inherited_results.contains_key(&skip.target)
                        {
                            inherited_skipped.push(skip.clone());
                        }
                    }
                    for tid in &target_ids {
                        if seen_order.insert(tid.clone()) {
                            inherited_order.push(tid.clone());
                        }
                    }
                    Some((
                        parent_id,
                        parent_ordinal,
                        reprobe_set,
                        inherited_order,
                        inherited_results,
                        inherited_result_sources,
                        inherited_skipped,
                    ))
                })
        } else {
            None
        };

        let Some(run) = self.runs.get_mut(&run_id) else {
            return;
        };

        // 1. 按 (run_id, seq) 去重
        if !run.seen_seqs.insert(event.seq) {
            run.ignored_duplicate_events += 1;
            return;
        }

        // 2. 终结后拒绝迟到事件（包含重复终结事件）
        if run.terminal.is_some() {
            run.ignored_late_events += 1;
            return;
        }

        // 3. 序号连续性检查（首条应为 1，其余应为 last_seq + 1）
        if event.seq != run.last_seq + 1 {
            run.seq_gap_detected = true;
        }
        run.last_seq = run.last_seq.max(event.seq);
        run.raw_events.push(event.clone());

        // 4. 穷举十种事件名（禁用 `_ =>`）
        match event.event {
            EventName::RunStarted => {
                self.last_command_error = None;
                self.active_run_id = Some(run_id.clone());
                run.is_fixture = event.is_fixture;
                run.mode_label = event
                    .payload
                    .get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or(if event.is_fixture {
                        "FIXTURE"
                    } else {
                        "ONLINE"
                    })
                    .to_string();
                run.mode = match run.mode_label.as_str() {
                    "FIXTURE" => Some(Mode::Fixture),
                    "ONLINE" => Some(Mode::Online),
                    _ => None,
                };
                run.profile = event
                    .payload
                    .get("profile")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                run.catalog_revision = event
                    .payload
                    .get("catalog_revision")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                run.selected_ids = event
                    .payload
                    .get("selected_ids")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut lineage_note = String::new();
                if let Some((
                    parent_id,
                    parent_ordinal,
                    reprobe_set,
                    inherited_order,
                    inherited_results,
                    inherited_result_sources,
                    inherited_skipped,
                )) = pending_lineage_snapshot
                {
                    let rep_cnt = reprobe_set.len();
                    run.reprobe_from = Some(parent_id.clone());
                    run.reprobe_targets = reprobe_set;
                    run.inherited_order = inherited_order;
                    run.inherited_results = inherited_results;
                    run.inherited_result_sources = inherited_result_sources;
                    run.inherited_skipped = inherited_skipped;
                    lineage_note = if let Some(ord) = parent_ordinal {
                        format!(" · 基于第 {ord} 轮部分重测（{rep_cnt} 项）")
                    } else {
                        format!(" · 基于 {parent_id} 部分重测（{rep_cnt} 项）")
                    };
                }
                run.timeline.push(TimelineEntry {
                    seq: event.seq,
                    ts: event.ts.clone(),
                    event: event.event,
                    target: None,
                    summary: format!(
                        "运行开始 · 模式={} · 选中 {} 项{}{}",
                        run.mode_label,
                        run.selected_ids.len(),
                        run.profile
                            .as_deref()
                            .map(|p| format!(" · profile={p}"))
                            .unwrap_or_default(),
                        lineage_note
                    ),
                });
            }
            EventName::PreflightReady => {
                run.preflight_ready = true;
                run.admitted_ids = event
                    .payload
                    .get("admitted_ids")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                run.skipped = event
                    .payload
                    .get("skipped")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|item| {
                                let target = item.get("target")?.as_str()?.to_string();
                                let reason = item
                                    .get("reason")
                                    .and_then(Value::as_str)
                                    .unwrap_or("UNKNOWN")
                                    .to_string();
                                Some(SkippedEntry { target, reason })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                run.budget = event.payload.get("budget").cloned();
                run.preflight_path = event
                    .payload
                    .get("path")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<Path>(v).ok());
                run.timeline.push(TimelineEntry {
                    seq: event.seq,
                    ts: event.ts.clone(),
                    event: event.event,
                    target: None,
                    summary: format!(
                        "预检就绪 · 获准 {} / 跳过 {}（预检不等于探测成功）",
                        run.admitted_ids.len(),
                        run.skipped.len()
                    ),
                });
            }
            EventName::TargetStarted => {
                let target = event
                    .payload
                    .get("target")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let path_id = event
                    .payload
                    .get("path_id")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let attempt = event
                    .payload
                    .get("logical_attempt")
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                if !target.is_empty() {
                    run.in_progress_targets.insert(target.clone());
                }
                run.timeline.push(TimelineEntry {
                    seq: event.seq,
                    ts: event.ts.clone(),
                    event: event.event,
                    target: if target.is_empty() {
                        None
                    } else {
                        Some(target.clone())
                    },
                    summary: format!("开始目标 {target} · 路径 {path_id} · 逻辑尝试 #{attempt}"),
                });
            }
            EventName::EvidenceObserved => {
                let target = event
                    .payload
                    .get("target")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if let Some(evidence) = event
                    .payload
                    .get("evidence")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<Evidence>(v).ok())
                {
                    let summary = format!(
                        "观察证据 {} · claim={} · value={}",
                        evidence.id, evidence.claim, evidence.value
                    );
                    let entry = run.live_evidence.entry(target.clone()).or_default();
                    if !entry.iter().any(|existing| existing.id == evidence.id) {
                        entry.push(evidence);
                    }
                    run.timeline.push(TimelineEntry {
                        seq: event.seq,
                        ts: event.ts.clone(),
                        event: event.event,
                        target: Some(target),
                        summary,
                    });
                }
            }
            EventName::TargetFinished => {
                if let Some(result) = event
                    .payload
                    .get("result")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<ResultRecord>(v).ok())
                {
                    let target = result.target.clone();
                    run.in_progress_targets.remove(&target);
                    if !run.results_by_target.contains_key(&target) {
                        run.result_order.push(target.clone());
                    }
                    let summary = format!(
                        "目标完成 {} · {} · {} ms · 请求 {}{}",
                        target,
                        result.state.as_str(),
                        result.duration_ms,
                        result.request_count,
                        result
                            .reason
                            .as_deref()
                            .map(|r| format!(" · 原因={r}"))
                            .unwrap_or_default()
                    );
                    run.results_by_target.insert(target.clone(), result);
                    run.timeline.push(TimelineEntry {
                        seq: event.seq,
                        ts: event.ts.clone(),
                        event: event.event,
                        target: Some(target.clone()),
                        summary,
                    });
                    if self.selected_target_id.is_none() {
                        self.selected_target_id = Some(target);
                    }
                }
            }
            EventName::CoverageUpdated => {
                if let Some(coverage) = event
                    .payload
                    .get("coverage")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<Coverage>(v).ok())
                {
                    let summary = format!(
                        "覆盖快照更新 · 目录 {} / 选中 {} / 已覆盖 {} / 未覆盖 {}",
                        coverage.catalog_size,
                        coverage.selected_count,
                        coverage.covered.len(),
                        coverage.uncovered.len()
                    );
                    run.coverage = Some(coverage);
                    run.timeline.push(TimelineEntry {
                        seq: event.seq,
                        ts: event.ts.clone(),
                        event: event.event,
                        target: None,
                        summary,
                    });
                }
            }
            EventName::GuardPlanReady => {
                if let Some(plan) = event
                    .payload
                    .get("plan")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<GuardPlan>(v).ok())
                {
                    let summary = format!(
                        "Guard 只读预览 {} · safe_to_apply={} · applied={} · 主因={}",
                        plan.plan_id,
                        plan.safe_to_apply,
                        plan.applied,
                        plan.primary_reason.as_deref().unwrap_or("无")
                    );
                    if let Some(existing) = run.plans.iter_mut().find(|p| p.plan_id == plan.plan_id)
                    {
                        *existing = plan;
                    } else {
                        run.plans.push(plan);
                    }
                    run.timeline.push(TimelineEntry {
                        seq: event.seq,
                        ts: event.ts.clone(),
                        event: event.event,
                        target: None,
                        summary,
                    });
                }
            }
            EventName::Error => {
                let scope = event
                    .payload
                    .get("scope")
                    .and_then(Value::as_str)
                    .unwrap_or("global")
                    .to_string();
                let code = event
                    .payload
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("ERROR")
                    .to_string();
                let message_safe = event
                    .payload
                    .get("message_safe")
                    .and_then(Value::as_str)
                    .unwrap_or("发生未说明错误")
                    .to_string();
                let recoverable = event
                    .payload
                    .get("recoverable")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let target = event
                    .payload
                    .get("target")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let summary =
                    format!("错误 [{scope}/{code}] recoverable={recoverable}：{message_safe}");
                run.errors.push(RunErrorRecord {
                    seq: event.seq,
                    ts: event.ts.clone(),
                    scope,
                    code,
                    message_safe,
                    recoverable,
                    target: target.clone(),
                });
                run.timeline.push(TimelineEntry {
                    seq: event.seq,
                    ts: event.ts.clone(),
                    event: event.event,
                    target,
                    summary,
                });
            }
            EventName::RunFinished => {
                run.running = false;
                run.terminal = Some(TerminalKind::Finished);
                run.in_progress_targets.clear();
                if let Some(report) = event
                    .payload
                    .get("report")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<Report>(v).ok())
                {
                    let summary = format!(
                        "运行结束 · termination={} · 退出码={} · 墙钟={} ms · 网络请求={} / 模拟={}",
                        report.termination.as_str(),
                        report.exit_code,
                        report.wall_duration_ms,
                        report.network_request_count,
                        report.simulated_request_count
                    );
                    sync_terminal_report(run, report);
                    run.timeline.push(TimelineEntry {
                        seq: event.seq,
                        ts: event.ts.clone(),
                        event: event.event,
                        target: None,
                        summary,
                    });
                    if self.selected_target_id.is_none() {
                        if let Some(first) = run
                            .report
                            .as_ref()
                            .and_then(|r| r.results.first())
                            .map(|r| r.target.clone())
                        {
                            self.selected_target_id = Some(first);
                        }
                    }
                }
            }
            EventName::RunCancelled => {
                run.running = false;
                run.terminal = Some(TerminalKind::Cancelled);
                run.in_progress_targets.clear();
                if let Some(report) = event
                    .payload
                    .get("report")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<Report>(v).ok())
                {
                    let summary = format!(
                        "运行已取消 · termination={} · 退出码={} · 已覆盖 {} / 未覆盖 {}",
                        report.termination.as_str(),
                        report.exit_code,
                        report.coverage.covered.len(),
                        report.coverage.uncovered.len()
                    );
                    sync_terminal_report(run, report);
                    run.timeline.push(TimelineEntry {
                        seq: event.seq,
                        ts: event.ts.clone(),
                        event: event.event,
                        target: None,
                        summary,
                    });
                }
            }
        }
    }
}

/// 终结事件与 `Report` 对账：直接采用 core 终态快照，不自算覆盖或结果。
fn sync_terminal_report(run: &mut RunView, report: Report) {
    run.mode = Some(report.mode);
    run.coverage = Some(report.coverage.clone());
    run.result_order.clear();
    run.results_by_target.clear();
    for result in &report.results {
        run.result_order.push(result.target.clone());
        run.results_by_target
            .insert(result.target.clone(), result.clone());
    }
    if !report.plans.is_empty() {
        run.plans = report.plans.clone();
    }
    run.report = Some(report);
}
