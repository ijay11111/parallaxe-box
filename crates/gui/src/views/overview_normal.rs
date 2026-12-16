//! 总览诊断仪表盘摘要卡与底部上下文卡：只展示全量计数与 core 已有的观测；空状态不是零异常。
//!
//! 视觉与布局原则：
//! - 4 张独立等宽指标卡（参考 shadcn-admin 统计卡），卡片间距 = 16px >= 内边距 = 16px；
//! - 等宽数字字体（monospace）对齐数值，仅异常/冲突非零时以语义色强调；
//! - 底部双栏上下文卡等宽对齐，间距 16px，窄屏自动切单列堆叠。

use crate::{
    brand_icons::{
        donut_color_for_state, paint_interactive_donut, paint_service_brand_icon, DonutSlice,
    },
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
        service_matrix::{self, service_name, summary as row_summary},
        UiAction,
    },
};
use egui::{pos2, vec2, Color32, Margin, Rect, RichText, Rounding, Sense, Stroke, Ui, UiBuilder};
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

/// 概览首屏「服务观测」子页签（与原型 `servicesPanel` 对齐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverviewServiceTab {
    #[default]
    Review,
    Fresh,
    KeyServices,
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
            296.0
        } else {
            238.0
        }
    } else if compact {
        192.0
    } else {
        88.0
    };

    let (card_rect, _) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
    paint_hero_sky_and_globe(ui, card_rect, props.animate, 18.0);

    // 左侧文案与主行动区（桌面端占 ≤58% 宽，彻底避免与右侧完整 3D 球体及节点重叠；窄屏全宽并配深色渐变遮罩）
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
        (card_rect.width() * 0.58 - pad_x).max(320.0)
    };
    let copy_rect = Rect::from_min_max(
        pos2(card_rect.left() + pad_x, card_rect.top() + pad_y),
        pos2(
            (card_rect.left() + pad_x + copy_w).min(card_rect.right() - pad_x),
            card_rect.bottom() - 8.0,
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
            // 空闲态英雄卡（窄屏将文案收拢在左侧 68% 暗化护眼区，避免压上右侧亮蓝地球；桌面保持原紧凑高度）
            if compact {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    icon(ui, IconKind::Globe, 14.0, hc.status_icon);
                    ui.label(
                        RichText::new(translate(locale, "gui.overview.hero.idle_title", &[]))
                            .size(18.0)
                            .strong()
                            .color(hc.title),
                    );
                });
                ui.add_space(3.0);
                egui::Frame::none()
                    .fill(hc.disclaimer_bg)
                    .rounding(Rounding::same(99.0))
                    .inner_margin(Margin::symmetric(8.0, 2.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(translate(locale, "gui.overview.hero.live_zero", &[]))
                                .size(11.5)
                                .strong()
                                .color(hc.status_fg),
                        );
                    });
                ui.add_space(4.0);
                ui.allocate_ui_with_layout(
                    vec2((copy_w * 0.68).max(185.0), 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(translate(
                                    locale,
                                    "gui.overview.hero.idle_desc",
                                    &[],
                                ))
                                .size(12.5)
                                .color(hc.subtitle),
                            )
                            .wrap(),
                        );
                    },
                );
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                    icon(ui, IconKind::Globe, 14.0, hc.status_icon);
                    ui.label(
                        RichText::new(translate(locale, "gui.overview.hero.idle_title", &[]))
                            .size(20.0)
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
        }

        // 底行装饰声明（红线：始终可见，禁止误解为真实路由或出口位置；窄屏放入半透明深底条确保高对比度）
        ui.add_space(if has_run { 8.0 } else { 6.0 });
        if compact {
            egui::Frame::none()
                .fill(hc.disclaimer_bg)
                .rounding(Rounding::same(6.0))
                .inner_margin(Margin::symmetric(8.0, 4.0))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(translate(
                                locale,
                                "gui.overview.hero.decorative_note",
                                &[],
                            ))
                            .size(11.0)
                            .color(hc.disclaimer),
                        )
                        .wrap(),
                    );
                });
        } else {
            ui.add(
                egui::Label::new(
                    RichText::new(translate(locale, "gui.overview.hero.decorative_note", &[]))
                        .size(11.0)
                        .color(hc.disclaimer),
                )
                .wrap(),
            );
        }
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

