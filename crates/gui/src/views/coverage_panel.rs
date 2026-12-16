//! 覆盖明细页（beta3 L2/L4/L5：6 筛选页签 + 搜索 + 目录未选 + 28 项分页 + 轮次选择器）。
//!
//! 严格消费 `Coverage` 完整快照与 `RunView` 已有记录，绝不把未覆盖当作已通过，绝不做二次判定。

use std::collections::BTreeSet;

use egui::{vec2, Margin, RichText, Rounding, Stroke, Ui};
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::targets::Registry;

use crate::brand_icons::paint_service_brand_icon;
use crate::icons::{icon, IconKind};
use crate::layout::ViewportTier;
use crate::state::AppState;
use crate::theme::{
    card_frame, render_animated_bar, render_pill, render_state_badge, spaced_columns,
    subtle_well_frame, Palette, ThemeMode, FONT_BODY, FONT_DISPLAY, FONT_META, FONT_TITLE,
    RADIUS_MD, SPACE_1, SPACE_2, SPACE_3,
};
use crate::views::{service_matrix::service_name, top_bar, UiAction};

/// 覆盖页 6 个筛选页签（与原型 `coveragePage()` 第 2799 行对齐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoverageFilterTab {
    #[default]
    AllSelected,
    Uncovered,
    Covered,
    Fresh,
    Inherited,
    Unselected,
}

/// 覆盖页持久视图状态（页签、搜索词、分页页码）。
#[derive(Debug, Default)]
pub struct CoverageViewState {
    pub tab: CoverageFilterTab,
    pub query: String,
    pub page: usize,
}

const COVERAGE_PAGE_SIZE: usize = 28;

struct CoverageRow {
    target_id: String,
    covered_requests: Option<(u64, bool)>,
    state: Option<parallaxe_core::contracts::State>,
    reason_label: String,
    source_label: String,
    is_unselected: bool,
}

fn uncovered_reason_human(reason: &str, locale: Locale) -> String {
    match (reason, locale) {
        ("NOT_SELECTED", Locale::ZhCn) => "未选中（不在本次检测范围）".into(),
        ("NOT_SELECTED", Locale::EnUs) => "Not selected for this scope".into(),
        ("NO_ADMISSION", Locale::ZhCn) => "未获联网准入（零发包基线）".into(),
        ("NO_ADMISSION", Locale::EnUs) => "Not admitted (zero-packet baseline)".into(),
        ("BUDGET_EXHAUSTED", Locale::ZhCn) => "连接预算已达上限，未启动".into(),
        ("BUDGET_EXHAUSTED", Locale::EnUs) => "Connection budget exhausted before start".into(),
        ("CANCELLED_BEFORE_START", Locale::ZhCn) => "任务已取消，未启动".into(),
        ("CANCELLED_BEFORE_START", Locale::EnUs) => "Cancelled before start".into(),
        ("TIMED_OUT_BEFORE_START", Locale::ZhCn) => "总时限耗尽，未启动".into(),
        ("TIMED_OUT_BEFORE_START", Locale::EnUs) => "Timed out before start".into(),
        ("UNSUPPORTED_SCOPE", Locale::ZhCn) => "当前平台或模式不支持".into(),
        ("UNSUPPORTED_SCOPE", Locale::EnUs) => "Unsupported in current platform/mode".into(),
        (_, Locale::ZhCn) => "本次未覆盖".into(),
        (_, Locale::EnUs) => "Uncovered in this run".into(),
    }
}

