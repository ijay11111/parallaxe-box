//! 总览诊断仪表盘摘要卡与底部上下文卡：只展示全量计数与 core 已有的观测；空状态不是零异常。
//!
//! 视觉与布局原则：
//! - 4 张独立等宽指标卡（参考 shadcn-admin 统计卡），卡片间距 = 16px >= 内边距 = 16px；
//! - 等宽数字字体（monospace）对齐数值，仅异常/冲突非零时以语义色强调；
//! - 底部双栏上下文卡等宽对齐，间距 16px，窄屏自动切单列堆叠。

use crate::{
    hero_globe::{paint_hero_sky_and_globe, HERO_COLORS},
    icons::{icon, icon_tile, IconKind},
    layout::ActiveTab,
    state::{AppState, RunView, ServiceFilterBucket},
    theme::{
        card_frame, render_animated_bar, render_pill, render_state_badge, spaced_columns,
        state_badge, Palette, ThemeMode, FONT_BODY, FONT_DISPLAY, FONT_META, FONT_TITLE, RADIUS_MD,
        SPACE_1, SPACE_2, SPACE_3, SPACE_4,
    },
    views::{
        service_matrix::{service_name, summary as row_summary},
        UiAction,
    },
};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Margin, Rect, RichText, Rounding, Sense, Stroke, Ui,
    UiBuilder,
};
use parallaxe_core::contracts::{AttemptFamily, ObservedFamily, State};
use parallaxe_core::i18n::{translate, Locale};

struct KpiSpec {
    title: String,
    value: Option<String>,
    hint: String,
    icon: IconKind,
    color: egui::Color32,
    ratio: Option<f32>,
}

pub fn metrics(ui: &mut Ui, p: Palette, run: Option<&RunView>, locale: Locale, max_columns: usize) {
    let measured = run.filter(|r| !r.result_order.is_empty());
    let counts = measured.map(RunView::state_counts);
    let covered = run.and_then(|r| r.coverage.as_ref());

    let anomaly_val = counts.map(|c| c.definite_anomalies().to_string());
    let conflict_val = measured.map(|r| r.total_conflict_targets().to_string());
    let unknown_val = measured.map(|r| r.total_unknown_targets().to_string());
    let coverage_val = covered.map(|c| format!("{} / {}", c.covered.len(), c.selected_count));
    let coverage_ratio = covered.map(|c| {
        if c.selected_count > 0 {
            (c.covered.len() as f32) / (c.selected_count as f32)
        } else {
            0.0
        }
    });

    let items = [
        KpiSpec {
            title: translate(locale, "gui.kpi.anomaly.title", &[]),
            value: anomaly_val,
            hint: translate(locale, "gui.kpi.anomaly.hint", &[]),
            icon: IconKind::Alert,
            color: p.danger_fg,
            ratio: None,
        },
        KpiSpec {
            title: translate(locale, "gui.kpi.conflict.title", &[]),
            value: conflict_val,
            hint: translate(locale, "gui.kpi.conflict.hint", &[]),
            icon: IconKind::Layers,
            color: p.warning_fg,
            ratio: None,
        },
        KpiSpec {
            title: translate(locale, "gui.kpi.unknown.title", &[]),
            value: unknown_val,
            hint: translate(locale, "gui.kpi.unknown.hint", &[]),
            icon: IconKind::Globe,
            color: p.info_fg,
            ratio: None,
        },
        KpiSpec {
            title: translate(locale, "gui.kpi.coverage.title", &[]),
            value: coverage_val,
            hint: translate(locale, "gui.kpi.coverage.hint", &[]),
            icon: IconKind::Coverage,
            color: p.accent,
            ratio: coverage_ratio,
        },
    ];

    let cols = if ui.available_width() < 680.0 { 2 } else { 4 }.min(max_columns.max(1));
    for (row_idx, chunk) in items.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(SPACE_4);
        }
        spaced_columns(ui, chunk.len(), SPACE_4, |col_ui, idx| {
            let item = &chunk[idx];
            card_frame(p).show(col_ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(84.0);
                ui.horizontal_wrapped(|ui| {
                    let ic_col = match item.value.as_deref() {
                        Some(v) if v != "0" && v != "0 / 0" => item.color,
                        _ => p.text_muted,
                    };
                    icon(ui, item.icon, 14.5, ic_col);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&item.title)
                                .size(FONT_META)
                                .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                });
                ui.add_space(SPACE_1);
                let display = item.value.as_deref().unwrap_or("—");
                let num_col = if display == "0" || display == "—" || display == "0 / 0" {
                    p.text_primary
                } else {
                    item.color
                };
                ui.label(
                    RichText::new(display)
                        .monospace()
                        .strong()
                        .size(FONT_DISPLAY)
                        .color(num_col),
                );
                ui.add_space(SPACE_1);
                if let Some(r) = item.ratio {
                    ui.add_space(4.0);
                    render_animated_bar(
                        ui,
                        ui.make_persistent_id("overview_kpi_cov_bar"),
                        r,
                        4.0,
                        p.accent,
                        p.border_subtle,
                    );
                    ui.add_space(4.0);
                } else {
                    ui.label(
                        RichText::new(&item.hint)
                            .size(FONT_META)
                            .color(p.text_muted),
                    );
                }
            });
        });
    }
}

