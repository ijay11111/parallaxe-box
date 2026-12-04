//! beta2 A5 + F1：统一运行前预检与大范围预算确认弹窗（纯本地快照，零网络）。
//!
//! 职责：
//! - 展示 `RunManifest` 快照：本次选中 / 获准联网 / 将跳过（含原因）；
//! - 分别展示「权限范围」与「实际生效预算」（新建连接上限 vs 安全门槛 30、并发/间隔/批量）；
//! - 获准项超 30 时提供独立预算确认复选框，确认后锁定同一份选集并设置 `confirm_budget = true`；
//! - 零准入时给出明确说明与「离线演示」「返回调整」入口；
//! - 适配桌面宽屏与 390px 窄屏，Esc 关闭，零硬编码语义色。

use egui::{vec2, Align, Layout, Margin, RichText, Rounding, ScrollArea, Stroke};
use parallaxe_core::contracts::reason;
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::manifest::RunManifest;
use parallaxe_core::runtime::{CheckOptions, SAFE_NEW_CONNECTION_BUDGET};
use parallaxe_core::targets::Registry;

use crate::commands::OfflineScenario;
use crate::icons::{icon, IconKind};
use crate::theme::{
    btn_filled, btn_outlined, btn_tonal, render_admonition, render_modal_scrim, render_pill,
    spaced_columns, subtle_well_frame, Palette, FONT_BODY, FONT_META, FONT_TITLE, RADIUS_LG,
    SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5,
};
use crate::views::{service_matrix::service_name, UiAction};

/// 预检与预算确认弹窗状态（与底层 `RunManifest` 绑定同一份快照）。
#[derive(Debug, Clone)]
pub struct PreflightModalState {
    pub open: bool,
    pub scope_title: String,
    pub options: CheckOptions,
    pub manifest: RunManifest,
    pub requires_budget_confirm: bool,
    pub budget_confirmed_checkbox: bool,
    /// 若本次预检来自结果页局部重测，记录来源 run_id 供启动后继承未重测结果。
    pub reprobe_from: Option<String>,
}

fn plain_skip_reason(code: &str, locale: Locale) -> String {
    if locale == Locale::EnUs {
        match code {
            reason::NO_ADMISSION | reason::ALLOW_ONLINE_FALSE => {
                "Not admitted for online probing".to_string()
            }
            reason::SAFE_DEFAULT_FALSE => "Opt-in only (not run by default)".to_string(),
            reason::UNSUPPORTED_CAPABILITY => "Path/interface not verifiable".to_string(),
            reason::AGENT_OFFLINE_ONLY => "Offline-only mode".to_string(),
            reason::ADMISSION_GRANT_EXPIRED => "Session grant expired".to_string(),
            other => other.to_string(),
        }
    } else {
        match code {
            reason::NO_ADMISSION | reason::ALLOW_ONLINE_FALSE => "未获联网许可".to_string(),
            reason::SAFE_DEFAULT_FALSE => "默认不自动检测".to_string(),
            reason::UNSUPPORTED_CAPABILITY => "路径或网卡绑定不可验证".to_string(),
            reason::AGENT_OFFLINE_ONLY => "当前为离线模式".to_string(),
            reason::ADMISSION_GRANT_EXPIRED => "联网许可已过期".to_string(),
            other => other.to_string(),
        }
    }
}

