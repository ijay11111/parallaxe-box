//! 目标目录与本次选集面板（beta3 L4/L8：分组 24 项分页 + 右侧常驻「本次选集」准入摘要侧栏）。
//!
//! 预计可执行/预计跳过严格由 `Registry::admission()` 实时只读计算，绝不编造、零发包。

use std::collections::{BTreeMap, BTreeSet};

use egui::{vec2, RichText, ScrollArea, Ui};
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::targets::{Registry, FAMILIES};

use crate::brand_icons::paint_service_brand_icon;
use crate::icons::{icon, IconKind};
use crate::layout::ActiveTab;
use crate::state::AppState;
use crate::theme::{
    btn_filled, btn_outlined, card_frame, family_label, kv_row, render_admonition,
    render_modal_scrim, render_pill, subtle_well_frame, Palette, ThemeMode, FONT_BODY, FONT_META,
    FONT_TITLE, RADIUS_LG, SPACE_1, SPACE_2, SPACE_3, SPACE_4,
};
use crate::views::{service_matrix::service_name, top_bar, UiAction};

const CATALOG_GROUP_PAGE_SIZE: usize = 24;

/// 渲染目标目录与右侧常驻「本次选集」侧栏（桌面双栏、窄屏自动堆叠）。
#[allow(clippy::too_many_arguments)]
pub fn render(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    theme: ThemeMode,
    checked_targets: &mut BTreeSet<String>,
    tree_filter: &mut String,
    scope_label: &str,
    routing_label: &str,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    let p = Palette::for_theme(theme);
    let locale = state.current_locale();
    let now_str = parallaxe_core::state::format_time(time::OffsetDateTime::now_utc());

    // 计算实时准入统计（使用 core `registry.admission()` 真实口径，绝不编造）
    let active_ids: Vec<&str> = if checked_targets.is_empty() {
        registry.entries().iter().map(|e| e.id()).collect()
    } else {
        checked_targets.iter().map(String::as_str).collect()
    };
    let mut planned_admitted = 0usize;
    let mut planned_skipped = 0usize;
    for id in &active_ids {
        if let Some(t) = registry.get(id) {
            if registry.admission(t, false, &now_str).admitted {
                planned_admitted += 1;
            } else {
                planned_skipped += 1;
            }
        }
    }

    ui.horizontal(|ui| {
        icon(ui, IconKind::Catalog, 16.0, p.accent);
        ui.label(
            RichText::new(if locale == Locale::EnUs {
                format!("Target Catalog ({})", registry.catalog_size())
            } else {
                format!("目标目录（{} 项）", registry.catalog_size())
            })
            .strong()
            .size(FONT_TITLE)
            .color(p.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button(RichText::new("关闭 ×").color(p.text_secondary))
                .clicked()
            {
                actions.push(UiAction::CloseCatalogDrawer);
            }
        });
    });

    ui.add_space(SPACE_2);

    let checked_count = checked_targets.len();
    let active_total = active_ids.len();
    let draw_sidebar = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(translate(locale, "gui.catalog.selection.title", &[]))
                    .size(FONT_TITLE)
                    .strong()
                    .color(p.text_primary),
            );
            ui.add_space(SPACE_2);

            let selected_n = if checked_count == 0 {
                active_total
            } else {
                checked_count
            };
            let rows = [
                (
                    translate(locale, "gui.catalog.selection.scope", &[]),
                    scope_label.to_string(),
                ),
                (
                    translate(locale, "gui.catalog.selection.selected", &[]),
                    selected_n.to_string(),
                ),
                (
                    translate(locale, "gui.catalog.selection.admitted", &[]),
                    planned_admitted.to_string(),
                ),
                (
                    translate(locale, "gui.catalog.selection.skipped", &[]),
                    planned_skipped.to_string(),
                ),
                (
                    translate(locale, "gui.overview.settings.routing", &[]),
                    routing_label.to_string(),
                ),
                (
                    translate(locale, "gui.catalog.selection.live_requests", &[]),
                    "0".to_string(),
                ),
            ];
            for (idx, (k, v)) in rows.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(SPACE_1);
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(k).size(FONT_META).color(p.text_muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(v)
                                .monospace()
                                .strong()
                                .size(FONT_META)
                                .color(p.text_primary),
                        );
                    });
                });
            }

            ui.add_space(SPACE_3);
            let cta_lbl = if checked_count > 0 {
                if locale == Locale::EnUs {
                    format!("Check Selected ({checked_count})")
                } else {
                    format!("检测已选 ({checked_count})")
                }
            } else {
                translate(locale, "gui.preflight.open_btn", &[])
            };
            if btn_filled(ui, p, &cta_lbl, true).clicked() {
                if checked_count > 0 {
                    actions.push(UiAction::RunCustomTargets(Vec::new()));
                } else {
                    actions.push(UiAction::OpenPreflight);
                }
            }
            ui.add_space(SPACE_2);
            if ui
                .link(translate(locale, "gui.catalog.selection.pacing_link", &[]))
                .clicked()
            {
                actions.push(UiAction::CloseCatalogDrawer);
                actions.push(UiAction::SwitchTab(ActiveTab::Settings));
            }
            if ui.link(translate(locale, "gui.nav.import", &[])).clicked() {
                actions.push(UiAction::CloseCatalogDrawer);
                actions.push(UiAction::SwitchTab(ActiveTab::Import));
            }
        });
    };

    let draw_catalog_list = |ui: &mut Ui,
                             checked_targets: &mut BTreeSet<String>,
                             tree_filter: &mut String,
                             actions: &mut Vec<UiAction>| {
        ui.horizontal_wrapped(|ui| {
            render_pill(ui, "保护", p.warning_fg, p.warning_bg, p.warning_fg);
            render_pill(ui, "未准入", p.text_secondary, p.card_alt, p.border);
            render_pill(ui, "已准入", p.ok_fg, p.ok_bg, p.ok_fg);
        });
        ui.add_space(SPACE_2);

        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(tree_filter)
                    .hint_text("搜索服务名称或分组...")
                    .desired_width(ui.available_width().max(120.0)),
            );
        });
        ui.add_space(SPACE_1);
        ui.horizontal_wrapped(|ui| {
            if !checked_targets.is_empty() {
                if ui
                    .small_button(
                        RichText::new(format!("检测已选 ({})", checked_targets.len()))
                            .color(p.accent)
                            .strong(),
                    )
                    .clicked()
                {
                    actions.push(UiAction::RunCustomTargets(Vec::new()));
                }
                if ui.small_button("清空勾选").clicked() {
                    checked_targets.clear();
                }
            } else {
                ui.label(
                    RichText::new("点击目标名查看证据解释；勾选可发起自选检测。")
                        .size(11.5)
                        .color(p.text_secondary),
                );
            }
        });

        ui.separator();

        let mut user_grouped: BTreeMap<&str, Vec<&parallaxe_core::Target>> = BTreeMap::new();
        let mut grouped: BTreeMap<&str, Vec<&parallaxe_core::Target>> = BTreeMap::new();
        let filter_lower = tree_filter.trim().to_ascii_lowercase();
        for entry in registry.entries() {
            let disp_name = service_name(entry.id()).to_ascii_lowercase();
            let user_grp = registry.user_group_of(entry.id());
            if !filter_lower.is_empty()
                && !entry.raw.id.to_ascii_lowercase().contains(&filter_lower)
                && !disp_name.contains(&filter_lower)
                && !entry.raw.group.to_ascii_lowercase().contains(&filter_lower)
                && !entry
                    .raw
                    .family
                    .to_ascii_lowercase()
                    .contains(&filter_lower)
                && !user_grp.is_some_and(|g| g.to_ascii_lowercase().contains(&filter_lower))
            {
                continue;
            }
            if let Some(grp) = user_grp {
                user_grouped.entry(grp).or_default().push(entry);
            } else {
                grouped
                    .entry(entry.raw.family.as_str())
                    .or_default()
                    .push(entry);
            }
        }

        ScrollArea::vertical()
            .id_salt("catalog_drawer_tree_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (grp_name, items) in &user_grouped {
                    let header_title = format!("{grp_name} · {}", items.len());
                    egui::CollapsingHeader::new(
                        RichText::new(header_title)
                            .size(12.5)
                            .strong()
                            .color(p.accent),
                    )
                    .id_salt(format!("drawer_ugrp_{grp_name}"))
                    .default_open(true)
                    .show(ui, |ui| {
                        render_paged_group(
                            ui,
                            &format!("cat_page_ugrp_{grp_name}"),
                            registry,
                            state,
                            items,
                            &now_str,
                            checked_targets,
                            p,
                            locale,
                            show_tech,
                            actions,
                        );
                    });
                }

                for family in FAMILIES {
                    let Some(items) = grouped.get(family) else {
                        continue;
                    };
                    let header_title = if show_tech {
                        format!("{} ({}) · {}", family_label(family), family, items.len())
                    } else {
                        format!("{} · {}", family_label(family), items.len())
                    };
                    egui::CollapsingHeader::new(
                        RichText::new(header_title)
                            .size(12.5)
                            .strong()
                            .color(p.text_primary),
                    )
                    .id_salt(format!("drawer_fam_{family}"))
                    .default_open(
                        !filter_lower.is_empty() || family == "ai" || family == "identity",
                    )
                    .show(ui, |ui| {
                        render_paged_group(
                            ui,
                            &format!("cat_page_fam_{family}"),
                            registry,
                            state,
                            items,
                            &now_str,
                            checked_targets,
                            p,
                            locale,
                            show_tech,
                            actions,
                        );
                    });
                }
            });
    };

    let avail_w = ui.available_width();
    if avail_w >= 860.0 {
        // L8：桌面端双栏布局（左侧可分页目录树 + 右侧常驻「本次选集」摘要面板）
        let side_w = 276.0_f32;
        let main_w = (avail_w - side_w - SPACE_4).max(380.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_4;
            ui.allocate_ui_with_layout(
                vec2(main_w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(main_w);
                    draw_catalog_list(ui, checked_targets, tree_filter, actions);
                },
            );
            ui.allocate_ui_with_layout(
                vec2(side_w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(side_w);
                    draw_sidebar(ui, actions);
                },
            );
        });
    } else {
        draw_sidebar(ui, actions);
        ui.add_space(SPACE_3);
        draw_catalog_list(ui, checked_targets, tree_filter, actions);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_paged_group(
    ui: &mut Ui,
    page_key: &str,
    registry: &Registry,
    state: &AppState,
    items: &[&parallaxe_core::Target],
    now_str: &str,
    checked_targets: &mut BTreeSet<String>,
    p: Palette,
    locale: Locale,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    let mem_id = ui.make_persistent_id(page_key);
    let mut page: usize = ui.ctx().data(|d| d.get_temp(mem_id)).unwrap_or(0);
    let total_pages = items.len().div_ceil(CATALOG_GROUP_PAGE_SIZE).max(1);
    if page >= total_pages {
        page = total_pages - 1;
    }
    let start = page * CATALOG_GROUP_PAGE_SIZE;
    let slice = &items[start..(start + CATALOG_GROUP_PAGE_SIZE).min(items.len())];
    for target in slice {
        render_drawer_row(
            ui,
            registry,
            state,
            target,
            now_str,
            checked_targets,
            p,
            locale,
            show_tech,
            actions,
        );
    }
    if items.len() > CATALOG_GROUP_PAGE_SIZE {
        ui.add_space(SPACE_1);
        top_bar::render_pager(
            ui,
            p,
            &mut page,
            items.len(),
            CATALOG_GROUP_PAGE_SIZE,
            locale,
        );
        ui.ctx().data_mut(|d| d.insert_temp(mem_id, page));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_drawer_row(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    target: &parallaxe_core::Target,
    now_str: &str,
    checked_targets: &mut BTreeSet<String>,
    p: Palette,
    locale: Locale,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    let admission = registry.admission(target, false, now_str);
    let mut is_checked = checked_targets.contains(target.id());
    let is_selected = state.selected_target_id.as_deref() == Some(target.id());

    ui.horizontal(|ui| {
        if ui.checkbox(&mut is_checked, "").changed() {
            if is_checked {
                checked_targets.insert(target.id().to_string());
            } else {
                checked_targets.remove(target.id());
            }
        }
        paint_service_brand_icon(ui, target.id(), 20.0, p);
        if target.raw.protected {
            icon(ui, IconKind::Lock, 12.0, p.warning_fg);
        }
        let disp = if show_tech {
            target.id().to_string()
        } else {
            service_name(target.id()).to_string()
        };
        let label = RichText::new(disp).size(FONT_BODY).color(if is_selected {
            p.accent
        } else {
            p.text_primary
        });
        let resp = if show_tech {
            ui.selectable_label(is_selected, label)
                .on_hover_text(target.id())
        } else {
            ui.selectable_label(is_selected, label)
        };
        if registry.is_default_bundle_replacement(target.id()) {
            render_pill(
                ui,
                if registry.is_user_target_authorized(target.id()) {
                    "用户授权版 · 已授权"
                } else {
                    "用户授权版"
                },
                p.accent,
                p.accent_soft,
                p.accent,
            );
        }
        if resp.clicked() {
            actions.push(UiAction::SelectTarget(target.id().to_string()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // N13：目录详情只读弹窗入口
            if ui
                .small_button(
                    RichText::new(translate(locale, "gui.catalog.detail.btn", &[]))
                        .size(11.0)
                        .color(p.accent),
                )
                .clicked()
            {
                actions.push(UiAction::OpenTargetCatalogDetail(target.id().to_string()));
            }
            let (tag, col) = if admission.admitted {
                ("准入", p.ok_fg)
            } else {
                ("待准入", p.text_secondary)
            };
            ui.label(RichText::new(tag).size(10.5).color(col));
        });
    });
}

/// N13：目录详情只读弹窗（对齐原型 `staticTargetDialog()`，严格只展示 Registry 已有字段，不发包、不改判定）。
pub fn render_catalog_detail_modal(
    ctx: &egui::Context,
    registry: &Registry,
    target_id: &str,
    theme: ThemeMode,
    locale: Locale,
    actions: &mut Vec<UiAction>,
) {
    let Some(target) = registry.get(target_id) else {
        actions.push(UiAction::CloseTargetCatalogDetail);
        return;
    };
    let p = Palette::for_theme(theme);
    render_modal_scrim(ctx, "catalog_detail_scrim", p);
    let screen = ctx.screen_rect();
    let max_w = (screen.width() - 28.0).clamp(280.0, 560.0);
    let max_h = (screen.height() - 64.0).clamp(280.0, 620.0);
    let now_str = parallaxe_core::state::format_time(time::OffsetDateTime::now_utc());
    let admission = registry.admission(target, false, &now_str);
    let host = target.host();
    let svc_key = format!("svc:{}", target.id());
    let host_key = format!("host:{host}");
    let deps: Vec<_> = registry
        .dependencies
        .edges
        .iter()
        .filter(|e| {
            e.src == svc_key
                || e.dst == svc_key
                || (!host.is_empty() && (e.src == host_key || e.dst == host_key))
        })
        .collect();
    let elig_count = registry
        .eligibility
        .matching(target.id(), Some(&target.raw.family))
        .len();

    let mut keep_open = true;
    egui::Window::new(format!(
        "{} · {}",
        service_name(target.id()),
        translate(locale, "gui.catalog.detail.title", &[])
    ))
    .id(egui::Id::new("catalog_detail_modal"))
    .collapsible(false)
    .resizable(false)
    .open(&mut keep_open)
    .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
    .fixed_size(vec2(max_w, max_h))
    .frame(
        egui::Frame::window(&ctx.style())
            .fill(p.card)
            .stroke(egui::Stroke::new(1.0_f32, p.border))
            .rounding(egui::Rounding::same(RADIUS_LG))
            .inner_margin(egui::Margin::same(SPACE_4)),
    )
    .show(ctx, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            paint_service_brand_icon(ui, target.id(), 24.0, p);
            ui.label(
                RichText::new(service_name(target.id()))
                    .strong()
                    .size(FONT_TITLE)
                    .color(p.text_primary),
            );
            render_pill(
                ui,
                if target.raw.protected {
                    if locale == Locale::EnUs { "Protected" } else { "受保护" }
                } else if locale == Locale::EnUs {
                    "Dependency review"
                } else {
                    "按依赖审核"
                },
                if target.raw.protected { p.warning_fg } else { p.text_secondary },
                if target.raw.protected { p.warning_bg } else { p.card_alt },
                if target.raw.protected { p.warning_fg } else { p.border },
            );
            render_pill(
                ui,
                if admission.admitted {
                    if locale == Locale::EnUs { "Admitted" } else { "已准入" }
                } else if locale == Locale::EnUs {
                    "Not admitted"
                } else {
                    "待准入"
                },
                if admission.admitted { p.ok_fg } else { p.text_secondary },
                if admission.admitted { p.ok_bg } else { p.card_alt },
                if admission.admitted { p.ok_fg } else { p.border },
            );
        });

        ui.add_space(SPACE_2);

        ScrollArea::vertical()
            .id_salt("catalog_detail_scroll")
            .max_height((max_h - 110.0).max(160.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let lw = 112.0;
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Target ID" } else { "目标标识" },
                    lw,
                    target.id(),
                    true,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Group / Family" } else { "分组 / 族" },
                    lw,
                    &format!(
                        "{} ({} / {})",
                        family_label(&target.raw.family),
                        target.raw.group,
                        target.raw.family
                    ),
                    false,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Public URL" } else { "公开入口 URL" },
                    lw,
                    &target.raw.url,
                    true,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Host" } else { "域名主机" },
                    lw,
                    if host.is_empty() { "—" } else { &host },
                    true,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Surface" } else { "观测表面" },
                    lw,
                    &target.raw.surface,
                    false,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Bound readers" } else { "绑定信号规则" },
                    lw,
                    &if target.raw.signals.is_empty() {
                        "—".to_string()
                    } else {
                        target.raw.signals.join(", ")
                    },
                    true,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Redirect cap" } else { "最大跳转次数" },
                    lw,
                    &target.max_redirects().to_string(),
                    true,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Verification" } else { "目录核验" },
                    lw,
                    &target.raw.verification,
                    true,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Confidence" } else { "默认可信度" },
                    lw,
                    &format!("{:?} · {}", target.raw.confidence, target.raw.confidence_basis),
                    false,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Admission" } else { "准入状态" },
                    lw,
                    &format!(
                        "{} ({})",
                        if admission.admitted { "ADMITTED" } else { "SKIPPED" },
                        admission.reason.unwrap_or("OK")
                    ),
                    true,
                );
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs { "Eligibility notes" } else { "资格说明条数" },
                    lw,
                    &elig_count.to_string(),
                    true,
                );

                if !target.raw.failure.trim().is_empty() {
                    ui.add_space(SPACE_2);
                    render_admonition(ui, p.info_bg, p.info_fg, |ui| {
                        ui.label(
                            RichText::new(if locale == Locale::EnUs {
                                "Signal limitations"
                            } else {
                                "信号缺失与限制条件"
                            })
                            .strong()
                            .size(FONT_META)
                            .color(p.info_fg),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(&target.raw.failure)
                                    .size(FONT_META)
                                    .color(p.text_primary),
                            )
                            .wrap(),
                        );
                    });
                }

                ui.add_space(SPACE_2);
                subtle_well_frame(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(if locale == Locale::EnUs {
                            format!("Registered dependencies ({})", deps.len())
                        } else {
                            format!("已登记的依赖关系（{}）", deps.len())
                        })
                        .strong()
                        .size(FONT_META)
                        .color(p.text_secondary),
                    );
                    if deps.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(if locale == Locale::EnUs {
                                    "No explicit dependency edges registered; exclusivity remains unverified."
                                } else {
                                    "当前目录条目没有显式依赖边，专属性待证实。"
                                })
                                .size(FONT_META)
                                .color(p.text_muted),
                            )
                            .wrap(),
                        );
                    } else {
                        for edge in deps.iter().take(16) {
                            ui.label(
                                RichText::new(format!(
                                    "• {} -> {} [{}]",
                                    edge.src, edge.dst, edge.kind
                                ))
                                .monospace()
                                .size(11.0)
                                .color(p.text_primary),
                            );
                        }
                    }
                });
            });

        ui.add_space(SPACE_2);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if btn_outlined(
                ui,
                p,
                &translate(locale, "gui.guard.modal.close", &[]),
                true,
            )
            .clicked()
            {
                actions.push(UiAction::CloseTargetCatalogDetail);
            }
        });
    });
    if !keep_open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        actions.push(UiAction::CloseTargetCatalogDetail);
    }
}