/// 首页「检测配置」卡（L6）与主双栏所需只读上下文。
pub struct OverviewSettingsSummary {
    pub default_scope: String,
    pub routing: String,
    pub distribution_active: bool,
    pub batch_size: usize,
    pub interval_ms: u64,
}

/// beta3 返工 B：与原型 `Parallaxe_Box_Desktop.html` 对齐的总览双栏核心面板（首屏可见）：
/// - 左侧 ~62%：服务观测列表（矢量品牌图标 + 9 态徽章 + 资格说明入口 + 观测摘要 + 来源 + 箭头）+ 优先关注条；
/// - 右侧 ~38%：交互式判定分布环图（悬停高亮/降暗 + 图例计数与百分比 + L7 可点击 KPI 胶囊）+ 双栈 IPv4/IPv6 进度条卡。
#[allow(clippy::too_many_arguments)]
pub fn dashboard_grid(
    ui: &mut Ui,
    p: Palette,
    run: &RunView,
    state: &AppState,
    theme: ThemeMode,
    locale: Locale,
    active_tab: &mut OverviewServiceTab,
    animate: bool,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    if avail_w >= 860.0 {
        let gap = SPACE_4;
        let left_w = ((avail_w - gap) * 0.615).floor().max(400.0);
        let right_w = (avail_w - gap - left_w).max(280.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(
                vec2(left_w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(left_w);
                    service_observations_card(
                        ui, p, run, state, theme, locale, active_tab, actions,
                    );
                    ui.add_space(SPACE_3);
                    service_matrix::finding(ui, run, theme, locale, show_tech, actions);
                },
            );
            ui.allocate_ui_with_layout(
                vec2(right_w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    verdict_donut_card(ui, p, run, theme, locale, animate, actions);
                    ui.add_space(SPACE_4);
                    dual_stack_paths_card(ui, p, run, locale, actions);
                },
            );
        });
    } else {
        verdict_donut_card(ui, p, run, theme, locale, animate, actions);
        ui.add_space(SPACE_3);
        dual_stack_paths_card(ui, p, run, locale, actions);
        ui.add_space(SPACE_3);
        service_observations_card(ui, p, run, state, theme, locale, active_tab, actions);
        ui.add_space(SPACE_3);
        service_matrix::finding(ui, run, theme, locale, show_tech, actions);
    }
}

