//! 右侧服务详情分栏（宽屏与结果列表并排，窄屏/移动端为独立全宽详情页，对齐优化1 HTML 原型 `detailPane()`）。
//!
//! 铁律：全部字段直接取自 `ResultRecord` / `RunView`（不拆字符串，不自行推断国家，不忽略 null 原因，
//! `service_observed.method` 仅只读展示，不参与任何判定）。

use egui::{vec2, RichText, Rounding, ScrollArea, Stroke, Ui};
use parallaxe_core::contracts::{
    ResultRecord, State, ORIGIN_AGENT_AUTONOMOUS, ORIGIN_USER_IMPORTED,
};
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::targets::Registry;

use crate::commands::StaticTargetExplain;
use crate::state::{AppState, RunView};
use crate::theme::{
    bind_status_label_plain, btn_filled, btn_outlined, btn_tonal, card_frame,
    confidence_label_plain, expectation_status_label_plain, freshness_label_plain,
    layer_label_localized, layer_ref_label_plain, observed_family_label, render_state_badge,
    requested_family_label, source_label_plain, subtle_well_frame, Palette, ThemeMode, FONT_BODY,
    FONT_META, FONT_TITLE, RADIUS_MD, SPACE_1, SPACE_2, SPACE_3, SPACE_4,
};
use crate::views::{
    render_eligibility_notes_panel,
    service_matrix::{
        edition_observance, execution_brief, plain_skip_brief, render_region_badge, service_name,
        summary, target_group_label, transport_brief,
    },
    UiAction,
};

fn plain_reason_label(code: &str) -> &str {
    use parallaxe_core::contracts::reason;
    match code {
        reason::REDIRECT_TO_LOGIN => "跳转到登录页，未观察到地区",
        reason::CAPTCHA_CHALLENGE => "遇到验证码挑战",
        reason::RATE_LIMITED => "请求被限流",
        reason::FIELD_MISSING | reason::NO_REGION_SIGNAL => "页面缺少可用地区信号",
        reason::EDITION_ONLY => "仅观察到服务版次，未观察到服务地区",
        reason::TRUNCATED => "页面响应不完整",
        reason::DENIED_OR_AUTH => "服务拒绝访问或要求登录",
        reason::NO_ADMISSION | reason::ALLOW_ONLINE_FALSE => "未获联网许可",
        reason::NOT_SELECTED => "不在本次检测范围",
        reason::SAFE_DEFAULT_FALSE => "默认不自动检测",
        reason::GLOBAL_TIMEOUT => "检测已超时",
        reason::TRANSPORT_TASK_FAILED => "传输任务异常，检测未完成",
        reason::QOS_HTTP_STOP => "收到 HTTP 403 或 429，已停止检测",
        reason::CANCELLED => "检测已取消",
        reason::BUDGET_EXHAUSTED => "已达检测预算上限",
        reason::ADMISSION_GRANT_EXPIRED => "联网许可已过期",
        reason::REGION_RESTRICTED => "服务返回明确地区限制信号",
        reason::POLICY_BLOCKED => "服务返回明确访问阻断信号",
        "PUBLIC_EDITION" => "页面公开版次信号（非出口地区证据）",
        "REGION_RESTRICTED_FIXTURE" => "离线演示中的地区限制",
        "POLICY_BLOCKED_FIXTURE" => "离线演示中的访问阻断",
        "PRIVATE_LAYER_FORBIDDEN" => "涉及账号或私人信息，禁止采集",
        "NOT_OBSERVED" => "本次未观察到该层信息",
        other => other,
    }
}

/// 将 core `service_observed.method` 元数据映射为可读展示文案（只读投影，绝不参与判定）。
fn observed_method_label(method: &str, locale: Locale, show_tech: bool) -> String {
    let human = if locale == Locale::EnUs {
        match method {
            "EDITION" => "Page edition signal",
            "EGRESS" => "Egress address observation",
            "POLICY" => "Policy / restriction signal",
            "HTTP" => "HTTP response signal",
            other => other,
        }
    } else {
        match method {
            "EDITION" => "页面版次提取",
            "EGRESS" => "出口地址观测",
            "POLICY" => "策略/限流信号",
            "HTTP" => "HTTP 响应信号",
            other => other,
        }
    };
    if show_tech && human != method {
        format!("{human} ({method})")
    } else {
        human.to_string()
    }
}