pub fn context(
    ui: &mut Ui,
    p: Palette,
    run: Option<&RunView>,
    locale: Locale,
    actions: &mut Vec<UiAction>,
) {
    let draw_card = |ui: &mut Ui, i: usize, actions: &mut Vec<UiAction>| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(112.0);
            ui.horizontal(|ui| {
                let (ic, title, fg, bg) = if i == 0 {
                    (
                        IconKind::Coverage,
                        translate(locale, "gui.context.coverage.title", &[]),
                        p.accent,
                        p.accent_soft,
                    )
                } else {
                    let has_risk = run.is_some_and(|r| {
                        r.plans
                            .iter()
                            .any(|pl| !pl.affected_shared_paths.is_empty())
                    });
                    let title = translate(locale, "gui.context.shared.title", &[]);
                    if has_risk {
                        (IconKind::Layers, title, p.warning_fg, p.warning_bg)
                    } else {
                        (IconKind::Layers, title, p.accent, p.accent_soft)
                    }
                };
                icon_tile(ui, ic, 28.0, fg, bg);
                ui.add_space(SPACE_1);
                ui.label(RichText::new(title).strong().size(FONT_TITLE));
            });
            ui.add_space(SPACE_3);
            if i == 0 {
                if let Some(c) = run.and_then(|r| r.coverage.as_ref()) {
                    let cov_str = c.covered.len().to_string();
                    let uncov_str = c
                        .uncovered
                        .iter()
                        .filter(|e| e.selected)
                        .count()
                        .to_string();
                    ui.label(
                        RichText::new(translate(
                            locale,
                            "gui.context.coverage.summary",
                            &[&cov_str, &uncov_str],
                        ))
                        .size(FONT_BODY),
                    );
                } else {
                    ui.label(
                        RichText::new(translate(locale, "gui.context.coverage.empty", &[]))
                            .size(FONT_BODY)
                            .color(p.text_secondary),
                    );
                }
                ui.add_space(SPACE_2);
                if ui
                    .link(translate(locale, "gui.context.coverage.link", &[]))
                    .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Coverage));
                }
            } else {
                let risk = run.and_then(|r| {
                    r.plans
                        .iter()
                        .find(|pl| !pl.affected_shared_paths.is_empty())
                });
                if let Some(plan) = risk {
                    let sep = if locale == Locale::EnUs { ", " } else { "、" };
                    let services = plan
                        .affected_services
                        .iter()
                        .map(|s| service_name(s))
                        .collect::<Vec<_>>()
                        .join(sep);
                    ui.label(
                        RichText::new(translate(
                            locale,
                            "gui.context.shared.warning",
                            &[&services],
                        ))
                        .size(FONT_BODY)
                        .color(p.warning_fg),
                    );
                } else {
                    ui.label(
                        RichText::new(translate(locale, "gui.context.shared.empty", &[]))
                            .size(FONT_BODY)
                            .color(p.text_secondary),
                    );
                }
                ui.add_space(SPACE_2);
                if ui
                    .link(translate(locale, "gui.context.shared.link", &[]))
                    .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Guard));
                }
            }
        });
    };

    if ui.available_width() < 720.0 {
        for i in 0..2 {
            if i > 0 {
                ui.add_space(SPACE_4);
            }
            draw_card(ui, i, actions);
        }
    } else {
        spaced_columns(ui, 2, SPACE_4, |col_ui, i| {
            draw_card(col_ui, i, actions);
        });
    }
}