/// beta3 L6：首页底部双卡（左：最新运行 3 条可点击切换；右：检测配置摘要 + 高级网络入口）。
pub fn lower_cards(
    ui: &mut Ui,
    p: Palette,
    state: &AppState,
    settings: &OverviewSettingsSummary,
    locale: Locale,
    actions: &mut Vec<UiAction>,
) {
    let draw_recent = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(152.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(translate(locale, "gui.overview.recent.title", &[]))
                        .size(FONT_TITLE)
                        .strong()
                        .color(p.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .link(format!(
                            "{} →",
                            translate(locale, "gui.overview.recent.history_link", &[])
                        ))
                        .clicked()
                    {
                        actions.push(UiAction::SwitchTab(ActiveTab::Timeline));
                    }
                });
            });
            ui.add_space(SPACE_2);

            if state.run_order.is_empty() {
                ui.label(RichText::new("—").size(FONT_META).color(p.text_muted));
            } else {
                for (rev_idx, rid) in state.run_order.iter().rev().take(3).enumerate() {
                    if rev_idx > 0 {
                        ui.separator();
                    }
                    let ord = state.run_order.len() - rev_idx;
                    let is_active = state.active_run_id.as_deref() == Some(rid.as_str());
                    let r_ref = state.runs.get(rid);
                    let mode_txt = r_ref.map_or("", |rv| {
                        if rv.is_fixture {
                            if locale == Locale::EnUs {
                                "Offline fixture"
                            } else {
                                "离线示例"
                            }
                        } else if rv.imported {
                            if locale == Locale::EnUs {
                                "Imported report"
                            } else {
                                "导入报告"
                            }
                        } else if locale == Locale::EnUs {
                            "Local check"
                        } else {
                            "本机检测"
                        }
                    });
                    let cov_txt = r_ref.map_or_else(String::new, |rv| {
                        let c = rv
                            .coverage
                            .as_ref()
                            .map(|cv| cv.covered.len())
                            .unwrap_or(rv.result_order.len());
                        let s = rv
                            .coverage
                            .as_ref()
                            .map(|cv| cv.selected_count as usize)
                            .unwrap_or(rv.selected_ids.len().max(c));
                        format!("{c} / {s}")
                    });

                    let row_resp = egui::Frame::none()
                        .fill(if is_active {
                            p.accent_soft
                        } else {
                            Color32::TRANSPARENT
                        })
                        .rounding(Rounding::same(RADIUS_MD))
                        .inner_margin(Margin::symmetric(SPACE_2, SPACE_2))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("#{ord:02}"))
                                        .monospace()
                                        .strong()
                                        .size(FONT_META)
                                        .color(p.accent),
                                );
                                ui.label(
                                    RichText::new(mode_txt)
                                        .size(FONT_BODY)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new("→").size(FONT_META).color(p.text_muted),
                                        );
                                        ui.label(
                                            RichText::new(cov_txt)
                                                .monospace()
                                                .size(FONT_META)
                                                .color(p.text_secondary),
                                        );
                                    },
                                );
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if row_resp.clicked() {
                        actions.push(UiAction::SelectRun(rid.clone()));
                    }
                }
            }
        });
    };

    let draw_settings = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(152.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(translate(locale, "gui.overview.settings.title", &[]))
                        .size(FONT_TITLE)
                        .strong()
                        .color(p.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .link(format!(
                            "{} →",
                            translate(locale, "gui.overview.settings.advanced_link", &[])
                        ))
                        .clicked()
                    {
                        actions.push(UiAction::SwitchTab(ActiveTab::Settings));
                    }
                });
            });
            ui.add_space(SPACE_2);

            let dist_txt = if settings.distribution_active {
                translate(locale, "gui.overview.settings.dist_release", &[])
            } else {
                translate(locale, "gui.overview.settings.dist_source", &[])
            };
            let pace_txt = format!("{} / {} ms", settings.batch_size, settings.interval_ms);
            for (idx, (k_key, val)) in [
                (
                    "gui.overview.settings.default_scope",
                    settings.default_scope.as_str(),
                ),
                ("gui.overview.settings.routing", settings.routing.as_str()),
                ("gui.overview.settings.distribution", dist_txt.as_str()),
                ("gui.overview.settings.batch_gap", pace_txt.as_str()),
            ]
            .into_iter()
            .enumerate()
            {
                if idx > 0 {
                    ui.add_space(SPACE_1);
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(translate(locale, k_key, &[]))
                            .size(FONT_META)
                            .color(p.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(val)
                                .size(FONT_META)
                                .strong()
                                .color(p.text_primary),
                        );
                    });
                });
            }
        });
    };

    if ui.available_width() < 740.0 {
        draw_recent(ui, actions);
        ui.add_space(SPACE_4);
        draw_settings(ui, actions);
    } else {
        spaced_columns(ui, 2, SPACE_4, |col_ui, idx| {
            if idx == 0 {
                draw_recent(col_ui, actions);
            } else {
                draw_settings(col_ui, actions);
            }
        });
    }
}

