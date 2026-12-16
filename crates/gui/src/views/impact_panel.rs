//! 服务影响独立页（beta3 N3+N7：4 张大 KPI 卡 + 只读说明卡 + 维度/候选工具条 + 服务影响表格 + 模型查看）。
//!
//! 严格红线（GUI 零判定）：
//! - 所有服务状态、依赖边与影响闭包原样消费自 `parallaxe_core::guard::plan_preview`、
//!   `Registry.dependencies` 与 `RunView` 已有观测记录，绝不在 GUI 层重新判定影响结论；
//! - 绝不自动写入系统或代理规则（`applied = false`、`rules_written = 0`、`rollback = NOTHING_APPLIED`）；
//! - 9 态全部复用 `render_state_badge`（穷举无兜底），零硬编码语义颜色。

use std::collections::BTreeSet;

use egui::{vec2, Align, Layout, Margin, RichText, Rounding, ScrollArea, Sense, Stroke, Ui};
use parallaxe_core::contracts::{GuardPlan, ResultRecord, State};
use parallaxe_core::guard::{self, GuardPreview, GuardRequest};
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::targets::{DependencyEdge, Registry};

use crate::brand_icons::paint_service_brand_icon;
use crate::icons::{icon, IconKind};
use crate::layout::{ActiveTab, ViewportTier};
use crate::state::AppState;
use crate::theme::{
    btn_outlined, btn_tonal, card_frame, kv_row, render_admonition, render_pill,
    render_state_badge, spaced_columns, subtle_well_frame, Palette, ThemeMode, FONT_BODY,
    FONT_DISPLAY, FONT_META, FONT_TITLE, RADIUS_MD, SPACE_1, SPACE_2, SPACE_3, SPACE_4,
};
use crate::views::{service_matrix::service_name, top_bar, UiAction};

/// 影响分析维度切换（与原型全维度 / 入口维度对齐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImpactDimension {
    #[default]
    All,
    Entrypoint,
}

/// 4 张 KPI 卡点击筛选口径。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImpactKpiFilter {
    #[default]
    All,
    LocalImpact,
    LocalHeld,
    Blocked,
}

/// 服务影响页持久视图状态（纯 UI 筛选与只读模型展开状态）。
#[derive(Debug, Default)]
pub struct ImpactViewState {
    pub dimension: ImpactDimension,
    pub kpi_filter: ImpactKpiFilter,
    /// 用户显式选择拟屏蔽预演的服务 ID（None 表示使用本轮全选集只读评估）。
    pub preview_service_id: Option<String>,
    pub query: String,
    /// 当前展开「查看模型」的目标 ID（只读展示核心 GuardPlan 与依赖闭包）。
    pub model_target_id: Option<String>,
    pub page: usize,
}

const IMPACT_PAGE_SIZE: usize = 25;

struct ImpactRow<'a> {
    target_id: String,
    host: String,
    record: Option<&'a ResultRecord>,
    protected: bool,
    incoming_edges: Vec<&'a DependencyEdge>,
    outgoing_edges: Vec<&'a DependencyEdge>,
    in_guard_closure: bool,
    blocked_targets_count: usize,
    locally_held: bool,
    is_blocked_or_issue: bool,
}

fn build_guard_preview_readonly(
    registry: &Registry,
    state: &AppState,
    targets: &[String],
) -> GuardPreview {
    let source_run_id = state
        .active_run_id
        .clone()
        .unwrap_or_else(|| "static-catalog".to_string());
    let results: Vec<ResultRecord> = state
        .active_run()
        .map(|r| r.current_run_results().into_iter().cloned().collect())
        .unwrap_or_default();
    let now = time::OffsetDateTime::now_utc();
    let source_interrupted = state.active_run().and_then(|r| r.termination())
        != Some(parallaxe_core::Termination::Complete);
    guard::plan_preview(
        registry,
        GuardRequest {
            run_id: &format!("impact-preview-{source_run_id}"),
            source_run_id: Some(&source_run_id),
            targets,
            results: &results,
            recorded_at: parallaxe_core::state::format_time(now),
            as_of: now.date(),
            source_interrupted,
        },
    )
}