/// 概览首屏「服务观测」子页签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverviewServiceTab {
    #[default]
    Review,
    Fresh,
    All,
}

/// 英雄卡配置参数（连接 `app.rs` 状态与纯视觉渲染，不含判定逻辑）。
pub struct HeroBannerProps<'a> {
    pub run: Option<&'a RunView>,
    pub run_index: Option<usize>,
    pub scope_action: UiAction,
    pub show_start_cta: bool,
    pub pending: bool,
    pub animate: bool,
    pub authorized_badge: Option<String>,
}

/// beta3 返工 A：原型级英雄卡（深空渐变 + 3D 点阵地球与流光动画 + 大标题覆盖统计 + 卡内主 CTA + 覆盖明细入口）。
/// 背景图形严格声明仅为界面装饰示意，不代表真实出口位置或实测路由。
pub fn hero_banner(
    ui: &mut Ui,
    props: HeroBannerProps<'_>,
    locale: Locale,
    actions: &mut Vec<UiAction>,
) {
    let hc = HERO_COLORS;
    let card_w = ui.available_width().max(260.0);
    let compact = card_w < 640.0;
    let has_run = props.run.is_some();
    let card_h = if has_run {
        if compact {
            274.0
        } else {
            238.0
        }
    } else if compact {
        112.0
    } else {
        88.0
    };

    let (card_rect, _) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
    paint_hero_sky_and_globe(ui, card_rect, props.animate, 18.0);

    // 左侧文案与主行动区（桌面端占 ≤64% 宽，完整让出右侧发光 3D 地球；窄屏全宽）
    let pad_x = if compact { 16.0 } else { 26.0 };
    let pad_y = if has_run {
        if compact {
            14.0
        } else {
            16.0
        }
    } else {
        10.0
    };
    let copy_w = if compact {
        (card_rect.width() - pad_x * 2.0).max(180.0)
    } else {
        (card_rect.width() * 0.64 - pad_x).max(320.0)
    };
    let copy_rect = Rect::from_min_max(
        pos2(card_rect.left() + pad_x, card_rect.top() + pad_y),
        pos2(
            (card_rect.left() + pad_x + copy_w).min(card_rect.right() - pad_x),
            card_rect.bottom() - 12.0,
        ),
    );

    ui.allocate_new_ui(UiBuilder::new().max_rect(copy_rect), |ui| {
        ui.set_clip_rect(card_rect.shrink(1.0));
        if let Some(run) = props.run {
            let covered_n = run
                .coverage
                .as_ref()
                .map(|c| c.covered.len())
                .unwrap_or_else(|| run.ordered_results().len());
            let selected_n = run
                .coverage
                .as_ref()
                .map(|c| c.selected_count as usize)
                .unwrap_or_else(|| run.selected_ids.len().max(covered_n));
            let total_rows = run.ordered_results().len();
            let inherited_n = run.inherited_count();
            let fresh_n = total_rows.saturating_sub(inherited_n);
            let skipped_n = run.effective_skipped().len();

            // 第 1 行：状态标 + 轮次与请求摘要
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                let status_label = if run.running {
                    translate(locale, "gui.matrix.exec.running", &[])
                } else if run.is_fixture {
                    translate(locale, "gui.matrix.exec.fixture", &[])
                } else {
                    translate(locale, "gui.matrix.exec.done", &[])
                };
                icon(ui, IconKind::Overview, 14.0, hc.status_icon);
                ui.label(
                    RichText::new(status_label)
                        .size(13.0)
                        .strong()
                        .color(hc.status_fg),
                );
                let mode_tag = if run.is_fixture {
                    translate(locale, "gui.explain.source.fixture", &[])
                } else {
                    let num = props.run_index.unwrap_or(1);
                    let (reqs, _) = run.request_counts();
                    if locale == Locale::EnUs {
                        format!("Run #{num:02} · Live requests {reqs}")
                    } else {
                        format!("第 {num:02} 轮 · 真实请求 {reqs}")
                    }
                };
                ui.label(RichText::new("|").size(12.0).color(hc.divider));
                ui.label(RichText::new(mode_tag).size(12.0).color(hc.subtitle));
            });

            ui.add_space(if compact { 6.0 } else { 8.0 });

            // 第 2 行：大标题「已覆盖 N / M 项目标」
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
                let head_size = if compact { 20.0 } else { 24.0 };
                let num_size = if compact { 28.0 } else { 34.0 };
                let den_size = if compact { 23.0 } else { 28.0 };
                ui.label(
                    RichText::new(translate(locale, "gui.overview.hero.covered", &[]))
                        .size(head_size)
                        .strong()
                        .color(hc.title),
                );
                ui.label(
                    RichText::new(covered_n.to_string())
                        .monospace()
                        .strong()
                        .size(num_size)
                        .color(hc.title),
                );
                ui.label(RichText::new("/").size(head_size).color(hc.slash));
                ui.label(
                    RichText::new(selected_n.to_string())
                        .monospace()
                        .strong()
                        .size(den_size)
                        .color(hc.title),
                );
                ui.label(
                    RichText::new(translate(locale, "gui.overview.hero.targets_unit", &[]))
                        .size(head_size)
                        .strong()
                        .color(hc.title),
                );
            });

            ui.add_space(4.0);

            // 第 3 行：可点击来源/跳过胶囊（L7）
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                let fresh_lbl =
                    translate(locale, "gui.overview.hero.fresh", &[&fresh_n.to_string()]);
                if hero_note_button(ui, &fresh_lbl, hc.pill_fresh_fg).clicked() {
                    actions.push(UiAction::JumpToServiceBucket(ServiceFilterBucket::All));
                }
                if inherited_n > 0 {
                    ui.label(RichText::new("|").size(12.0).color(hc.divider));
                    let inh_lbl = translate(
                        locale,
                        "gui.overview.hero.inherited",
                        &[&inherited_n.to_string()],
                    );
                    if hero_note_button(ui, &inh_lbl, hc.pill_inherited_fg).clicked() {
                        actions.push(UiAction::JumpToServiceBucket(ServiceFilterBucket::All));
                    }
                }
                if skipped_n > 0 {
                    ui.label(RichText::new("|").size(12.0).color(hc.divider));
                    let skip_lbl = translate(
                        locale,
                        "gui.overview.hero.skipped",
                        &[&skipped_n.to_string()],
                    );
                    if hero_note_button(ui, &skip_lbl, hc.pill_skipped_fg).clicked() {
                        actions.push(UiAction::JumpToServiceBucket(
                            ServiceFilterBucket::IdleOrSkipped,
                        ));
                    }
                }
            });

            ui.add_space(if compact { 8.0 } else { 10.0 });

            // 第 4 行：主行动 CTA（「开始检测」+「自选目标」+「我的授权版」）
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                if props.show_start_cta {
                    let cta_label = if props.pending {
                        translate(locale, "gui.action.checking", &[])
                    } else {
                        translate(locale, "gui.action.start_check", &[])
                    };
                    if hero_primary_button(ui, &cta_label, !props.pending).clicked() {
                        actions.push(props.scope_action.clone());
                    }
                }
                if hero_glass_button(
                    ui,
                    &translate(locale, "gui.overview.hero.choose_targets", &[]),
                )
                .clicked()
                {
                    actions.push(UiAction::ToggleCatalogDrawer);
                }
                if let Some(auth_lbl) = &props.authorized_badge {
                    if hero_glass_button(ui, auth_lbl).clicked() {
                        actions.push(UiAction::OpenDefaultBundleModal);
                    }
                }
            });
        } else {
            // 空闲态英雄卡（保持紧凑，不重复主 CTA，让下方检测范围与分组列表首屏完整可见）
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                icon(ui, IconKind::Globe, 14.0, hc.status_icon);
                ui.label(
                    RichText::new(translate(locale, "gui.overview.hero.idle_title", &[]))
                        .size(if compact { 18.0 } else { 20.0 })
                        .strong()
                        .color(hc.title),
                );
                ui.label(RichText::new("|").size(12.0).color(hc.divider));
                ui.label(
                    RichText::new(translate(locale, "gui.overview.hero.live_zero", &[]))
                        .size(12.0)
                        .strong()
                        .color(hc.status_fg),
                );
            });
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    RichText::new(translate(locale, "gui.overview.hero.idle_desc", &[]))
                        .size(12.5)
                        .color(hc.subtitle),
                )
                .wrap(),
            );
        }

        // 底行装饰声明（红线：始终可见，禁止误解为真实路由或出口位置；正常流式排布避免与 CTA 重叠）
        ui.add_space(if has_run { 8.0 } else { 4.0 });
        ui.add(
            egui::Label::new(
                RichText::new(translate(locale, "gui.overview.hero.decorative_note", &[]))
                    .size(11.0)
                    .color(hc.disclaimer),
            )
            .wrap(),
        );
    });

    // 右下角磨砂浮窗按钮：「覆盖明细 ›」（与原型 `.coverage-float` 一致）
    if has_run && !compact {
        let cov_rect = Rect::from_min_max(
            pos2(card_rect.right() - 122.0, card_rect.bottom() - 46.0),
            pos2(card_rect.right() - 18.0, card_rect.bottom() - 14.0),
        );
        ui.allocate_new_ui(UiBuilder::new().max_rect(cov_rect), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let lbl = format!(
                    "{} →",
                    translate(locale, "gui.overview.hero.coverage_detail", &[])
                );
                if hero_glass_button(ui, &lbl).clicked() {
                    actions.push(UiAction::SwitchTab(ActiveTab::Coverage));
                }
            });
        });
    }
}