/// 独立「判定分布」环图卡片（含悬停高亮/降暗、图例计数+百分比、以及 L7 可点击 KPI 胶囊）。
pub fn verdict_donut_card(
    ui: &mut Ui,
    p: Palette,
    run: &RunView,
    theme: ThemeMode,
    locale: Locale,
    animate: bool,
    actions: &mut Vec<UiAction>,
) {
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
                    .link(format!(
                        "{} →",
                        translate(locale, "gui.overview.hero.coverage_detail", &[])
                    ))
                    .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Coverage));
                }
            });
        });
        ui.add_space(SPACE_3);

        let counts = run.state_counts();
        let uncovered_n = run.effective_skipped().len();
        // 穷举全部 9 态（颜色仅作辅助编码，右侧图例必配文字、数值与百分比）
        let mut slices: Vec<DonutSlice> = Vec::new();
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
                slices.push(DonutSlice {
                    state: Some(st),
                    label: badge.label(locale),
                    count: n,
                    color: donut_color_for_state(Some(st), theme),
                });
            }
        }
        if uncovered_n > 0 {
            slices.push(DonutSlice {
                state: None,
                label: translate(locale, "gui.overview.donut.uncovered", &[]),
                count: uncovered_n,
                color: donut_color_for_state(None, theme),
            });
        }
        let total: usize = slices.iter().map(|s| s.count).sum();

        // 悬停联动状态（存于 egui temp memory：悬停环片或图例时双向联动降暗其余分片）
        let hover_mem_id = ui.make_persistent_id("overview_donut_hover");
        let prev_hover: Option<usize> = ui.ctx().data(|d| d.get_temp(hover_mem_id)).flatten();
        let mut next_hover: Option<usize> = None;

        let donut_diam = if ui.available_width() >= 330.0 {
            138.0_f32
        } else {
            116.0_f32
        };

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_3;
            let (ring_hover, ring_click) = paint_interactive_donut(
                ui,
                ui.make_persistent_id(("overview_donut_sweep", run.run_id.as_str())),
                donut_diam,
                total,
                &translate(locale, "gui.overview.donut.total", &[]),
                &slices,
                prev_hover,
                animate,
                p,
            );
            if ring_hover.is_some() {
                next_hover = ring_hover;
            }
            if let Some(idx) = ring_click {
                if let Some(sl) = slices.get(idx) {
                    push_donut_filter(sl.state, actions);
                }
            }

            // 右侧交互式图例（颜色点 + 状态名称 + 数值 + 百分比）
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for (idx, sl) in slices.iter().enumerate() {
                    let pct = if total > 0 {
                        ((sl.count as f32 * 100.0) / total as f32).round() as usize
                    } else {
                        0
                    };
                    let is_hi = prev_hover == Some(idx);
                    let row_resp = egui::Frame::none()
                        .fill(if is_hi {
                            p.surface_hover
                        } else {
                            Color32::TRANSPARENT
                        })
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::symmetric(6.0, 3.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width().max(110.0));
                            ui.horizontal(|ui| {
                                let (dot, _) =
                                    ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
                                ui.painter().rect_filled(dot, Rounding::same(3.0), sl.color);
                                ui.label(
                                    RichText::new(&sl.label).size(12.5).color(p.text_secondary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{pct}%"))
                                                .monospace()
                                                .size(11.0)
                                                .color(p.text_muted),
                                        );
                                        ui.label(
                                            RichText::new(sl.count.to_string())
                                                .monospace()
                                                .strong()
                                                .size(12.5)
                                                .color(p.text_primary),
                                        );
                                    },
                                );
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if row_resp.hovered() {
                        next_hover = Some(idx);
                    }
                    if row_resp.clicked() {
                        push_donut_filter(sl.state, actions);
                    }
                }
            });
        });

        ui.ctx()
            .data_mut(|d| d.insert_temp(hover_mem_id, next_hover));

        // 紧凑 2×2 可点击 KPI 胶囊（L7：全部可点跳转筛选，同时保持「明确异常」首屏醒目可见）
        ui.add_space(SPACE_3);
        ui.separator();
        ui.add_space(SPACE_2);
        let anomaly_n = counts.definite_anomalies();
        let conflict_n = run.total_conflict_targets();
        let unknown_n = run.total_unknown_targets();
        let covered_val = run
            .coverage
            .as_ref()
            .map(|c| format!("{} / {}", c.covered.len(), c.selected_count))
            .unwrap_or_else(|| format!("{} / {}", run.result_order.len(), run.selected_ids.len()));

        let kpi_items = [
            (
                translate(locale, "gui.kpi.anomaly.title", &[]),
                anomaly_n.to_string(),
                if anomaly_n > 0 {
                    p.danger_fg
                } else {
                    p.text_primary
                },
                Some(ServiceFilterBucket::Attention),
            ),
            (
                translate(locale, "gui.kpi.conflict.title", &[]),
                conflict_n.to_string(),
                if conflict_n > 0 {
                    p.warning_fg
                } else {
                    p.text_primary
                },
                None,
            ),
            (
                translate(locale, "gui.kpi.unknown.title", &[]),
                unknown_n.to_string(),
                if unknown_n > 0 {
                    p.info_fg
                } else {
                    p.text_primary
                },
                None,
            ),
            (
                translate(locale, "gui.kpi.coverage.title", &[]),
                covered_val,
                p.accent,
                Some(ServiceFilterBucket::All),
            ),
        ];

        for (r_idx, chunk) in kpi_items.chunks(2).enumerate() {
            if r_idx > 0 {
                ui.add_space(SPACE_2);
            }
            spaced_columns(ui, 2, SPACE_2, |col_ui, idx| {
                let (title, val, num_col, bucket) = &chunk[idx];
                let chip = egui::Frame::none()
                    .fill(p.card_alt)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .rounding(Rounding::same(RADIUS_MD))
                    .inner_margin(Margin::symmetric(SPACE_2, 6.0))
                    .show(col_ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(title).size(11.5).color(p.text_secondary));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(val)
                                            .monospace()
                                            .strong()
                                            .size(14.0)
                                            .color(*num_col),
                                    );
                                },
                            );
                        });
                    })
                    .response
                    .interact(Sense::click());
                if chip.clicked() {
                    if let Some(b) = bucket {
                        actions.push(UiAction::JumpToServiceBucket(*b));
                    } else if r_idx == 0 && idx == 1 {
                        actions.push(UiAction::JumpToServiceState(State::Conflict));
                    } else if r_idx == 1 && idx == 0 {
                        actions.push(UiAction::JumpToServiceState(State::Unknown));
                    }
                }
            });
        }
    });
}