fn target_dependency_edges<'a>(
    registry: &'a Registry,
    target_id: &str,
    host: &str,
) -> (Vec<&'a DependencyEdge>, Vec<&'a DependencyEdge>) {
    let svc_key = format!("svc:{target_id}");
    let host_key = format!("host:{host}");
    let mut incoming = Vec::new();
    let mut outgoing = Vec::new();
    for edge in &registry.dependencies.edges {
        if edge.src == svc_key || (!host.is_empty() && edge.src == host_key) {
            outgoing.push(edge);
        }
        if edge.dst == svc_key || (!host.is_empty() && edge.dst == host_key) {
            incoming.push(edge);
        }
    }
    (incoming, outgoing)
}

/// 渲染独立「服务影响」页面（只读消费 Guard 闭包与核心观测结果）。
#[allow(clippy::too_many_arguments)]
pub fn render(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    theme: ThemeMode,
    tier: ViewportTier,
    view: &mut ImpactViewState,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    let p = Palette::for_theme(theme);
    let locale = state.current_locale();
    let Some(run) = state.active_run() else {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                icon(ui, IconKind::Layers, 18.0, p.accent);
                ui.label(
                    RichText::new(translate(locale, "gui.page.impact", &[]))
                        .strong()
                        .size(FONT_TITLE)
                        .color(p.text_primary),
                );
            });
            ui.add_space(SPACE_2);
            ui.add(
                egui::Label::new(
                    RichText::new(translate(locale, "gui.impact.empty", &[]))
                        .size(FONT_BODY)
                        .color(p.text_secondary),
                )
                .wrap(),
            );
            ui.add_space(SPACE_3);
            ui.horizontal_wrapped(|ui| {
                if btn_tonal(ui, p, &translate(locale, "gui.nav.dashboard", &[]), true).clicked() {
                    actions.push(UiAction::SwitchTab(ActiveTab::Overview));
                }
                if btn_outlined(ui, p, &translate(locale, "gui.nav.guard_center", &[]), true)
                    .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Guard));
                }
            });
        });
        return;
    };

    // 收集本轮选集目标（优先用本轮结果 + 选中列表去重，不伪造额外条目）
    let mut target_ids: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    for rec in run.ordered_results() {
        if seen.insert(rec.target.clone()) {
            target_ids.push(rec.target.clone());
        }
    }
    for id in &run.selected_ids {
        if seen.insert(id.clone()) {
            target_ids.push(id.clone());
        }
    }

    // 拟屏蔽服务选择（复用核心 Guard 闭包预览，零写入、零发包）
    let preview_targets: Vec<String> = match &view.preview_service_id {
        Some(id) if !id.is_empty() => vec![id.clone()],
        _ => target_ids.clone(),
    };
    let preview = build_guard_preview_readonly(registry, state, &preview_targets);
    let plan: &GuardPlan = &preview.plan;
    let closure_nodes: BTreeSet<String> = plan
        .impact_closure
        .iter()
        .map(|n| {
            n.node
                .strip_prefix("svc:")
                .or_else(|| n.node.strip_prefix("host:"))
                .unwrap_or(n.node.as_str())
                .to_string()
        })
        .collect();
    let rejected_targets: BTreeSet<&str> = preview
        .audit
        .selection
        .rejected
        .iter()
        .map(|r| r.target.as_str())
        .collect();

    // 构造逐服务只读行（完全消费 core 字段，不做二次判定）
    let mut rows: Vec<ImpactRow<'_>> = Vec::with_capacity(target_ids.len());
    for tid in &target_ids {
        let entry = registry.get(tid);
        let host = entry.map(|t| t.host()).unwrap_or_default();
        let protected = entry.is_some_and(|t| t.raw.protected);
        let record = run
            .result_for(tid)
            .or_else(|| run.historical_result_for(tid));
        let (incoming_edges, outgoing_edges) = target_dependency_edges(registry, tid, &host);
        let in_guard_closure = closure_nodes.contains(tid.as_str())
            || (!host.is_empty() && closure_nodes.contains(host.as_str()))
            || plan.affected_services.iter().any(|s| s == tid);
        let locally_held = protected
            || rejected_targets.contains(tid.as_str())
            || record.is_some_and(|r| r.local_policy.protected || !r.local_policy.guard_eligible);
        let is_blocked_or_issue = record.is_some_and(|r| {
            matches!(
                r.state,
                State::Blocked | State::Restricted | State::LocalPathError
            )
        });
        let single_closure_count = if view.preview_service_id.as_deref() == Some(tid.as_str()) {
            plan.impact_closure.len()
        } else {
            incoming_edges.len() + outgoing_edges.len() + usize::from(in_guard_closure)
        };
        rows.push(ImpactRow {
            target_id: tid.clone(),
            host,
            record,
            protected,
            incoming_edges,
            outgoing_edges,
            in_guard_closure,
            blocked_targets_count: single_closure_count,
            locally_held,
            is_blocked_or_issue,
        });
    }

    // 4 张大 KPI 口径（严格来自本轮选集、核心闭包与核心状态）
    let affected_total = if view.preview_service_id.is_some() {
        plan.impact_closure.len().max(plan.affected_services.len())
    } else {
        rows.len()
    };
    let local_impact_total = rows
        .iter()
        .filter(|r| {
            r.in_guard_closure || !r.incoming_edges.is_empty() || !r.outgoing_edges.is_empty()
        })
        .count();
    let local_held_total = rows.iter().filter(|r| r.locally_held).count();
    let blocked_total = rows.iter().filter(|r| r.is_blocked_or_issue).count();

    // 1) 顶部 4 张大数字 KPI 卡（可点击联动筛选）
    let kpis = [
        (
            ImpactKpiFilter::All,
            translate(locale, "gui.impact.kpi.affected", &[]),
            affected_total,
            p.accent,
            IconKind::Layers,
        ),
        (
            ImpactKpiFilter::LocalImpact,
            translate(locale, "gui.impact.kpi.local_impact", &[]),
            local_impact_total,
            p.info_fg,
            IconKind::Link,
        ),
        (
            ImpactKpiFilter::LocalHeld,
            translate(locale, "gui.impact.kpi.local_held", &[]),
            local_held_total,
            p.warning_fg,
            IconKind::Lock,
        ),
        (
            ImpactKpiFilter::Blocked,
            translate(locale, "gui.impact.kpi.blocked", &[]),
            blocked_total,
            p.danger_fg,
            IconKind::Alert,
        ),
    ];
    let kpi_cols = if ui.available_width() < 680.0 { 2 } else { 4 };
    for (r_idx, chunk) in kpis.chunks(kpi_cols).enumerate() {
        if r_idx > 0 {
            ui.add_space(SPACE_3);
        }
        spaced_columns(ui, chunk.len(), SPACE_3, |col_ui, idx| {
            let (flt, title, val, col, ic) = &chunk[idx];
            let active = view.kpi_filter == *flt;
            let frame = card_frame(p).stroke(Stroke::new(
                if active { 1.5_f32 } else { 1.0_f32 },
                if active { p.accent } else { p.border },
            ));
            let resp = frame.show(col_ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(78.0);
                ui.horizontal(|ui| {
                    icon(ui, *ic, 14.0, if *val > 0 { *col } else { p.text_muted });
                    ui.label(RichText::new(title).size(FONT_META).color(p.text_secondary));
                });
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(val.to_string())
                        .monospace()
                        .strong()
                        .size(FONT_DISPLAY)
                        .color(if *val > 0 { *col } else { p.text_primary }),
                );
            });
            let click_resp = col_ui.interact(
                resp.response.rect,
                col_ui.make_persistent_id(("impact_kpi_tile", r_idx, idx)),
                Sense::click(),
            );
            if click_resp.clicked() {
                view.kpi_filter = if active { ImpactKpiFilter::All } else { *flt };
                view.page = 0;
            }
        });
    }

    ui.add_space(SPACE_3);

    // 2) 只读边界说明卡（不自动写系统配置）
    render_admonition(ui, p.info_bg, p.info_fg, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            icon(ui, IconKind::Guard, 15.0, p.info_fg);
            ui.add(
                egui::Label::new(
                    RichText::new(translate(locale, "gui.impact.readonly_banner", &[]))
                        .size(FONT_META)
                        .color(p.text_primary),
                )
                .wrap(),
            );
            render_pill(
                ui,
                "applied=false · rules_written=0",
                p.info_fg,
                p.card,
                p.info_fg,
            );
        });
    });

    ui.add_space(SPACE_3);

    // 3) 工具条（拟屏蔽服务选择 + 全维度/入口维度切换 + 搜索 + 轮次选择器）
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_2);

            // 拟屏蔽服务下拉（复用 Guard 闭包预览）
            let all_run_lbl = if locale == Locale::EnUs {
                "All selected in run".to_string()
            } else {
                "本轮全部选中服务".to_string()
            };
            let current_svc_lbl = view
                .preview_service_id
                .as_deref()
                .map(|id| service_name(id).to_string())
                .unwrap_or_else(|| all_run_lbl.clone());
            egui::ComboBox::from_id_salt("impact_preview_svc")
                .selected_text(current_svc_lbl)
                .width(190.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(view.preview_service_id.is_none(), &all_run_lbl)
                        .clicked()
                    {
                        view.preview_service_id = None;
                        view.page = 0;
                    }
                    for id in &target_ids {
                        let sel = view.preview_service_id.as_deref() == Some(id.as_str());
                        if ui
                            .selectable_label(sel, format!("{} ({id})", service_name(id)))
                            .clicked()
                        {
                            view.preview_service_id = Some(id.clone());
                            view.page = 0;
                        }
                    }
                });

            // 全维度 / 入口维度切换
            for (dim, key) in [
                (ImpactDimension::All, "gui.impact.dim.all"),
                (ImpactDimension::Entrypoint, "gui.impact.dim.entry"),
            ] {
                if ui
                    .selectable_label(view.dimension == dim, translate(locale, key, &[]))
                    .clicked()
                {
                    view.dimension = dim;
                    view.page = 0;
                }
            }

            // 搜索框
            let prev_q = view.query.clone();
            let q_w = if tier == ViewportTier::Narrow {
                ui.available_width().max(150.0)
            } else {
                220.0
            };
            ui.add(
                egui::TextEdit::singleline(&mut view.query)
                    .hint_text(translate(locale, "gui.impact.search_hint", &[]))
                    .desired_width(q_w),
            );
            if view.query != prev_q {
                view.page = 0;
            }

            let has_filters = view.kpi_filter != ImpactKpiFilter::All
                || view.preview_service_id.is_some()
                || !view.query.is_empty();
            if has_filters
                && btn_outlined(
                    ui,
                    p,
                    &translate(locale, "gui.matrix.clear_filters", &[]),
                    true,
                )
                .clicked()
            {
                view.kpi_filter = ImpactKpiFilter::All;
                view.preview_service_id = None;
                view.query.clear();
                view.page = 0;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                top_bar::run_picker_combo(ui, state, locale, "impact_run_picker", actions);
            });
        });

        ui.add_space(SPACE_3);

        // 筛选行
        let q = view.query.trim().to_ascii_lowercase();
        let filtered: Vec<&ImpactRow<'_>> = rows
            .iter()
            .filter(|row| {
                let kpi_ok = match view.kpi_filter {
                    ImpactKpiFilter::All => true,
                    ImpactKpiFilter::LocalImpact => {
                        row.in_guard_closure
                            || !row.incoming_edges.is_empty()
                            || !row.outgoing_edges.is_empty()
                    }
                    ImpactKpiFilter::LocalHeld => row.locally_held,
                    ImpactKpiFilter::Blocked => row.is_blocked_or_issue,
                };
                let dim_ok = match view.dimension {
                    ImpactDimension::All => true,
                    ImpactDimension::Entrypoint => {
                        !row.host.is_empty()
                            && (!row.incoming_edges.is_empty()
                                || !row.outgoing_edges.is_empty()
                                || row.in_guard_closure)
                    }
                };
                let q_ok = q.is_empty()
                    || row.target_id.to_ascii_lowercase().contains(&q)
                    || service_name(&row.target_id)
                        .to_ascii_lowercase()
                        .contains(&q)
                    || row.host.to_ascii_lowercase().contains(&q);
                kpi_ok && dim_ok && q_ok
            })
            .collect();

        if filtered.is_empty() {
            subtle_well_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(if locale == Locale::EnUs {
                        "No services match the current filter."
                    } else {
                        "当前筛选条件下暂无匹配的服务影响条目。"
                    })
                    .size(FONT_BODY)
                    .color(p.text_secondary),
                );
            });
            return;
        }

        let total_pages = filtered.len().div_ceil(IMPACT_PAGE_SIZE).max(1);
        if view.page >= total_pages {
            view.page = total_pages - 1;
        }
        let start = view.page * IMPACT_PAGE_SIZE;
        let page_slice = &filtered[start..(start + IMPACT_PAGE_SIZE).min(filtered.len())];

        if tier == ViewportTier::Narrow || ui.available_width() < 760.0 {
            // 窄屏堆叠卡片视图（零横向溢出）
            for (idx, row) in page_slice.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(SPACE_2);
                }
                subtle_well_frame(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        paint_service_brand_icon(ui, &row.target_id, 20.0, p);
                        ui.label(
                            RichText::new(service_name(&row.target_id))
                                .strong()
                                .size(FONT_BODY)
                                .color(p.text_primary),
                        );
                        if let Some(rec) = row.record {
                            render_state_badge(ui, rec.state, theme, locale, show_tech);
                        } else {
                            render_pill(
                                ui,
                                if locale == Locale::EnUs {
                                    "Not observed"
                                } else {
                                    "本轮未观测"
                                },
                                p.text_muted,
                                p.card,
                                p.border,
                            );
                        }
                    });
                    ui.add_space(SPACE_1);
                    let dep_summary = format_dep_summary(row, locale);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{dep_summary} · {} {}",
                                translate(locale, "gui.impact.col.blocked_targets", &[]),
                                row.blocked_targets_count
                            ))
                            .size(FONT_META)
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(SPACE_1);
                    ui.horizontal_wrapped(|ui| {
                        if btn_outlined(
                            ui,
                            p,
                            &translate(locale, "gui.impact.btn.view_model", &[]),
                            true,
                        )
                        .clicked()
                        {
                            view.model_target_id = Some(row.target_id.clone());
                        }
                        if btn_tonal(
                            ui,
                            p,
                            &translate(locale, "gui.impact.btn.view_evidence", &[]),
                            true,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::SelectTarget(row.target_id.clone()));
                            actions.push(UiAction::SwitchTab(ActiveTab::Services));
                        }
                    });
                });
            }
        } else {
            // 桌面宽屏 5 列表格（服务 / 判定结果 / 影响规则依赖 / 阻断目标数 / 操作）
            let avail_w = ui.available_width();
            let col_w = [
                (avail_w * 0.24).clamp(170.0, 260.0),
                (avail_w * 0.16).clamp(120.0, 175.0),
                (avail_w * 0.27).clamp(180.0, 320.0),
                (avail_w * 0.11).clamp(80.0, 115.0),
                (avail_w * 0.20).clamp(168.0, 220.0),
            ];
            let total_w: f32 = col_w.iter().sum::<f32>() + SPACE_2 * 4.0 + SPACE_4;
            egui::Frame::none()
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .rounding(Rounding::same(RADIUS_MD))
                .show(ui, |ui| {
                    ui.set_max_width(avail_w);
                    ScrollArea::horizontal()
                        .id_salt("impact_table_hscroll")
                        .max_width(avail_w)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_min_width(total_w.max(avail_w - 2.0));
                            egui::Frame::none()
                                .fill(p.table_head_bg)
                                .inner_margin(Margin::symmetric(SPACE_2, SPACE_2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = SPACE_2;
                                        let headers = [
                                            translate(locale, "gui.impact.col.service", &[]),
                                            translate(locale, "gui.impact.col.verdict", &[]),
                                            translate(locale, "gui.impact.col.deps", &[]),
                                            translate(
                                                locale,
                                                "gui.impact.col.blocked_targets",
                                                &[],
                                            ),
                                            translate(locale, "gui.impact.col.actions", &[]),
                                        ];
                                        for (w, h) in col_w.into_iter().zip(&headers) {
                                            ui.allocate_ui_with_layout(
                                                vec2(w, 20.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    ui.set_min_width(w);
                                                    ui.set_max_width(w);
                                                    ui.label(
                                                        RichText::new(h)
                                                            .size(FONT_META)
                                                            .strong()
                                                            .color(p.text_secondary),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                });

                            for (idx, row) in page_slice.iter().enumerate() {
                                let bg = if idx % 2 == 1 {
                                    p.table_even_bg
                                } else {
                                    p.card
                                };
                                egui::Frame::none()
                                    .fill(bg)
                                    .inner_margin(Margin::symmetric(SPACE_2, SPACE_2))
                                    .show(ui, |ui| {
                                        ui.horizontal_top(|ui| {
                                            ui.spacing_mut().item_spacing.x = SPACE_2;
                                            // 列 0：服务
                                            ui.allocate_ui_with_layout(
                                                vec2(col_w[0], 0.0),
                                                Layout::top_down(Align::Min),
                                                |ui| {
                                                    ui.set_width(col_w[0]);
                                                    ui.horizontal(|ui| {
                                                        paint_service_brand_icon(
                                                            ui,
                                                            &row.target_id,
                                                            18.0,
                                                            p,
                                                        );
                                                        ui.label(
                                                            RichText::new(service_name(
                                                                &row.target_id,
                                                            ))
                                                            .strong()
                                                            .size(FONT_BODY)
                                                            .color(p.text_primary),
                                                        );
                                                    });
                                                    ui.label(
                                                        RichText::new(&row.host)
                                                            .monospace()
                                                            .size(11.0)
                                                            .color(p.text_muted),
                                                    );
                                                },
                                            );
                                            // 列 1：判定结果
                                            ui.allocate_ui_with_layout(
                                                vec2(col_w[1], 0.0),
                                                Layout::top_down(Align::Min),
                                                |ui| {
                                                    ui.set_width(col_w[1]);
                                                    if let Some(rec) = row.record {
                                                        render_state_badge(
                                                            ui, rec.state, theme, locale, show_tech,
                                                        );
                                                    } else {
                                                        render_pill(
                                                            ui,
                                                            if locale == Locale::EnUs {
                                                                "Not observed"
                                                            } else {
                                                                "本轮未观测"
                                                            },
                                                            p.text_muted,
                                                            p.card_alt,
                                                            p.border,
                                                        );
                                                    }
                                                },
                                            );
                                            // 列 2：影响规则依赖
                                            ui.allocate_ui_with_layout(
                                                vec2(col_w[2], 0.0),
                                                Layout::top_down(Align::Min),
                                                |ui| {
                                                    ui.set_width(col_w[2]);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(format_dep_summary(
                                                                row, locale,
                                                            ))
                                                            .size(FONT_META)
                                                            .color(p.text_primary),
                                                        )
                                                        .wrap(),
                                                    );
                                                    if row.protected {
                                                        render_pill(
                                                            ui,
                                                            if locale == Locale::EnUs {
                                                                "Protected"
                                                            } else {
                                                                "受保护"
                                                            },
                                                            p.warning_fg,
                                                            p.warning_bg,
                                                            p.warning_fg,
                                                        );
                                                    }
                                                },
                                            );
                                            // 列 3：阻断目标数
                                            ui.allocate_ui_with_layout(
                                                vec2(col_w[3], 0.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    ui.set_min_width(col_w[3]);
                                                    ui.set_max_width(col_w[3]);
                                                    ui.label(
                                                        RichText::new(
                                                            row.blocked_targets_count.to_string(),
                                                        )
                                                        .monospace()
                                                        .strong()
                                                        .size(FONT_BODY)
                                                        .color(if row.blocked_targets_count > 0 {
                                                            p.warning_fg
                                                        } else {
                                                            p.text_secondary
                                                        }),
                                                    );
                                                },
                                            );
                                            // 列 4：操作
                                            ui.allocate_ui_with_layout(
                                                vec2(col_w[4], 0.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    ui.set_min_width(col_w[4]);
                                                    ui.set_max_width(col_w[4]);
                                                    if btn_outlined(
                                                        ui,
                                                        p,
                                                        &translate(
                                                            locale,
                                                            "gui.impact.btn.view_model",
                                                            &[],
                                                        ),
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        view.model_target_id =
                                                            Some(row.target_id.clone());
                                                    }
                                                    if btn_tonal(
                                                        ui,
                                                        p,
                                                        &translate(
                                                            locale,
                                                            "gui.impact.btn.view_evidence",
                                                            &[],
                                                        ),
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::SelectTarget(
                                                            row.target_id.clone(),
                                                        ));
                                                        actions.push(UiAction::SwitchTab(
                                                            ActiveTab::Services,
                                                        ));
                                                    }
                                                },
                                            );
                                        });
                                    });
                            }
                        });
                });
        }

        if filtered.len() > IMPACT_PAGE_SIZE {
            ui.add_space(SPACE_2);
            top_bar::render_pager(
                ui,
                p,
                &mut view.page,
                filtered.len(),
                IMPACT_PAGE_SIZE,
                locale,
            );
        }
    });

    // 4) 若用户点击「查看模型」，展示该服务的只读影响模型与依赖闭包卡片（零发包、不写规则）
    if let Some(model_tid) = view.model_target_id.clone() {
        ui.add_space(SPACE_3);
        let single_preview =
            build_guard_preview_readonly(registry, state, std::slice::from_ref(&model_tid));
        let entry = registry.get(&model_tid);
        let host = entry.map(|t| t.host()).unwrap_or_default();
        let (inc, out) = target_dependency_edges(registry, &model_tid, &host);
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                paint_service_brand_icon(ui, &model_tid, 20.0, p);
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        service_name(&model_tid),
                        translate(locale, "gui.impact.model.title", &[])
                    ))
                    .strong()
                    .size(FONT_TITLE)
                    .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if btn_outlined(
                        ui,
                        p,
                        &translate(locale, "gui.guard.modal.close", &[]),
                        true,
                    )
                    .clicked()
                    {
                        view.model_target_id = None;
                    }
                });
            });
            ui.add_space(SPACE_2);
            kv_row(
                ui,
                p,
                if locale == Locale::EnUs { "Target / Host" } else { "目标 / 主机" },
                110.0,
                &format!("{model_tid} ({host})"),
                true,
            );
            kv_row(
                ui,
                p,
                if locale == Locale::EnUs { "Guard plan" } else { "Guard 结论" },
                110.0,
                &format!(
                    "safe_to_apply={} · applied={} · rules_written={} · rollback={}",
                    single_preview.plan.safe_to_apply,
                    single_preview.plan.applied,
                    single_preview.audit.after.rules_written,
                    single_preview.audit.rollback.status
                ),
                true,
            );
            if let Some(reason) = &single_preview.plan.primary_reason {
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Primary reason" } else { "主拦截原因" },
                    110.0,
                    reason,
                    true,
                );
            }
            ui.add_space(SPACE_2);
            subtle_well_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(if locale == Locale::EnUs {
                        format!(
                            "Dependency closure nodes ({}) · Registered edges (in {} / out {})",
                            single_preview.plan.impact_closure.len(),
                            inc.len(),
                            out.len()
                        )
                    } else {
                        format!(
                            "Guard 影响闭包节点（{}）· 目录登记依赖边（入 {} / 出 {}）",
                            single_preview.plan.impact_closure.len(),
                            inc.len(),
                            out.len()
                        )
                    })
                    .strong()
                    .size(FONT_META)
                    .color(p.text_secondary),
                );
                if single_preview.plan.impact_closure.is_empty() && inc.is_empty() && out.is_empty()
                {
                    ui.label(
                        RichText::new(if locale == Locale::EnUs {
                            "No explicit dependency edges or closure nodes registered for this target."
                        } else {
                            "当前目标暂无显式登记的依赖边或影响闭包节点，专属性需另行核对。"
                        })
                        .size(FONT_META)
                        .color(p.text_muted),
                    );
                } else {
                    for node in single_preview.plan.impact_closure.iter().take(16) {
                        ui.label(
                            RichText::new(format!(
                                "• [{:?}] {} {}",
                                node.role,
                                node.node,
                                node.via
                                    .as_deref()
                                    .map(|v| format!("via {v}"))
                                    .unwrap_or_default()
                            ))
                            .monospace()
                            .size(FONT_META)
                            .color(p.text_primary),
                        );
                    }
                    for edge in inc.iter().chain(out.iter()).take(12) {
                        ui.label(
                            RichText::new(format!(
                                "• {} -> {} [{}]",
                                edge.src, edge.dst, edge.kind
                            ))
                            .monospace()
                            .size(FONT_META)
                            .color(p.text_secondary),
                        );
                    }
                }
            });
        });
    }
}

fn format_dep_summary(row: &ImpactRow<'_>, locale: Locale) -> String {
    let total_edges = row.incoming_edges.len() + row.outgoing_edges.len();
    if total_edges > 0 {
        let mut kinds: Vec<&str> = row
            .incoming_edges
            .iter()
            .chain(row.outgoing_edges.iter())
            .map(|e| e.kind.as_str())
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        if locale == Locale::EnUs {
            format!("{total_edges} rule(s) · {}", kinds.join(", "))
        } else {
            format!("{total_edges} 条登记依赖 · {}", kinds.join(" / "))
        }
    } else if row.in_guard_closure {
        if locale == Locale::EnUs {
            "In Guard impact closure".to_string()
        } else {
            "位于 Guard 影响闭包".to_string()
        }
    } else if locale == Locale::EnUs {
        "No registered dependency edge".to_string()
    } else {
        "暂无登记依赖规则".to_string()
    }
}