/// 生成原型风格的「地区证据」一句话核心摘要（严格取自 core 字段，不做推断）。
fn region_evidence_brief(result: &ResultRecord, locale: Locale) -> String {
    if !result.conflicts.is_empty() || result.state == State::Conflict {
        let vals: Vec<String> = result
            .agreement
            .iter()
            .flat_map(|ag| ag.votes.iter().map(|v| v.value.clone()))
            .collect();
        if !vals.is_empty() {
            return if locale == Locale::EnUs {
                format!(
                    "Conflicting region candidates ({}); primary region left empty.",
                    vals.join(" / ")
                )
            } else {
                format!("候选地区 {}，存在冲突，主值留空。", vals.join(" / "))
            };
        }
    }
    if let Some(code) = result.service_observed.observed_country.as_deref() {
        let ev_n = result.service_observed.evidence_ids.len();
        return if locale == Locale::EnUs {
            if ev_n > 0 {
                format!("Service-side region signal observed as {code} ({ev_n} evidence item(s)).")
            } else {
                format!("Service-side region signal observed as {code}.")
            }
        } else if ev_n > 0 {
            format!("服务侧观测到地区标记 {code}（共 {ev_n} 条证据）。")
        } else {
            format!("服务侧观测到地区标记 {code}。")
        };
    }
    if let Some(edition) = edition_observance(result) {
        return if locale == Locale::EnUs {
            format!("Page edition observed as {edition}; service region not observed.")
        } else {
            format!("页面版次 {edition}；服务地区未观测（版次不作为地区定论）。")
        };
    }
    if let Some(r) = result.service_observed.reason.as_deref() {
        return plain_reason_label(r).to_string();
    }
    summary(result, locale)
}