fn push_donut_filter(state: Option<State>, actions: &mut Vec<UiAction>) {
    if let Some(st) = state {
        actions.push(UiAction::JumpToServiceState(st));
    } else {
        actions.push(UiAction::JumpToServiceBucket(
            ServiceFilterBucket::IdleOrSkipped,
        ));
    }
}

/// 独立「双栈链路」卡片（IPv4 蓝色进度条 + IPv6 紫色进度条 + 链路体检跳转）。
pub fn dual_stack_paths_card(
    ui: &mut Ui,
    p: Palette,
    run: &RunView,
    locale: Locale,
    actions: &mut Vec<UiAction>,
) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(translate(locale, "gui.overview.dual.title", &[]))
                    .size(FONT_TITLE)
                    .strong()
                    .color(p.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .link(format!(
                        "{} →",
                        translate(locale, "gui.overview.dual.diag_link", &[])
                    ))
                    .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Links));
                }
            });
        });
        ui.add_space(SPACE_2);

        if run.has_inherited_results() {
            render_pill(
                ui,
                &translate(locale, "gui.overview.dual.includes_history", &[]),
                p.info_fg,
                p.info_bg,
                p.info_fg,
            );
            ui.add_space(SPACE_2);
        }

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

        for (family, desc_key, count, bar_id, bar_col) in [
            (
                "IPv4",
                "gui.overview.dual.responded",
                v4_n,
                "dual_v4_bar",
                p.accent,
            ),
            (
                "IPv6",
                "gui.overview.dual.recorded",
                v6_n,
                "dual_v6_bar",
                p.nav_purple,
            ),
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
                            .strong()
                            .size(FONT_META)
                            .color(p.text_secondary),
                    );
                });
            });
            ui.add_space(4.0);
            render_animated_bar(
                ui,
                ui.make_persistent_id(bar_id),
                (count as f32) / (total as f32),
                7.0,
                bar_col,
                p.border_subtle,
            );
            ui.add_space(SPACE_3);
        }
    });
}