/// 渲染统一预检 / 预算确认弹窗。
pub fn render(
    ctx: &egui::Context,
    registry: &Registry,
    modal: &mut Option<PreflightModalState>,
    locale: Locale,
    p: Palette,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    let Some(state) = modal.as_mut() else {
        return;
    };
    if !state.open {
        *modal = None;
        return;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        actions.push(UiAction::ClosePreflightModal);
        return;
    }

    render_modal_scrim(ctx, "preflight_budget_modal_scrim", p);

    let screen = ctx.screen_rect();
    let safe = crate::layout::SafeAreaInsets::for_platform();
    let narrow = screen.width() < 520.0;
    let h_margin = if narrow { 12.0 } else { 24.0 };
    let inner_margin = if narrow { SPACE_3 } else { SPACE_5 };
    let modal_inner_w =
        (screen.width() - h_margin * 2.0 - inner_margin * 2.0 - 4.0).clamp(240.0, 580.0);
    let safe_top = safe.top + 12.0;
    let safe_bottom = safe.bottom + 12.0;
    let offset_y = (safe_top - safe_bottom) * 0.5;
    let max_win_h =
        (screen.height() - safe_top - safe_bottom - inner_margin * 2.0 - 4.0).max(180.0);
    let max_body_h = (max_win_h - 116.0).max(110.0);

    let mut close_requested = false;
    let mut confirm_requested = false;
    let mut demo_requested = false;

    let selected_n = state.manifest.selected_ids.len();
    let admitted_n = state.manifest.admitted_ids.len();
    let skipped_n = state.manifest.skipped.len();
    let host_n = state.manifest.prepared_hosts.len();
    let over_budget = state.requires_budget_confirm;
    let border_col = if over_budget { p.warning_fg } else { p.border };

    egui::Area::new(egui::Id::new("preflight_budget_modal"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, offset_y])
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::window(&ctx.style())
                .fill(p.card)
                .stroke(Stroke::new(
                    if over_budget { 1.5_f32 } else { 1.0_f32 },
                    border_col,
                ))
                .rounding(Rounding::same(RADIUS_LG))
                .inner_margin(Margin::same(inner_margin))
                .show(ui, |ui| {
                    ui.set_width(modal_inner_w);
                    ui.set_max_width(modal_inner_w);

                    // 标题栏
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2((modal_inner_w - 36.0).max(160.0), 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = SPACE_2;
                                    icon(
                                        ui,
                                        if over_budget {
                                            IconKind::Alert
                                        } else {
                                            IconKind::Guard
                                        },
                                        18.0,
                                        if over_budget { p.warning_fg } else { p.accent },
                                    );
                                    let title_key = if over_budget {
                                        "gui.preflight.title_budget"
                                    } else {
                                        "gui.preflight.title"
                                    };
                                    ui.label(
                                        RichText::new(translate(locale, title_key, &[]))
                                            .size(if narrow { FONT_BODY } else { FONT_TITLE })
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                });
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("×").size(16.0).color(p.text_secondary),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                close_requested = true;
                            }
                        });
                    });

                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new(translate(
                            locale,
                            "gui.preflight.subtitle",
                            &[&state.scope_title],
                        ))
                        .size(FONT_META)
                        .color(p.text_secondary),
                    );
                    ui.add_space(SPACE_2);
                    ui.separator();
                    ui.add_space(SPACE_3);

                    ScrollArea::vertical()
                        .id_salt("preflight_budget_modal_scroll")
                        .max_height(max_body_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(modal_inner_w);
                            ui.set_max_width(modal_inner_w);

                            // 区块 1：范围与权限摘要（3 个对齐计数卡）
                            ui.label(
                                RichText::new(translate(
                                    locale,
                                    "gui.preflight.section_scope",
                                    &[],
                                ))
                                .size(FONT_BODY)
                                .strong()
                                .color(p.text_primary),
                            );
                            ui.add_space(SPACE_2);
                            spaced_columns(ui, 3, SPACE_2, |col_ui, idx| {
                                let (lbl_key, val, val_col) = match idx {
                                    0 => ("gui.preflight.selected", selected_n, p.text_primary),
                                    1 => (
                                        "gui.preflight.admitted",
                                        admitted_n,
                                        if admitted_n > 0 {
                                            p.accent
                                        } else {
                                            p.text_muted
                                        },
                                    ),
                                    _ => (
                                        "gui.preflight.skipped",
                                        skipped_n,
                                        if skipped_n > 0 {
                                            p.warning_fg
                                        } else {
                                            p.text_muted
                                        },
                                    ),
                                };
                                subtle_well_frame(p)
                                    .inner_margin(Margin::symmetric(SPACE_3, SPACE_2))
                                    .show(col_ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new(translate(locale, lbl_key, &[]))
                                                .size(FONT_META)
                                                .color(p.text_secondary),
                                        );
                                        ui.label(
                                            RichText::new(val.to_string())
                                                .monospace()
                                                .strong()
                                                .size(FONT_TITLE)
                                                .color(val_col),
                                        );
                                    });
                            });

                            ui.add_space(SPACE_2);
                            let perm_source = if registry.distribution_mode() {
                                translate(locale, "gui.preflight.source_distribution", &[])
                            } else if state.manifest.session_grant_id.is_some() {
                                translate(locale, "gui.preflight.source_session", &[])
                            } else {
                                translate(locale, "gui.preflight.source_zero_packet", &[])
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                                render_pill(ui, &perm_source, p.info_fg, p.info_bg, p.info_fg);
                                let host_s = host_n.to_string();
                                render_pill(
                                    ui,
                                    &translate(locale, "gui.preflight.hosts_pill", &[&host_s]),
                                    p.text_secondary,
                                    p.card_alt,
                                    p.border,
                                );
                            });

                            if admitted_n == 0 {
                                ui.add_space(SPACE_3);
                                render_admonition(ui, p.info_bg, p.info_fg, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(translate(
                                                locale,
                                                "gui.preflight.zero_admission_note",
                                                &[],
                                            ))
                                            .size(FONT_BODY)
                                            .color(p.text_primary),
                                        )
                                        .wrap(),
                                    );
                                });
                            }

                            if !state.manifest.skipped.is_empty() {
                                ui.add_space(SPACE_2);
                                let skip_header = translate(
                                    locale,
                                    "gui.preflight.skipped_list",
                                    &[&skipped_n.to_string()],
                                );
                                egui::CollapsingHeader::new(
                                    RichText::new(skip_header)
                                        .size(FONT_META)
                                        .strong()
                                        .color(p.text_secondary),
                                )
                                .id_salt("preflight_skipped_list")
                                .default_open(skipped_n <= 6)
                                .show(ui, |ui| {
                                    for (id, code) in state.manifest.skipped.iter().take(24) {
                                        let reason_txt = if show_tech {
                                            format!("{} ({code})", plain_skip_reason(code, locale))
                                        } else {
                                            plain_skip_reason(code, locale)
                                        };
                                        ui.label(
                                            RichText::new(format!(
                                                "· {} — {reason_txt}",
                                                service_name(id)
                                            ))
                                            .size(FONT_META)
                                            .color(p.text_secondary),
                                        );
                                    }
                                    if skipped_n > 24 {
                                        let rest = (skipped_n - 24).to_string();
                                        ui.label(
                                            RichText::new(translate(
                                                locale,
                                                "gui.preflight.more_items",
                                                &[&rest],
                                            ))
                                            .size(FONT_META)
                                            .color(p.text_muted),
                                        );
                                    }
                                });
                            }

                            ui.add_space(SPACE_4);

                            // 区块 2：实际生效预算（与权限范围分开审阅）
                            ui.label(
                                RichText::new(translate(
                                    locale,
                                    "gui.preflight.section_budget",
                                    &[],
                                ))
                                .size(FONT_BODY)
                                .strong()
                                .color(p.text_primary),
                            );
                            ui.add_space(SPACE_2);
                            subtle_well_frame(p)
                                .inner_margin(Margin::same(SPACE_3))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let safe_s = SAFE_NEW_CONNECTION_BUDGET.to_string();
                                    let adm_s = admitted_n.to_string();
                                    let int_s = state.manifest.budget.min_interval_ms.to_string();
                                    let batch_s = state.manifest.budget.batch_size.to_string();
                                    let conc_s = state.manifest.budget.max_concurrency.to_string();
                                    ui.label(
                                        RichText::new(translate(
                                            locale,
                                            "gui.preflight.budget_connections",
                                            &[&adm_s, &safe_s],
                                        ))
                                        .size(FONT_BODY)
                                        .strong()
                                        .color(
                                            if over_budget {
                                                p.warning_fg
                                            } else {
                                                p.text_primary
                                            },
                                        ),
                                    );
                                    ui.add_space(SPACE_1);
                                    ui.label(
                                        RichText::new(translate(
                                            locale,
                                            "gui.preflight.budget_pace",
                                            &[&int_s, &batch_s, &conc_s],
                                        ))
                                        .size(FONT_META)
                                        .color(p.text_secondary),
                                    );
                                });

                            if over_budget {
                                ui.add_space(SPACE_3);
                                render_admonition(ui, p.warning_bg, p.warning_fg, |ui| {
                                    let adm_s = admitted_n.to_string();
                                    let safe_s = SAFE_NEW_CONNECTION_BUDGET.to_string();
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(translate(
                                                locale,
                                                "gui.preflight.budget_warning",
                                                &[&adm_s, &safe_s],
                                            ))
                                            .size(FONT_META)
                                            .color(p.warning_fg),
                                        )
                                        .wrap(),
                                    );
                                });
                                ui.add_space(SPACE_2);
                                ui.checkbox(
                                    &mut state.budget_confirmed_checkbox,
                                    RichText::new(translate(
                                        locale,
                                        "gui.preflight.budget_confirm_checkbox",
                                        &[&admitted_n.to_string()],
                                    ))
                                    .size(FONT_BODY)
                                    .strong()
                                    .color(p.text_primary),
                                );
                            }
                        });

                    ui.add_space(SPACE_3);
                    ui.separator();
                    ui.add_space(SPACE_3);

                    // 底部操作区
                    let can_confirm = !over_budget || state.budget_confirmed_checkbox;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_2);
                        let confirm_lbl = if admitted_n == 0 {
                            translate(locale, "gui.preflight.btn_run_zero", &[])
                        } else {
                            translate(
                                locale,
                                "gui.preflight.btn_confirm",
                                &[&admitted_n.to_string()],
                            )
                        };
                        if btn_filled(ui, p, &confirm_lbl, can_confirm).clicked() {
                            confirm_requested = true;
                        }
                        if admitted_n == 0
                            && btn_tonal(
                                ui,
                                p,
                                &translate(locale, "gui.preflight.btn_demo", &[]),
                                true,
                            )
                            .clicked()
                        {
                            demo_requested = true;
                        }
                        if btn_outlined(
                            ui,
                            p,
                            &translate(locale, "gui.preflight.btn_cancel", &[]),
                            true,
                        )
                        .clicked()
                        {
                            close_requested = true;
                        }
                    });
                });
        });

    if confirm_requested {
        actions.push(UiAction::ConfirmPreflightRun);
    } else if demo_requested {
        actions.push(UiAction::ClosePreflightModal);
        actions.push(UiAction::RunScenario(
            OfflineScenario::BooksAndSharedCdnGuard,
        ));
    } else if close_requested {
        actions.push(UiAction::ClosePreflightModal);
    }
}