/// 渲染选中目标的右侧分栏/移动端详情页（对齐优化1原型：分组+标题+×关闭、状态徽章、键值表、地区证据、
/// 传输与探测入口、上一项/下一项、重测此项、查看处置方案与七层深度诊断折叠区）。
#[allow(clippy::too_many_arguments)]
pub fn render(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    static_explain: Option<&StaticTargetExplain>,
    visible_order: &[String],
    theme: ThemeMode,
    is_narrow_sheet: bool,
    show_tech: bool,
    show_ip: bool,
    actions: &mut Vec<UiAction>,
) {
    let p = Palette::for_theme(theme);
    let locale = state.current_locale();
    let touch_h = if is_narrow_sheet { 44.0 } else { 34.0 };

    if is_narrow_sheet {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(translate(locale, "gui.explain.back", &[]))
                        .size(FONT_BODY)
                        .strong()
                        .color(p.text_primary),
                )
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .rounding(Rounding::same(RADIUS_MD))
                .min_size(vec2(120.0, touch_h)),
            )
            .clicked()
        {
            actions.push(UiAction::CloseExplainDrawer);
        }
        ui.add_space(SPACE_2);
    }

    let Some(target_id) = state.selected_target_id.as_deref() else {
        if !is_narrow_sheet {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(translate(locale, "gui.explain.title", &[]))
                        .strong()
                        .size(FONT_TITLE)
                        .color(p.accent),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("×").size(18.0).color(p.text_secondary),
                            )
                            .fill(p.card)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .rounding(Rounding::same(RADIUS_MD))
                            .min_size(vec2(34.0, 34.0)),
                        )
                        .on_hover_text(translate(locale, "gui.explain.close", &[]))
                        .clicked()
                    {
                        actions.push(UiAction::CloseExplainDrawer);
                    }
                });
            });
            ui.add_space(SPACE_2);
        }
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(translate(locale, "gui.explain.empty_title", &[]))
                    .strong()
                    .size(FONT_TITLE)
                    .color(p.text_primary),
            );
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new(translate(locale, "gui.explain.empty_desc", &[]))
                    .size(FONT_BODY)
                    .color(p.text_secondary),
            );
            ui.add_space(SPACE_3);
            if btn_tonal(
                ui,
                p,
                &translate(locale, "gui.explain.open_catalog", &[]),
                true,
            )
            .clicked()
            {
                actions.push(UiAction::ToggleCatalogDrawer);
            }
        });
        return;
    };

    let grp_label = target_group_label(registry, target_id, locale);
    let heading = if show_tech {
        format!("{} ({})", service_name(target_id), target_id)
    } else {
        service_name(target_id).to_string()
    };

    // 标题头（左侧分组名 + 大号服务名；宽屏右侧方形 × 关闭按钮）
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(&grp_label)
                    .size(FONT_META)
                    .color(p.text_muted),
            );
            let title_resp = ui.add(
                egui::Label::new(
                    RichText::new(&heading)
                        .strong()
                        .size(18.0)
                        .color(p.text_primary),
                )
                .wrap(),
            );
            if show_tech {
                title_resp.on_hover_text(target_id);
            }
        });
        if !is_narrow_sheet {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("×").size(18.0).color(p.text_secondary))
                            .fill(p.card)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .rounding(Rounding::same(RADIUS_MD))
                            .min_size(vec2(34.0, 34.0)),
                    )
                    .on_hover_text(translate(locale, "gui.explain.close", &[]))
                    .clicked()
                {
                    actions.push(UiAction::CloseExplainDrawer);
                }
            });
        }
    });
    ui.add_space(SPACE_2);

    ScrollArea::vertical()
        .id_salt("explain_drawer_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let active_run = state.active_run();
            let active_result = active_run.and_then(|r| r.result_for(target_id));

            if let (Some(run), Some(result)) = (active_run, active_result) {
                render_prototype_result_body(
                    ui,
                    registry,
                    state,
                    run,
                    result,
                    static_explain,
                    theme,
                    locale,
                    show_tech,
                    show_ip,
                );
            } else {
                render_skipped_or_uncovered_body(
                    ui, registry, active_run, target_id, theme, locale, show_tech,
                );
                if let Some(run) = active_run {
                    if let Some(previous) = run.historical_result_for(target_id) {
                        ui.collapsing(
                            translate(
                                locale,
                                "gui.matrix.history_only",
                                &[&run.source_label(target_id, locale)],
                            ),
                            |ui| {
                                render_prototype_result_body(
                                    ui,
                                    registry,
                                    state,
                                    run,
                                    previous,
                                    static_explain,
                                    theme,
                                    locale,
                                    show_tech,
                                    show_ip,
                                )
                            },
                        );
                    }
                }
                if let Some(se) = static_explain.filter(|s| s.target_id == target_id) {
                    ui.add_space(SPACE_3);
                    render_static_explain(ui, se, theme, locale, show_tech);
                }
            }

            // ── 原型底栏动作区：上一项 / 下一项 + 重测此项 / 重测选集 + 查看处置方案 ──
            ui.add_space(SPACE_3);
            ui.separator();
            ui.add_space(SPACE_2);

            if let Some(pos) = visible_order.iter().position(|id| id == target_id) {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_2);
                    let has_prev = pos > 0;
                    let has_next = pos + 1 < visible_order.len();
                    let prev_btn = ui.add_enabled(
                        has_prev,
                        egui::Button::new(
                            RichText::new(translate(locale, "gui.explain.prev", &[]))
                                .size(FONT_BODY)
                                .color(if has_prev {
                                    p.text_primary
                                } else {
                                    p.text_muted
                                }),
                        )
                        .fill(p.card)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .rounding(Rounding::same(RADIUS_MD))
                        .min_size(vec2(84.0, touch_h)),
                    );
                    if prev_btn.clicked() {
                        actions.push(UiAction::SelectTarget(visible_order[pos - 1].clone()));
                    }
                    let next_btn = ui.add_enabled(
                        has_next,
                        egui::Button::new(
                            RichText::new(translate(locale, "gui.explain.next", &[]))
                                .size(FONT_BODY)
                                .color(if has_next {
                                    p.text_primary
                                } else {
                                    p.text_muted
                                }),
                        )
                        .fill(p.card)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .rounding(Rounding::same(RADIUS_MD))
                        .min_size(vec2(84.0, touch_h)),
                    );
                    if next_btn.clicked() {
                        actions.push(UiAction::SelectTarget(visible_order[pos + 1].clone()));
                    }
                    ui.label(
                        RichText::new(format!("{} / {}", pos + 1, visible_order.len()))
                            .monospace()
                            .size(FONT_META)
                            .color(p.text_muted),
                    );
                });
                ui.add_space(SPACE_2);
            }

            if let Some(run) = active_run {
                if !run.is_fixture {
                    let can_launch = !run.running;
                    let in_reprobe = state.reprobe_selection.contains(target_id);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_2);
                        let single_resp = ui.add_enabled(
                            can_launch,
                            egui::Button::new(
                                RichText::new(translate(locale, "gui.explain.reprobe", &[]))
                                    .size(FONT_BODY)
                                    .strong()
                                    .color(if can_launch {
                                        p.accent_fg
                                    } else {
                                        p.text_muted
                                    }),
                            )
                            .fill(if can_launch { p.accent } else { p.card_alt })
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(RADIUS_MD))
                            .min_size(vec2(110.0, touch_h)),
                        );
                        let single_resp = if !can_launch {
                            single_resp.on_disabled_hover_text(translate(
                                locale,
                                "gui.explain.reprobe_running_hint",
                                &[],
                            ))
                        } else {
                            single_resp
                        };
                        if single_resp.clicked() {
                            actions.push(UiAction::RunSingleReprobe(target_id.to_string()));
                        }

                        let toggle_lbl = translate(
                            locale,
                            if in_reprobe {
                                "gui.explain.reprobe_remove"
                            } else {
                                "gui.explain.reprobe_add"
                            },
                            &[],
                        );
                        let toggle_resp = if in_reprobe {
                            btn_tonal(ui, p, &toggle_lbl, true)
                        } else {
                            btn_outlined(ui, p, &toggle_lbl, true)
                        };
                        if toggle_resp.clicked() {
                            actions.push(UiAction::ToggleReprobeSelection(target_id.to_string()));
                        }

                        let sel_cnt = state.reprobe_selection.len();
                        if sel_cnt > 0 {
                            let batch_lbl = translate(
                                locale,
                                "gui.explain.reprobe_batch",
                                &[&sel_cnt.to_string()],
                            );
                            let batch_resp = btn_filled(ui, p, &batch_lbl, can_launch);
                            let batch_resp = if !can_launch {
                                batch_resp.on_disabled_hover_text(translate(
                                    locale,
                                    "gui.explain.reprobe_running_hint",
                                    &[],
                                ))
                            } else {
                                batch_resp
                            };
                            if batch_resp.clicked() {
                                actions.push(UiAction::RunReprobeTargets(state.reprobe_targets()));
                            }
                        }
                    });
                    ui.add_space(SPACE_2);
                }

                // 处置方案入口（列表去操作列后统一收口到详情分栏，同时保留顶部优先查看入口）
                if btn_tonal(
                    ui,
                    p,
                    &translate(locale, "gui.explain.guard_preview", &[]),
                    true,
                )
                .clicked()
                {
                    actions.push(UiAction::RequestGuardPreview {
                        source_run_id: run.run_id.clone(),
                        targets: vec![target_id.to_string()],
                    });
                }
            }

            if let Some(result) = active_result {
                // 静态资格说明（ⓘ 资格说明 · 不参与判定）
                if !result.eligibility_notes.is_empty() {
                    ui.add_space(SPACE_3);
                    render_eligibility_notes_panel(
                        ui,
                        &result.eligibility_notes,
                        locale,
                        p,
                        show_tech,
                    );
                }

                // 深度诊断折叠区（七层归因、风控、本机保护、原始证据与静态目录依赖）
                ui.add_space(SPACE_3);
                egui::CollapsingHeader::new(
                    RichText::new(translate(
                        locale,
                        "gui.explain.deep_audit_toggle",
                        &[&result.evidence.len().to_string()],
                    ))
                    .size(FONT_META)
                    .strong()
                    .color(p.text_secondary),
                )
                .id_salt(("explain_deep_audit", &result.target))
                .default_open(show_tech)
                .show(ui, |ui| {
                    render_deep_audit(ui, result, static_explain, theme, locale, show_tech);
                });
            }

            if is_narrow_sheet {
                ui.add_space(SPACE_4);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_prototype_result_body(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    run: &RunView,
    result: &ResultRecord,
    static_explain: Option<&StaticTargetExplain>,
    theme: ThemeMode,
    locale: Locale,
    show_tech: bool,
    show_ip: bool,
) {
    let p = Palette::for_theme(theme);

    // 1. 状态徽章 + 一行简洁原因
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
        render_state_badge(ui, result.state, theme, locale, !show_tech);
        if show_tech {
            ui.monospace(format!(
                "{} ms · {} req",
                result.duration_ms, result.request_count
            ));
        }
    });
    ui.add_space(SPACE_1);
    ui.add(
        egui::Label::new(
            RichText::new(summary(result, locale))
                .size(FONT_META)
                .color(p.text_secondary),
        )
        .wrap(),
    );
    if let Some(exp) = &result.expectation {
        ui.add_space(SPACE_1);
        ui.label(
            RichText::new(format!(
                "预期比对：{}={}，实测={:?} → {}",
                exp.key,
                exp.expected,
                exp.actual,
                expectation_status_label_plain(exp.status, show_tech)
            ))
            .size(FONT_META)
            .color(p.text_secondary),
        );
    }

    // 2. 原型键值表（服务返回地区 / 检查方法 / 可达性 / 检测执行 / 记录来源）
    ui.add_space(SPACE_3);
    let source_text = if run.is_inherited_result(&result.target) {
        let src_id = run.source_run_id_for(&result.target);
        let src_ord = state
            .run_ordinal(src_id)
            .map(|n| n.to_string())
            .unwrap_or_else(|| src_id.to_string());
        translate(locale, "gui.explain.source.inherited", &[&src_ord])
    } else if run.imported && run.recorded_source_run_id(&result.target).is_none() {
        translate(locale, "report.source.unrecorded", &[])
    } else if run.is_fixture {
        translate(locale, "gui.explain.source.fixture", &[])
    } else if result.origin.as_deref() == Some(ORIGIN_AGENT_AUTONOMOUS) {
        translate(locale, "gui.ai.badge.autonomous_run", &[])
    } else if result.origin.as_deref() == Some(ORIGIN_USER_IMPORTED) {
        translate(locale, "gui.explain.source.user_imported", &[])
    } else {
        let ord = state
            .run_ordinal(&run.run_id)
            .map(|n| n.to_string())
            .unwrap_or_else(|| "1".to_string());
        translate(locale, "gui.explain.source.live", &[&ord])
    };

    egui::Grid::new(("explain_kv_grid", &result.target))
        .num_columns(2)
        .spacing([SPACE_3, SPACE_2])
        .show(ui, |ui| {
            ui.label(
                RichText::new(translate(locale, "gui.explain.kv.region", &[]))
                    .size(FONT_META)
                    .color(p.text_muted),
            );
            render_region_badge(
                ui,
                result.service_observed.observed_country.as_deref(),
                p,
                locale,
            );
            ui.end_row();

            if let Some(method) = result.service_observed.method.as_deref() {
                ui.label(
                    RichText::new(translate(locale, "gui.explain.kv.method", &[]))
                        .size(FONT_META)
                        .color(p.text_muted),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(observed_method_label(method, locale, show_tech))
                            .size(FONT_META)
                            .strong()
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
                ui.end_row();
            }

            ui.label(
                RichText::new(translate(locale, "gui.explain.kv.reachability", &[]))
                    .size(FONT_META)
                    .color(p.text_muted),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(transport_brief(result, locale))
                        .size(FONT_META)
                        .strong()
                        .color(p.text_primary),
                )
                .wrap(),
            );
            ui.end_row();

            ui.label(
                RichText::new(translate(locale, "gui.explain.kv.execution", &[]))
                    .size(FONT_META)
                    .color(p.text_muted),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(execution_brief(result, run, locale))
                        .size(FONT_META)
                        .strong()
                        .color(p.text_primary),
                )
                .wrap(),
            );
            ui.end_row();

            ui.label(
                RichText::new(translate(locale, "gui.explain.kv.source", &[]))
                    .size(FONT_META)
                    .color(p.text_muted),
            );
            ui.add(
                egui::Label::new(RichText::new(&source_text).size(FONT_META).strong().color(
                    if run.is_inherited_result(&result.target) {
                        p.info_fg
                    } else {
                        p.text_primary
                    },
                ))
                .wrap(),
            );
            ui.end_row();
        });

    // 3. 折叠区 1：地区证据（默认展开，对齐原型 `<details open><summary>地区证据</summary>`）
    ui.add_space(SPACE_3);
    ui.separator();
    ui.add_space(SPACE_1);
    egui::CollapsingHeader::new(
        RichText::new(translate(
            locale,
            "gui.explain.section.region_evidence",
            &[],
        ))
        .size(FONT_BODY)
        .strong()
        .color(p.text_primary),
    )
    .id_salt(("explain_region_ev", &result.target))
    .default_open(true)
    .show(ui, |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(region_evidence_brief(result, locale))
                    .size(FONT_META)
                    .color(p.text_secondary),
            )
            .wrap(),
        );
        if let Some(first_ts) = result.evidence.first().map(|e| e.observed_at.as_str()) {
            ui.label(
                RichText::new(format!(
                    "{}：{first_ts}",
                    translate(locale, "gui.explain.observed_at", &[])
                ))
                .size(11.0)
                .color(p.text_muted),
            );
        }
        if !result.conflicts.is_empty() || !result.agreement.is_empty() {
            ui.add_space(SPACE_1);
            for c in &result.conflicts {
                let text = if show_tech {
                    format!(
                        "≠ claim={} · 冲突证据: {}",
                        c.claim,
                        c.evidence_ids.join(", ")
                    )
                } else {
                    format!("≠ 观测信号存在冲突（涉及 {} 条证据）", c.evidence_ids.len())
                };
                ui.add(
                    egui::Label::new(RichText::new(text).size(FONT_META).color(p.warning_fg))
                        .wrap(),
                );
            }
            for ag in &result.agreement {
                let votes_desc: Vec<String> = ag
                    .votes
                    .iter()
                    .map(|v| format!("{}（{}票）", v.value, v.sample_ids.len()))
                    .collect();
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "分组 {} · [{}]{}",
                            ag.bucket,
                            votes_desc.join(" / "),
                            if ag.tie { " · 平票无胜出" } else { "" }
                        ))
                        .size(FONT_META)
                        .color(p.text_secondary),
                    )
                    .wrap(),
                );
            }
        }
    });

    // 4. 折叠区 2：传输与探测入口（默认折叠，技术模式或落点异常时自动展开）
    ui.add_space(SPACE_1);
    ui.separator();
    ui.add_space(SPACE_1);
    egui::CollapsingHeader::new(
        RichText::new(translate(locale, "gui.explain.section.transport", &[]))
            .size(FONT_BODY)
            .strong()
            .color(p.text_primary),
    )
    .id_salt(("explain_transport", &result.target))
    .default_open(show_tech || result.destination.has_risk_markers())
    .show(ui, |ui| {
        let http_str = result
            .transport
            .attempts
            .iter()
            .rev()
            .find_map(|a| a.http_status.map(|c| format!("HTTP {c}")))
            .unwrap_or_else(|| translate(locale, "gui.matrix.region_not_observed", &[]));
        let probe_url = static_explain
            .filter(|s| s.target_id == result.target)
            .and_then(|s| s.target_doc["target"]["url"].as_str())
            .map(str::to_string)
            .or_else(|| registry.get(&result.target).map(|t| t.raw.url.clone()))
            .unwrap_or_else(|| "—".to_string());

        egui::Grid::new(("explain_transport_kv", &result.target))
            .num_columns(2)
            .spacing([SPACE_3, SPACE_1])
            .show(ui, |ui| {
                ui.label(
                    RichText::new(translate(locale, "gui.explain.kv.http", &[]))
                        .size(FONT_META)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(&http_str)
                        .monospace()
                        .size(FONT_META)
                        .color(p.text_primary),
                );
                ui.end_row();

                ui.label(
                    RichText::new(translate(locale, "gui.explain.kv.endpoint", &[]))
                        .size(FONT_META)
                        .color(p.text_muted),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(&probe_url)
                            .monospace()
                            .size(FONT_META)
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
                ui.end_row();
            });

        ui.add_space(SPACE_1);
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "路径：{} · 请求族：{} · 实见族：{} · 绑定：{}",
                    result.path.path_id,
                    requested_family_label(result.path.requested_family),
                    observed_family_label(result.path.observed_family),
                    bind_status_label_plain(result.path.bind_status, show_tech)
                ))
                .size(FONT_META)
                .color(p.text_secondary),
            )
            .wrap(),
        );
        if let Some(diag) = &result.transport.path_diagnostic {
            let diag_plain = match diag.as_str() {
                "IPv6_SLOW" => "IPv6 路径偏慢",
                "IPv6_BROKEN" => "IPv6 路径异常",
                "IPV6_ONLY_EGRESS" => "仅观察到 IPv6 出口",
                "PROXY_REMOTE_UNVERIFIED" => "代理远端未验证",
                other => other,
            };
            ui.label(
                RichText::new(if show_tech {
                    format!("路径诊断：{diag_plain} ({diag})")
                } else {
                    format!("路径诊断：{diag_plain}")
                })
                .size(FONT_META)
                .color(p.warning_fg),
            );
        }
        if result.destination.has_observation() {
            let mut dest = result.destination.clone();
            dest.set_show_ip(show_ip);
            ui.add_space(SPACE_1);
            subtle_well_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(translate(locale, "gui.dest.map.title", &[]))
                        .strong()
                        .size(FONT_META)
                        .color(p.accent),
                );
                let role = crate::views::service_matrix::peer_role_label(
                    dest.peer_role,
                    locale,
                    show_tech,
                );
                let resolved_s = crate::views::service_matrix::format_resolved_summary(
                    &dest, locale, show_ip,
                );
                let peer_s =
                    crate::views::service_matrix::format_peer_summary(&dest, locale, show_ip);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{}：{role} · {}：{resolved_s} · {}：{peer_s}",
                            translate(locale, "gui.dest.col.role", &[]),
                            translate(locale, "gui.dest.col.resolved", &[]),
                            translate(locale, "gui.dest.col.peer", &[])
                        ))
                        .size(FONT_META)
                        .color(p.text_primary),
                    )
                    .wrap(),
                );
                let cmp = if dest.expected_country.is_some() {
                    dest.region_consistency
                } else {
                    dest.address_consistency
                };
                ui.label(
                    RichText::new(format!(
                        "{}：{}",
                        translate(locale, "gui.dest.col.consistency", &[]),
                        crate::views::service_matrix::comparison_label(cmp, locale, show_tech)
                    ))
                    .size(FONT_META)
                    .color(if dest.has_risk_markers() {
                        p.warning_fg
                    } else {
                        p.text_secondary
                    }),
                );
            });
        }
        if !result.transport.redirect_hops.is_empty() {
            ui.add_space(SPACE_1);
            for hop in &result.transport.redirect_hops {
                let dst = match (&hop.location_host, &hop.location_path) {
                    (Some(h), Some(path)) => format!(" → {h}{path}"),
                    (Some(h), None) => format!(" → {h}"),
                    _ => String::new(),
                };
                let blocked = hop
                    .blocked_reason
                    .as_deref()
                    .map(|r| format!(" [已停止: {r}]"))
                    .unwrap_or_default();
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "#{} HTTP {} ({}){}{}",
                            hop.hop + 1,
                            hop.status,
                            hop.host,
                            dst,
                            blocked
                        ))
                        .size(FONT_META)
                        .color(if hop.blocked_reason.is_some() {
                            p.warning_fg
                        } else {
                            p.text_secondary
                        }),
                    )
                    .wrap(),
                );
            }
        }
        if !result.transport.attempts.is_empty() && show_tech {
            ui.add_space(SPACE_1);
            for (idx, att) in result.transport.attempts.iter().enumerate() {
                ui.label(
                    RichText::new(format!(
                        "尝试#{}: family={:?} phase={} http={:?} connect_ms={:?} first_byte_ms={:?} fallback={} sent={}",
                        idx + 1,
                        att.family,
                        att.phase,
                        att.http_status,
                        att.connect_ms,
                        att.first_byte_ms,
                        att.fallback,
                        att.request_sent
                    ))
                    .size(FONT_META)
                    .color(p.text_secondary),
                );
            }
        }
    });
}