fn hero_note_button(ui: &mut Ui, label: &str, fg: Color32) -> egui::Response {
    let hc = HERO_COLORS;
    ui.add(
        egui::Button::new(RichText::new(label).size(12.5).strong().color(fg))
            .fill(hc.glass_bg)
            .stroke(Stroke::new(1.0_f32, hc.glass_border))
            .rounding(Rounding::same(99.0))
            .min_size(vec2(0.0, 24.0)),
    )
}

fn hero_primary_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let hc = HERO_COLORS;
    let fill = if enabled { hc.primary_bg } else { hc.glass_bg };
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(label)
                .size(14.0)
                .strong()
                .color(hc.primary_fg),
        )
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, hc.primary_border))
        .rounding(Rounding::same(10.0))
        .min_size(vec2(108.0, 36.0)),
    );
    if enabled && resp.hovered() {
        ui.painter().rect_stroke(
            resp.rect,
            Rounding::same(10.0),
            Stroke::new(1.5_f32, hc.primary_hover),
        );
    }
    resp
}

fn hero_glass_button(ui: &mut Ui, label: &str) -> egui::Response {
    let hc = HERO_COLORS;
    let resp = ui.add(
        egui::Button::new(RichText::new(label).size(13.0).strong().color(hc.glass_fg))
            .fill(hc.glass_bg)
            .stroke(Stroke::new(1.0_f32, hc.glass_border))
            .rounding(Rounding::same(10.0))
            .min_size(vec2(0.0, 34.0)),
    );
    if resp.hovered() {
        ui.painter()
            .rect_filled(resp.rect, Rounding::same(10.0), hc.glass_hover);
    }
    resp
}