/// 渲染覆盖明细视图（含 6 筛选页签、搜索框、轮次选择器、28 项分页与目录未选项）。
#[allow(clippy::too_many_arguments)]
pub fn render(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    theme: ThemeMode,
    tier: ViewportTier,
    only_selected_uncovered: &mut bool,
    view: &mut CoverageViewState,
    actions: &mut Vec<UiAction>,
) {
    let p = Palette::for_theme(theme);
    let locale = state.current_locale();
    let Some(run) = state.active_run() else {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(if locale == Locale::EnUs {
                    "No coverage snapshot yet. Start a check or open an offline fixture to inspect coverage."
                } else {
                    "尚无覆盖快照；启动检测或离线演示后将在此列出本次覆盖与未覆盖明细。"
                })
                .size(FONT_BODY)
                .color(p.text_secondary),
            );
        });
        return;
    };
    let Some(cov) = &run.coverage else {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!(
                    "尚未收到覆盖快照（当前预检选中 {} / 获准 {} / 跳过 {}）。",
                    run.selected_ids.len(),
                    run.admitted_ids.len(),
                    run.skipped.len()
                ))
                .size(FONT_BODY)
                .color(p.text_secondary),
            );
        });
        return;
    };

    let selected_uncovered_count = cov.uncovered.iter().filter(|u| u.selected).count();
    let unselected_catalog_count = cov.uncovered.len().saturating_sub(selected_uncovered_count);
    let inherited_count = run.inherited_count();
    let fresh_count = run.current_run_results().len();
    // N10 口径（严格复用 G3 本轮与历史分离口径，绝不编造）：
    let pending_count = if run.running {
        run.selected_ids
            .iter()
            .filter(|id| {
                run.fresh_result_for(id).is_none() && !run.skipped.iter().any(|s| s.target == **id)
            })
            .count()
    } else {
        0
    };
    let skipped_this_run_count = if run.running {
        run.skipped.len()
    } else {
        selected_uncovered_count.max(run.skipped.len())
    };
    let coverage_ratio = if cov.selected_count > 0 {
        (cov.covered.len() as f32 / cov.selected_count as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // 1) N10：4 张大数字 KPI 卡（已覆盖/选中、本轮跳过、尚待完成、目录其余未选）— 复用 card_frame，零硬编码色，点击直切下方筛选页签
    let kpis = [
        (
            CoverageFilterTab::Covered,
            translate(locale, "gui.coverage.kpi.covered_selected", &[]),
            format!("{} / {}", cov.covered.len(), cov.selected_count),
            IconKind::Coverage,
            p.accent,
            Some(coverage_ratio),
        ),
        (
            CoverageFilterTab::Uncovered,
            translate(locale, "gui.coverage.kpi.skipped", &[]),
            skipped_this_run_count.to_string(),
            IconKind::Alert,
            if skipped_this_run_count > 0 {
                p.warning_fg
            } else {
                p.text_primary
            },
            None,
        ),
        (
            CoverageFilterTab::AllSelected,
            translate(locale, "gui.coverage.kpi.pending", &[]),
            pending_count.to_string(),
            IconKind::Timeline,
            if pending_count > 0 {
                p.info_fg
            } else {
                p.text_primary
            },
            None,
        ),
        (
            CoverageFilterTab::Unselected,
            translate(locale, "gui.coverage.kpi.unselected", &[]),
            unselected_catalog_count.to_string(),
            IconKind::Catalog,
            p.text_secondary,
            None,
        ),
    ];
    let kpi_cols = if ui.available_width() < 680.0 { 2 } else { 4 };
    for (r_idx, chunk) in kpis.chunks(kpi_cols).enumerate() {
        if r_idx > 0 {
            ui.add_space(SPACE_3);
        }
        spaced_columns(ui, chunk.len(), SPACE_3, |col_ui, idx| {
            let (target_tab, title, value, ic, col, ratio) = &chunk[idx];
            let active = view.tab == *target_tab;
            let frame = card_frame(p).stroke(Stroke::new(
                if active { 1.5_f32 } else { 1.0_f32 },
                if active { p.accent } else { p.border },
            ));
            let resp = frame.show(col_ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(84.0);
                ui.horizontal(|ui| {
                    icon(ui, *ic, 14.0, *col);
                    ui.label(RichText::new(title).size(FONT_META).color(p.text_secondary));
                });
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(value)
                        .monospace()
                        .strong()
                        .size(FONT_DISPLAY)
                        .color(*col),
                );
                if let Some(r) = *ratio {
                    ui.add_space(SPACE_1);
                    render_animated_bar(
                        ui,
                        ui.make_persistent_id("coverage_kpi_bar"),
                        r,
                        4.0,
                        p.accent,
                        p.border_subtle,
                    );
                }
            });
            if col_ui
                .interact(
                    resp.response.rect,
                    col_ui.make_persistent_id(("cov_kpi_tile", r_idx, idx)),
                    egui::Sense::click(),
                )
                .clicked()
            {
                view.tab = *target_tab;
                view.page = 0;
                if *target_tab == CoverageFilterTab::Unselected {
                    *only_selected_uncovered = false;
                }
            }
        });
    }

    ui.add_space(SPACE_3);

    // 1b) 顶部覆盖口径说明与轮次选择器卡
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_2;
            ui.label(
                RichText::new(if locale == Locale::EnUs {
                    "Coverage Snapshot"
                } else {
                    "覆盖明细快照"
                })
                .strong()
                .size(FONT_TITLE)
                .color(p.text_primary),
            );
            render_pill(
                ui,
                &format!(
                    "{} {}",
                    if locale == Locale::EnUs { "Catalog" } else { "目录" },
                    cov.catalog_size
                ),
                p.text_secondary,
                p.card_alt,
                p.border,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // L5：覆盖页顶部轮次选择器
                top_bar::run_picker_combo(ui, state, locale, "coverage_run_picker", actions);
            });
        });
        ui.add_space(SPACE_2);
        ui.label(
            RichText::new(if locale == Locale::EnUs {
                "First transport attempt counts as covered (even if transport failed, lack of signal is not a region verdict); unselected, unadmitted, budget-capped or cancelled items stay uncovered."
            } else {
                "口径说明：首个传输尝试即计入「本次覆盖」（失败也算已尝试，但无地区信号≠地区已判定）；未选、未获准、预算耗尽或取消未启动均归「本次未覆盖」。"
            })
            .size(FONT_META)
            .color(p.text_secondary),
        );
    });

    ui.add_space(SPACE_3);

    // 2) L2 筛选工具栏：6 个分段页签 + 搜索框 + 仅看本次已选未覆盖开关
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            let tab_specs = [
                (
                    CoverageFilterTab::AllSelected,
                    "gui.coverage.tab.all",
                    cov.selected_count as usize,
                ),
                (
                    CoverageFilterTab::Uncovered,
                    "gui.coverage.tab.uncovered",
                    selected_uncovered_count,
                ),
                (
                    CoverageFilterTab::Covered,
                    "gui.coverage.tab.covered",
                    cov.covered.len(),
                ),
                (
                    CoverageFilterTab::Fresh,
                    "gui.coverage.tab.fresh",
                    fresh_count,
                ),
                (
                    CoverageFilterTab::Inherited,
                    "gui.coverage.tab.inherited",
                    inherited_count,
                ),
                (
                    CoverageFilterTab::Unselected,
                    "gui.coverage.tab.unselected",
                    unselected_catalog_count,
                ),
            ];
            for (tab, key, cnt) in tab_specs {
                let lbl = format!("{} ({cnt})", translate(locale, key, &[]));
                if ui.selectable_label(view.tab == tab, lbl).clicked() {
                    view.tab = tab;
                    view.page = 0;
                    if tab == CoverageFilterTab::Unselected {
                        *only_selected_uncovered = false;
                    }
                }
            }
        });
        ui.add_space(SPACE_2);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            let q_w = if tier == ViewportTier::Narrow {
                ui.available_width().max(140.0)
            } else {
                260.0
            };
            let prev_q = view.query.clone();
            ui.add(
                egui::TextEdit::singleline(&mut view.query)
                    .hint_text(translate(locale, "gui.coverage.search_hint", &[]))
                    .desired_width(q_w),
            );
            if view.query != prev_q {
                view.page = 0;
            }
            if !view.query.is_empty() && ui.small_button("×").clicked() {
                view.query.clear();
                view.page = 0;
            }
        });

        ui.add_space(SPACE_3);

        // 3) 按当前页签与搜索词构造条目集合
        let q = view.query.trim().to_ascii_lowercase();
        let covered_map: std::collections::BTreeMap<&str, (u64, bool)> = cov
            .covered
            .iter()
            .map(|c| (c.target.as_str(), (c.request_count, c.http_received)))
            .collect();
        let selected_set: BTreeSet<&str> = run.selected_ids.iter().map(String::as_str).collect();

        let mut rows: Vec<CoverageRow> = Vec::new();
        if view.tab == CoverageFilterTab::Unselected {
            // 目录其余未选（来自 cov.uncovered 中 !selected，若为空则回退枚举 registry 未选条目）
            let mut seen = BTreeSet::new();
            for u in cov.uncovered.iter().filter(|u| !u.selected) {
                seen.insert(u.target.as_str());
                rows.push(CoverageRow {
                    target_id: u.target.clone(),
                    covered_requests: None,
                    state: None,
                    reason_label: uncovered_reason_human(&u.reason, locale),
                    source_label: translate(locale, "gui.coverage.tab.unselected", &[]),
                    is_unselected: true,
                });
            }
            if rows.is_empty() {
                for entry in registry.entries() {
                    if !selected_set.contains(entry.id()) && !seen.contains(entry.id()) {
                        rows.push(CoverageRow {
                            target_id: entry.id().to_string(),
                            covered_requests: None,
                            state: None,
                            reason_label: uncovered_reason_human("NOT_SELECTED", locale),
                            source_label: translate(locale, "gui.coverage.tab.unselected", &[]),
                            is_unselected: true,
                        });
                    }
                }
            }
        } else {
            // 先收集已覆盖或已有结果条目
            let mut handled = BTreeSet::new();
            for res in run.ordered_results() {
                let inherited = run.is_inherited_result(&res.target);
                let is_cov = covered_map.contains_key(res.target.as_str());
                let keep = match view.tab {
                    CoverageFilterTab::AllSelected => true,
                    CoverageFilterTab::Covered => is_cov,
                    CoverageFilterTab::Uncovered => !is_cov,
                    CoverageFilterTab::Fresh => !inherited,
                    CoverageFilterTab::Inherited => inherited,
                    CoverageFilterTab::Unselected => false,
                };
                if keep {
                    let src_label = if inherited {
                        let sid = run.source_run_id_for(&res.target);
                        let ord = state
                            .run_ordinal(sid)
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| sid.to_string());
                        translate(locale, "gui.matrix.exec.inherited_tag", &[&ord])
                    } else {
                        translate(locale, "gui.overview.services.tab_fresh", &[])
                    };
                    let req_info = covered_map.get(res.target.as_str()).copied();
                    let reason_label = match req_info {
                        Some((cnt, true)) => {
                            if locale == Locale::EnUs {
                                format!("HTTP received · {cnt} req")
                            } else {
                                format!("已收 HTTP · 请求 {cnt}")
                            }
                        }
                        Some((cnt, false)) => {
                            if locale == Locale::EnUs {
                                format!("Failed before HTTP · {cnt} req")
                            } else {
                                format!("传输前失败 · 请求 {cnt}")
                            }
                        }
                        None => src_label.clone(),
                    };
                    handled.insert(res.target.clone());
                    rows.push(CoverageRow {
                        target_id: res.target.clone(),
                        covered_requests: req_info,
                        state: Some(res.state),
                        reason_label,
                        source_label: src_label,
                        is_unselected: false,
                    });
                }
            }
            // 再补齐本轮已选但未覆盖条目
            if matches!(
                view.tab,
                CoverageFilterTab::AllSelected | CoverageFilterTab::Uncovered
            ) {
                for u in cov.uncovered.iter().filter(|u| u.selected) {
                    if handled.contains(&u.target) {
                        continue;
                    }
                    rows.push(CoverageRow {
                        target_id: u.target.clone(),
                        covered_requests: None,
                        state: None,
                        reason_label: uncovered_reason_human(&u.reason, locale),
                        source_label: translate(locale, "gui.matrix.exec.skipped", &[]),
                        is_unselected: false,
                    });
                }
            }
        }

        // 应用搜索过滤
        if !q.is_empty() {
            rows.retain(|r| {
                r.target_id.to_ascii_lowercase().contains(&q)
                    || service_name(&r.target_id).to_ascii_lowercase().contains(&q)
                    || r.reason_label.to_ascii_lowercase().contains(&q)
                    || r.source_label.to_ascii_lowercase().contains(&q)
            });
        }

        let total_filtered = rows.len();
        if total_filtered == 0 {
            subtle_well_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(if locale == Locale::EnUs {
                        "No coverage entries match the current tab or search query."
                    } else {
                        "当前筛选分组暂无匹配条目，可切换页签或清空搜索词。"
                    })
                    .size(FONT_BODY)
                    .color(p.text_secondary),
                );
            });
        } else {
            let total_pages = total_filtered.div_ceil(COVERAGE_PAGE_SIZE).max(1);
            if view.page >= total_pages {
                view.page = total_pages - 1;
            }
            let start = view.page * COVERAGE_PAGE_SIZE;
            let page_rows = &rows[start..(start + COVERAGE_PAGE_SIZE).min(total_filtered)];

            for (idx, row) in page_rows.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(SPACE_1);
                }
                egui::Frame::none()
                    .fill(if idx % 2 == 0 {
                        p.card_alt
                    } else {
                        p.table_even_bg
                    })
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .rounding(Rounding::same(RADIUS_MD))
                    .inner_margin(Margin::symmetric(SPACE_3, SPACE_2))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                            paint_service_brand_icon(ui, &row.target_id, 22.0, p);
                            if ui
                                .link(
                                    RichText::new(service_name(&row.target_id))
                                        .size(FONT_BODY)
                                        .strong()
                                        .color(p.text_primary),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::SelectTarget(row.target_id.clone()));
                            }
                            if let Some(st) = row.state {
                                render_state_badge(ui, st, theme, locale, false);
                            } else if row.is_unselected {
                                render_pill(
                                    ui,
                                    &translate(locale, "gui.coverage.tab.unselected", &[]),
                                    p.text_muted,
                                    p.card,
                                    p.border_subtle,
                                );
                            } else {
                                render_pill(
                                    ui,
                                    &translate(locale, "gui.coverage.tab.uncovered", &[]),
                                    p.warning_fg,
                                    p.warning_bg,
                                    p.warning_fg,
                                );
                            }
                            ui.label(
                                RichText::new(&row.reason_label)
                                    .size(FONT_META)
                                    .color(p.text_secondary),
                            );
                            if let Some((cnt, _)) = row.covered_requests {
                                ui.label(
                                    RichText::new(format!("({cnt})"))
                                        .monospace()
                                        .size(11.0)
                                        .color(p.text_muted),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(&row.source_label)
                                            .size(11.5)
                                            .color(p.text_muted),
                                    );
                                },
                            );
                        });
                    });
            }

            ui.add_space(SPACE_3);
            top_bar::render_pager(
                ui,
                p,
                &mut view.page,
                total_filtered,
                COVERAGE_PAGE_SIZE,
                locale,
            );
        }
    });

    // 保留简洁两栏汇总指标（无重叠、与原型一致）
    if tier != ViewportTier::Narrow && cov.covered.is_empty() && selected_uncovered_count > 0 {
        ui.add_space(SPACE_3);
        spaced_columns(ui, 2, SPACE_3, |col_ui, idx| {
            subtle_well_frame(p).show(col_ui, |ui| {
                ui.set_width(ui.available_width());
                if idx == 0 {
                    ui.label(
                        RichText::new(if locale == Locale::EnUs {
                            "0 transport attempts recorded in this run."
                        } else {
                            "本次未产生任何传输尝试（0 项已覆盖）。"
                        })
                        .size(FONT_META)
                        .color(p.text_secondary),
                    );
                } else {
                    ui.label(
                        RichText::new(if locale == Locale::EnUs {
                            "Review skip reasons above before authorizing an online run."
                        } else {
                            "请先在上方核对跳过原因，再决定是否授权联网检测。"
                        })
                        .size(FONT_META)
                        .color(p.text_secondary),
                    );
                }
            });
        });
    }
}