fn render_skipped_or_uncovered_body(
    ui: &mut Ui,
    registry: &Registry,
    active_run: Option<&RunView>,
    target_id: &str,
    theme: ThemeMode,
    locale: Locale,
    show_tech: bool,
) {
    let p = Palette::for_theme(theme);
    let skip_reason = active_run.and_then(|run| {
        run.effective_skipped()
            .into_iter()
            .find(|s| s.target == target_id)
            .map(|s| s.reason.as_str())
    });
    if let Some(rsn) = skip_reason {
        subtle_well_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(translate(locale, "gui.matrix.skipped_badge", &[]))
                    .strong()
                    .color(p.warning_fg),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(if show_tech {
                        format!("{} ({rsn})", plain_skip_brief(rsn, locale))
                    } else {
                        plain_skip_brief(rsn, locale)
                    })
                    .size(FONT_META)
                    .color(p.text_secondary),
                )
                .wrap(),
            );
        });
        ui.add_space(SPACE_2);
    } else if let Some(label) = active_run.and_then(|r| r.pending_reprobe_label(target_id)) {
        ui.label(translate(locale, label, &[]));
        ui.add_space(SPACE_2);
    } else if let Some(uncov) = active_run
        .and_then(|run| run.coverage.as_ref())
        .and_then(|c| c.uncovered.iter().find(|u| u.target == target_id))
    {
        subtle_well_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("本次未覆盖").strong().color(p.warning_fg));
            let reason_disp = if show_tech {
                uncov.reason.as_str()
            } else {
                plain_reason_label(&uncov.reason)
            };
            ui.label(format!(
                "已选中：{} · 原因：{}",
                if uncov.selected { "是" } else { "否" },
                reason_disp
            ));
        });
        ui.add_space(SPACE_2);
    }

    let static_notes = registry.eligibility_notes_for(target_id);
    if !static_notes.is_empty() {
        render_eligibility_notes_panel(ui, &static_notes, locale, p, show_tech);
    }
}