/// 判定分布环图 + 双栈链路 + 最新运行卡片（与 `Parallaxe_Box_Desktop.html` 诊断总览对齐）。
pub fn verdict_donut_and_dual_stack(
    ui: &mut Ui,
    p: Palette,
    run: &RunView,
    state: &AppState,
    theme: ThemeMode,
    locale: Locale,
    actions: &mut Vec<UiAction>,
) {
    let draw_donut_card = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(translate(locale, "gui.overview.donut.title", &[]))
                        .size(FONT_TITLE)
                        .strong()
                        .color(p.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .link(translate(locale, "gui.context.coverage.link", &[]))
                        .clicked()
                    {
                        actions.push(UiAction::SwitchTab(ActiveTab::Coverage));
                    }
                });
            });
            ui.add_space(SPACE_3);

            let counts = run.state_counts();
            let uncovered_n = run.effective_skipped().len();
            // 穷举全部 9 态（颜色仅作辅助编码，右侧图例必配文字与数值）
            let mut slices: Vec<(Option<State>, String, usize, Color32)> = Vec::new();
            for st in State::ALL {
                let n = match st {
                    State::Ok => counts.ok,
                    State::Restricted => counts.restricted,
                    State::Blocked => counts.blocked,
                    State::ReachableOnly => counts.reachable_only,
                    State::LocalPathError => counts.local_path_error,
                    State::Conflict => counts.conflict,
                    State::Unknown => counts.unknown,
                    State::SignalStale => counts.signal_stale,
                    State::Unsupported => counts.unsupported,
                };
                if n > 0 {
                    let badge = state_badge(st, theme);
                    slices.push((Some(st), badge.label(locale), n, badge.fg));
                }
            }
            if uncovered_n > 0 {
                slices.push((
                    None,
                    translate(locale, "gui.overview.donut.uncovered", &[]),
                    uncovered_n,
                    p.text_muted,
                ));
            }
            let total: usize = slices.iter().map(|s| s.2).sum();

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(SPACE_4, SPACE_2);
                // 绘制平滑环形图
                let donut_size = 112.0_f32;
                let (rect, _) =
                    ui.allocate_exact_size(vec2(donut_size, donut_size), Sense::hover());
                let painter = ui.painter();
                let center = rect.center();
                let radius = donut_size * 0.39;
                let stroke_w = 13.0_f32;
                if total == 0 {
                    painter.circle_stroke(center, radius, Stroke::new(stroke_w, p.border_subtle));
                } else {
                    let mut angle = -std::f32::consts::FRAC_PI_2;
                    for &(_, _, n, color) in &slices {
                        let sweep = (n as f32 / total as f32) * std::f32::consts::TAU;
                        let steps = ((sweep / 0.08).ceil() as usize).clamp(3, 64);
                        let mut pts = Vec::with_capacity(steps + 1);
                        for k in 0..=steps {
                            let a = angle + sweep * (k as f32 / steps as f32);
                            pts.push(pos2(
                                center.x + radius * a.cos(),
                                center.y + radius * a.sin(),
                            ));
                        }
                        painter.add(egui::Shape::line(pts, Stroke::new(stroke_w, color)));
                        angle += sweep;
                    }
                }
                painter.text(
                    pos2(center.x, center.y - 7.0),
                    Align2::CENTER_CENTER,
                    total.to_string(),
                    FontId::monospace(18.0),
                    p.text_primary,
                );
                painter.text(
                    pos2(center.x, center.y + 11.0),
                    Align2::CENTER_CENTER,
                    translate(locale, "gui.overview.donut.total", &[]),
                    FontId::proportional(11.0),
                    p.text_muted,
                );

                // 图例（颜色 + 状态名称 + 精确计数，支持直接点击跳入服务矩阵对应状态筛选）
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = SPACE_1;
                    for (st_opt, label, n, color) in &slices {
                        let clicked = ui
                            .horizontal(|ui| {
                                let (dot, _) =
                                    ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 4.5, *color);
                                ui.link(
                                    RichText::new(format!("{label}  {n}"))
                                        .size(FONT_META)
                                        .color(p.text_primary),
                                )
                                .clicked()
                            })
                            .inner;
                        if clicked {
                            if let Some(st) = st_opt {
                                actions.push(UiAction::JumpToServiceState(*st));
                            } else {
                                actions.push(UiAction::JumpToServiceBucket(
                                    ServiceFilterBucket::IdleOrSkipped,
                                ));
                            }
                        }
                    }
                });
            });
        });
    };

    let draw_dual_and_recent_card = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(translate(locale, "gui.overview.dual.title", &[]))
                        .size(FONT_TITLE)
                        .strong()
                        .color(p.text_primary),
                );
                if run.has_inherited_results() {
                    render_pill(
                        ui,
                        &translate(locale, "gui.overview.dual.includes_history", &[]),
                        p.info_fg,
                        p.info_bg,
                        p.info_fg,
                    );
                }
            });
            ui.add_space(SPACE_2);

            let rows = run.ordered_results();
            let total = rows.len().max(1);
            let v4_n = rows
                .iter()
                .filter(|r| {
                    r.path.observed_family == Some(ObservedFamily::V4)
                        || r.transport
                            .attempts
                            .iter()
                            .any(|a| a.family == AttemptFamily::V4 && a.http_status.is_some())
                })
                .count();
            let v6_n = rows
                .iter()
                .filter(|r| {
                    r.path.observed_family == Some(ObservedFamily::V6)
                        || r.transport
                            .attempts
                            .iter()
                            .any(|a| a.family == AttemptFamily::V6)
                })
                .count();

            for (family, desc_key, count, bar_id) in [
                ("IPv4", "gui.overview.dual.responded", v4_n, "dual_v4_bar"),
                ("IPv6", "gui.overview.dual.recorded", v6_n, "dual_v6_bar"),
            ] {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(family)
                            .monospace()
                            .strong()
                            .size(FONT_META)
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new(translate(locale, desc_key, &[]))
                            .size(FONT_META)
                            .color(p.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{count} / {}", rows.len()))
                                .monospace()
                                .size(FONT_META)
                                .color(p.text_secondary),
                        );
                    });
                });
                ui.add_space(2.0);
                render_animated_bar(
                    ui,
                    ui.make_persistent_id(bar_id),
                    (count as f32) / (total as f32),
                    5.0,
                    p.accent,
                    p.border_subtle,
                );
                ui.add_space(SPACE_2);
            }

            if !state.run_order.is_empty() {
                ui.separator();
                ui.add_space(SPACE_2);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(translate(locale, "gui.overview.recent.title", &[]))
                            .size(FONT_META)
                            .strong()
                            .color(p.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .link(translate(locale, "gui.overview.recent.history_link", &[]))
                            .clicked()
                        {
                            actions.push(UiAction::SwitchTab(ActiveTab::Timeline));
                        }
                    });
                });
                ui.add_space(SPACE_1);
                for (rev_idx, rid) in state.run_order.iter().rev().take(3).enumerate() {
                    let ord = state.run_order.len() - rev_idx;
                    let is_active = state.active_run_id.as_deref() == Some(rid.as_str());
                    let lbl = translate(locale, "gui.timeline.run", &[&ord.to_string()]);
                    if ui.selectable_label(is_active, lbl).clicked() {
                        actions.push(UiAction::SelectRun(rid.clone()));
                    }
                }
            }
        });
    };

    if ui.available_width() < 760.0 {
        draw_donut_card(ui, actions);
        ui.add_space(SPACE_4);
        draw_dual_and_recent_card(ui, actions);
    } else {
        spaced_columns(ui, 2, SPACE_4, |col_ui, idx| {
            if idx == 0 {
                draw_donut_card(col_ui, actions);
            } else {
                draw_dual_and_recent_card(col_ui, actions);
            }
        });
    }
}