/// 兼容旧入口：保留双卡并排包装（如外部单测直接调用）。
pub fn verdict_donut_and_dual_stack(
    ui: &mut Ui,
    p: Palette,
    run: &RunView,
    _state: &AppState,
    theme: ThemeMode,
    locale: Locale,
    actions: &mut Vec<UiAction>,
) {
    if ui.available_width() < 760.0 {
        verdict_donut_card(ui, p, run, theme, locale, true, actions);
        ui.add_space(SPACE_4);
        dual_stack_paths_card(ui, p, run, locale, actions);
    } else {
        spaced_columns(ui, 2, SPACE_4, |col_ui, idx| {
            if idx == 0 {
                verdict_donut_card(col_ui, p, run, theme, locale, true, actions);
            } else {
                dual_stack_paths_card(col_ui, p, run, locale, actions);
            }
        });
    }
}

const KEY_SERVICE_IDS: &[&str] = &[
    "google.gemini",
    "google.one",
    "google.youtube",
    "google.home",
    "google.drive",
    "google.play",
    "google.books",
];

/// 概览「服务观测」卡片（与原型 `servicesPanel` 对齐：品牌矢量图标 + 9 态徽章 + 资格说明入口 + 摘要 + 来源 + 箭头）。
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
    let key_rows: Vec<_> = KEY_SERVICE_IDS
        .iter()
        .filter_map(|id| all_rows.iter().copied().find(|r| r.target == *id))
        .collect();

    if (*active_tab == OverviewServiceTab::Review && review_rows.is_empty() && !all_rows.is_empty())
        || (*active_tab == OverviewServiceTab::KeyServices && key_rows.is_empty())
    {
        *active_tab = OverviewServiceTab::All;
    }

    let shown = match *active_tab {
        OverviewServiceTab::Review => &review_rows,
        OverviewServiceTab::Fresh => &fresh_rows,
        OverviewServiceTab::KeyServices => &key_rows,
        OverviewServiceTab::All => &all_rows,
    };

    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // 顶部标题与「服务矩阵 →」
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(translate(locale, "gui.overview.services.title", &[]))
                    .size(FONT_TITLE)
                    .strong()
                    .color(p.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .link(format!(
                        "{} →",
                        translate(locale, "gui.overview.services.all_link", &[])
                    ))
                    .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Services));
                }
            });
        });

        ui.add_space(SPACE_2);

        // 原型风格下划线子页签栏
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_3, SPACE_1);
            let mut tabs = vec![
                (
                    OverviewServiceTab::Review,
                    "gui.overview.services.tab_review",
                    Some(review_rows.len()),
                ),
                (
                    OverviewServiceTab::Fresh,
                    "gui.overview.services.tab_fresh",
                    Some(fresh_rows.len()),
                ),
            ];
            if !key_rows.is_empty() {
                tabs.push((
                    OverviewServiceTab::KeyServices,
                    "gui.overview.services.tab_key",
                    None,
                ));
            }
            tabs.push((
                OverviewServiceTab::All,
                "gui.overview.services.tab_all",
                Some(all_rows.len()),
            ));

            for (tab, key, count_opt) in tabs {
                let selected = *active_tab == tab;
                let text = match count_opt {
                    Some(c) => format!("{}  {c}", translate(locale, key, &[])),
                    None => translate(locale, key, &[]),
                };
                let resp = ui.add(
                    egui::Button::new(RichText::new(text).size(13.0).strong().color(if selected {
                        p.accent
                    } else {
                        p.text_muted
                    }))
                    .fill(if selected {
                        p.accent_soft
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(6.0)),
                );
                if selected {
                    let r = resp.rect;
                    ui.painter().line_segment(
                        [
                            pos2(r.left() + 4.0, r.bottom()),
                            pos2(r.right() - 4.0, r.bottom()),
                        ],
                        Stroke::new(2.0_f32, p.accent),
                    );
                }
                if resp.clicked() {
                    *active_tab = tab;
                }
            }
        });

        ui.add_space(SPACE_2);

        // 表头分隔带（与原型 `.svc-caption` 一致）
        egui::Frame::none()
            .fill(p.table_head_bg)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .rounding(Rounding::same(6.0))
            .inner_margin(Margin::symmetric(SPACE_3, 6.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if locale == Locale::EnUs {
                            "Service  ·  Verdict  ·  Observation"
                        } else {
                            "服务  ·  判定  ·  观测摘要"
                        })
                        .size(11.5)
                        .color(p.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(if locale == Locale::EnUs {
                                "Source"
                            } else {
                                "来源"
                            })
                            .size(11.5)
                            .color(p.text_muted),
                        );
                    });
                });
            });

        ui.add_space(SPACE_1);

        let limit = 7usize;
        for (idx, row) in shown.iter().take(limit).enumerate() {
            if idx > 0 {
                ui.add_space(SPACE_1);
            }
            let inherited = run.is_inherited_result(&row.target);
            let src_tag = if inherited {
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

            let row_id = ui.make_persistent_id(("svc_obs_row", &row.target));
            let was_hovered: bool = ui.ctx().data(|d| d.get_temp(row_id)).unwrap_or(false);
            let mut elig_clicked = false;

            let frame_resp = egui::Frame::none()
                .fill(if was_hovered {
                    p.surface_hover
                } else {
                    p.card_alt
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if was_hovered {
                        p.border_hover.gamma_multiply(0.6)
                    } else {
                        p.border_subtle
                    },
                ))
                .rounding(Rounding::same(RADIUS_MD))
                .inner_margin(Margin::symmetric(SPACE_3, SPACE_2))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = SPACE_2;
                        // 矢量品牌图标
                        paint_service_brand_icon(ui, &row.target, 28.0, p);

                        // 名称 + 地区码 + 状态 + 摘要 + 资格说明
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(SPACE_2, 2.0);
                                ui.label(
                                    RichText::new(service_name(&row.target))
                                        .size(FONT_BODY)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                if let Some(cc) = &row.service_observed.observed_country {
                                    render_pill(ui, cc, p.info_fg, p.info_bg, p.info_fg);
                                }
                                render_state_badge(ui, row.state, theme, locale, false);
                                if !row.eligibility_notes.is_empty() {
                                    let elig_lbl = if locale == Locale::EnUs {
                                        format!("Eligibility ({})", row.eligibility_notes.len())
                                    } else {
                                        format!("资格说明 ({})", row.eligibility_notes.len())
                                    };
                                    if render_pill(ui, &elig_lbl, p.accent, p.accent_soft, p.accent)
                                        .clicked()
                                    {
                                        elig_clicked = true;
                                    }
                                }
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(row_summary(row, locale))
                                        .size(FONT_META)
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                        });

                        // 右侧来源标签 + 箭头
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new("→").size(FONT_META).color(if was_hovered {
                                p.accent
                            } else {
                                p.text_muted
                            }));
                            ui.label(RichText::new(src_tag).size(11.5).color(if inherited {
                                p.text_muted
                            } else {
                                p.accent
                            }));
                        });
                    });
                })
                .response
                .interact(Sense::click());

            ui.ctx()
                .data_mut(|d| d.insert_temp(row_id, frame_resp.hovered()));
            if frame_resp.clicked() || elig_clicked {
                actions.push(UiAction::SelectTarget(row.target.clone()));
            }
        }

        if shown.len() > limit {
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                let more_lbl = format!(
                    "{} →",
                    translate(
                        locale,
                        "gui.overview.services.see_all",
                        &[&shown.len().to_string()]
                    )
                );
                if ui.link(more_lbl).clicked() {
                    let bucket = match *active_tab {
                        OverviewServiceTab::Review => ServiceFilterBucket::Attention,
                        _ => ServiceFilterBucket::All,
                    };
                    actions.push(UiAction::JumpToServiceBucket(bucket));
                }
            });
        }
    });
}