fn render_deep_audit(
    ui: &mut Ui,
    result: &ResultRecord,
    static_explain: Option<&StaticTargetExplain>,
    theme: ThemeMode,
    locale: Locale,
    show_tech: bool,
) {
    let p = Palette::for_theme(theme);

    ui.label(
        RichText::new(format!(
            "可信度：{} · 来源：{}",
            confidence_label_plain(result.confidence, show_tech),
            result
                .source
                .map(|s| source_label_plain(s, show_tech))
                .unwrap_or("无")
        ))
        .size(FONT_META)
        .color(p.text_secondary),
    );
    let markers_disp = if result.risk_signal.markers.is_empty() {
        "无".to_string()
    } else if show_tech {
        result.risk_signal.markers.join(", ")
    } else {
        format!("检测到 {} 项风险提示", result.risk_signal.markers.len())
    };
    ui.label(
        RichText::new(format!(
            "风险标记：{markers_disp} · 受保护服务：{} · 允许屏蔽建议：{}",
            if result.local_policy.protected {
                "是"
            } else {
                "否"
            },
            if result.local_policy.guard_eligible {
                "是"
            } else {
                "否"
            }
        ))
        .size(FONT_META)
        .color(p.text_secondary),
    );

    if let Some(origin) = &result.origin {
        if show_tech {
            ui.monospace(format!(
                "origin={} · consent_version={} · imported_at={} · rule_digest={}",
                origin,
                result.consent_version.as_deref().unwrap_or("—"),
                result.imported_at.as_deref().unwrap_or("—"),
                result.rule_digest.as_deref().unwrap_or("—"),
            ));
        }
    }

    // 七层归因表
    ui.add_space(SPACE_2);
    let layers_len = result.region_layers.len().to_string();
    ui.label(
        RichText::new(translate(
            locale,
            "gui.explain.seven_layers",
            &[&layers_len],
        ))
        .strong()
        .size(FONT_META)
        .color(p.accent),
    );
    egui::Grid::new(("seven_layers_grid", &result.target))
        .num_columns(3)
        .striped(true)
        .spacing([SPACE_2, SPACE_1])
        .show(ui, |ui| {
            ui.label(
                RichText::new(translate(locale, "gui.explain.col.layer", &[]))
                    .size(FONT_META)
                    .strong(),
            );
            ui.label(
                RichText::new(translate(locale, "gui.explain.col.value", &[]))
                    .size(FONT_META)
                    .strong(),
            );
            ui.label(
                RichText::new(translate(locale, "gui.explain.col.reason", &[]))
                    .size(FONT_META)
                    .strong(),
            );
            ui.end_row();
            for lv in &result.region_layers {
                let (loc_name, code) = layer_label_localized(lv.layer, locale);
                if show_tech {
                    ui.label(RichText::new(format!("{loc_name} ({code})")).size(FONT_META));
                } else {
                    ui.label(RichText::new(&loc_name).size(FONT_META))
                        .on_hover_text(code);
                }
                ui.label(
                    RichText::new(lv.value.as_deref().unwrap_or("—"))
                        .monospace()
                        .size(FONT_META),
                );
                let reason_text = lv
                    .reason
                    .as_deref()
                    .map(|r| if show_tech { r } else { plain_reason_label(r) })
                    .unwrap_or("—");
                ui.add(
                    egui::Label::new(
                        RichText::new(reason_text)
                            .size(FONT_META)
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
                ui.end_row();
            }
        });

    // 脱敏证据明细
    ui.add_space(SPACE_2);
    let ev_len = result.evidence.len().to_string();
    ui.label(
        RichText::new(translate(locale, "gui.explain.evidence_title", &[&ev_len]))
            .strong()
            .size(FONT_META)
            .color(p.accent),
    );
    if result.evidence.is_empty() {
        ui.label(
            RichText::new("无提取到的白名单证据项。")
                .size(FONT_META)
                .color(p.text_secondary),
        );
    } else {
        for ev in &result.evidence {
            ui.add_space(SPACE_1);
            subtle_well_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            layer_ref_label_plain(ev.layer, show_tech),
                            ev.value
                        ))
                        .strong()
                        .size(FONT_META)
                        .color(p.text_primary),
                    );
                    if ev.fixture {
                        ui.label(RichText::new("离线示例").size(11.0).color(p.info_fg));
                    }
                });
                ui.label(
                    RichText::new(format!(
                        "可信度：{} · 来源：{} · 时效：{}",
                        confidence_label_plain(ev.confidence, show_tech),
                        source_label_plain(ev.source_type, show_tech),
                        freshness_label_plain(ev.freshness.status, show_tech),
                    ))
                    .size(11.0)
                    .color(p.text_secondary),
                );
                if show_tech {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "id={} · rule={} v{} · claim={} · ref={} · at={}",
                                ev.id,
                                ev.rule_id,
                                ev.rule_version,
                                ev.claim,
                                ev.source_ref,
                                ev.observed_at
                            ))
                            .monospace()
                            .size(11.0)
                            .color(p.text_muted),
                        )
                        .wrap(),
                    );
                }
                if let Some(r) = &ev.reason {
                    ui.label(
                        RichText::new(format!(
                            "说明：{}",
                            if show_tech { r } else { plain_reason_label(r) }
                        ))
                        .size(11.0)
                        .color(p.warning_fg),
                    );
                }
            });
        }
    }

    if let Some(se) = static_explain.filter(|s| s.target_id == result.target) {
        ui.add_space(SPACE_2);
        render_static_explain(ui, se, theme, locale, show_tech);
    }
}