/// 概览「服务观测需复核清单」（三件套：状态 + 原因摘要 + 证据来源轮次，UNKNOWN/CONFLICT/SIGNAL_STALE 列表层直显）。
#[allow(clippy::too_many_arguments)]
pub fn service_observations_card(
    ui: &mut Ui,
    p: Palette,
    run: &RunView,
    state: &AppState,
    theme: ThemeMode,
    locale: Locale,
    active_tab: &mut OverviewServiceTab,
    actions: &mut Vec<UiAction>,
) {
    let all_rows = run.ordered_results();
    let review_rows: Vec<_> = all_rows
        .iter()
        .copied()
        .filter(|r| {
            matches!(
                r.state,
                State::Restricted
                    | State::Blocked
                    | State::LocalPathError
                    | State::Conflict
                    | State::Unknown
                    | State::SignalStale
            )
        })
        .collect();
    let fresh_rows: Vec<_> = all_rows
        .iter()
        .copied()
        .filter(|r| !run.is_inherited_result(&r.target))
        .collect();

    if *active_tab == OverviewServiceTab::Review && review_rows.is_empty() && !all_rows.is_empty() {
        *active_tab = OverviewServiceTab::All;
    }

    let shown = match *active_tab {
        OverviewServiceTab::Review => &review_rows,
        OverviewServiceTab::Fresh => &fresh_rows,
        OverviewServiceTab::All => &all_rows,
    };

    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(translate(locale, "gui.overview.services.title", &[]))
                    .size(FONT_TITLE)
                    .strong()
                    .color(p.text_primary),
            );
            ui.add_space(SPACE_2);
            for (tab, key, count) in [
                (
                    OverviewServiceTab::Review,
                    "gui.overview.services.tab_review",
                    review_rows.len(),
                ),
                (
                    OverviewServiceTab::Fresh,
                    "gui.overview.services.tab_fresh",
                    fresh_rows.len(),
                ),
                (
                    OverviewServiceTab::All,
                    "gui.overview.services.tab_all",
                    all_rows.len(),
                ),
            ] {
                let lbl = format!("{} ({count})", translate(locale, key, &[]));
                if ui.selectable_label(*active_tab == tab, lbl).clicked() {
                    *active_tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .link(translate(locale, "gui.overview.services.all_link", &[]))
                    .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Services));
                }
            });
        });
        ui.add_space(SPACE_2);

        for (idx, row) in shown.iter().take(6).enumerate() {
            if idx > 0 {
                ui.add_space(SPACE_1);
            }
            let src_tag = if run.is_inherited_result(&row.target) {
                let src_id = run.source_run_id_for(&row.target);
                let src_ord = state
                    .run_ordinal(src_id)
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| src_id.to_string());
                translate(locale, "gui.matrix.exec.inherited_tag", &[&src_ord])
            } else if run.imported && run.recorded_source_run_id(&row.target).is_none() {
                translate(locale, "report.source.unrecorded", &[])
            } else {
                translate(locale, "gui.overview.services.tab_fresh", &[])
            };

            let row_resp = egui::Frame::none()
                .fill(p.card_alt)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .rounding(Rounding::same(RADIUS_MD))
                .inner_margin(Margin::symmetric(SPACE_3, SPACE_2))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                        ui.label(
                            RichText::new(service_name(&row.target))
                                .size(FONT_BODY)
                                .strong()
                                .color(p.text_primary),
                        );
                        render_state_badge(ui, row.state, theme, locale, false);
                        ui.add(
                            egui::Label::new(
                                RichText::new(row_summary(row, locale))
                                    .size(FONT_META)
                                    .color(p.text_secondary),
                            )
                            .wrap(),
                        );
                        ui.label(RichText::new(src_tag).size(FONT_META).color(p.text_muted));
                    });
                })
                .response
                .interact(Sense::click());
            if row_resp.clicked() {
                actions.push(UiAction::SelectTarget(row.target.clone()));
            }
        }
    });
}