fn render_static_explain(
    ui: &mut Ui,
    se: &StaticTargetExplain,
    theme: ThemeMode,
    _locale: Locale,
    show_tech: bool,
) {
    let p = Palette::for_theme(theme);
    subtle_well_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new("静态目录与依赖说明（不发请求）")
                .strong()
                .size(FONT_META)
                .color(p.accent),
        );
        let t = &se.target_doc["target"];
        let admission_raw = t["admission_status"].as_str().unwrap_or("—");
        let admission_disp = if show_tech {
            admission_raw
        } else {
            match admission_raw {
                "ADMITTED" => "已准入",
                "DENIED" | "NOT_ADMITTED" => "未准入",
                other => plain_reason_label(other),
            }
        };
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "检测表面：{} · 受保护服务：{} · 在线准入：{}",
                    t["surface"].as_str().unwrap_or("—"),
                    if t["protected"].as_bool().unwrap_or(false) {
                        "是"
                    } else {
                        "否"
                    },
                    admission_disp,
                ))
                .size(FONT_META)
                .color(p.text_secondary),
            )
            .wrap(),
        );
        if let Some(origin) = t["origin"].as_str() {
            ui.colored_label(p.warning_fg, "来源：用户自定义导入");
            if show_tech {
                ui.monospace(format!(
                    "origin={} · consent_version={} · imported_at={} · rule_digest={}",
                    origin,
                    t["consent_version"].as_str().unwrap_or("—"),
                    t["imported_at"].as_str().unwrap_or("—"),
                    t["rule_digest"].as_str().unwrap_or("—"),
                ));
            }
        }
        if let Some(failure) = t["failure"].as_str() {
            ui.label(
                RichText::new(format!("已知失效说明：{failure}"))
                    .size(FONT_META)
                    .color(p.text_secondary),
            );
        }
        if let Some(edges) = se.dependencies_doc["edges"].as_array() {
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new(format!("已登记关联依赖 ({})", edges.len()))
                    .size(FONT_META)
                    .strong(),
            );
            if edges.is_empty() {
                ui.label(
                    RichText::new("无显式依赖记录（无记录不等于独占域名，不可据此自动阻断）。")
                        .size(11.0)
                        .color(p.text_muted),
                );
            } else {
                for edge in edges {
                    ui.monospace(format!(
                        "{} → {} [{}]",
                        edge["src"].as_str().unwrap_or(""),
                        edge["dst"].as_str().unwrap_or(""),
                        edge["kind"].as_str().unwrap_or("")
                    ));
                }
            }
        }
    });
}
