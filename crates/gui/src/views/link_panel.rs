//! 链路体检独立页（beta3 N3+N9a+N14：4 张链路事实卡 + DNS 解析示例只读卡 + 可搜索链路四列表格）。
//!
//! 严格红线：
//! - 默认零发包：所有数据直接投影自 `parallaxe_core::linkcheck` 与已有运行结果；
//! - N14「DNS 解析示例」明确标注「样例模拟 · 非真实请求 · 真实 DNS 0 次」，绝不发真实 DNS 包；
//! - 不改判定，不扫描端口（`port_scan = PROHIBITED`），不写系统代理/DNS/hosts。

use std::collections::BTreeSet;

use egui::{vec2, Align, Layout, Margin, RichText, Rounding, ScrollArea, Stroke, Ui};
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::linkcheck::{self, LinkReport};
use parallaxe_core::targets::{Registry, HARD_LIMITS};

use crate::brand_icons::paint_service_brand_icon;
use crate::icons::{icon, IconKind};
use crate::layout::{ActiveTab, ViewportTier};
use crate::state::AppState;
use crate::theme::{
    btn_outlined, btn_tonal, card_frame, kv_row, render_admonition, render_pill, spaced_columns,
    subtle_well_frame, Palette, ThemeMode, FONT_BODY, FONT_DISPLAY, FONT_META, FONT_TITLE,
    RADIUS_MD, SPACE_1, SPACE_2, SPACE_3, SPACE_4,
};
use crate::views::{service_matrix::service_name, top_bar, UiAction};

/// 链路体检独立页持久状态（搜索词、分页、N14 只读 DNS 示例展开开关）。
#[derive(Debug, Default)]
pub struct LinkViewState {
    pub query: String,
    pub page: usize,
    pub dns_sim_expanded: bool,
}

const LINK_PAGE_SIZE: usize = 25;

fn compute_readonly_link_report(
    registry: &Registry,
    state: &AppState,
    resolved_link_report: Option<&LinkReport>,
    show_ip: bool,
) -> LinkReport {
    if let Some(resolved) = resolved_link_report
        .filter(|r| r.source_run_id.as_deref() == state.active_run_id.as_deref())
    {
        return resolved.clone();
    }
    if let Some(run) = state.active_run() {
        if let Some(rep) = &run.report {
            return linkcheck::analyze_with_ip(registry, rep, rep.generated_at.clone(), show_ip);
        }
        if !run.selected_ids.is_empty() {
            return linkcheck::analyze_selection(
                registry,
                &run.selected_ids,
                parallaxe_core::state::format_time(time::OffsetDateTime::now_utc()),
            );
        }
    }
    let sample_ids: Vec<String> = registry
        .entries()
        .iter()
        .take(16)
        .map(|e| e.id().to_string())
        .collect();
    linkcheck::analyze_selection(
        registry,
        &sample_ids,
        parallaxe_core::state::format_time(time::OffsetDateTime::now_utc()),
    )
}

/// 渲染独立「链路体检」页面（4 张链路事实卡 + N14 只读 DNS 示例卡 + 可搜索四列只读表）。
#[allow(clippy::too_many_arguments)]
pub fn render(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    resolved_link_report: Option<&LinkReport>,
    show_ip: bool,
    ipv4_only: bool,
    routing_label: &str,
    theme: ThemeMode,
    tier: ViewportTier,
    view: &mut LinkViewState,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    let p = Palette::for_theme(theme);
    let locale = state.current_locale();
    let report = compute_readonly_link_report(registry, state, resolved_link_report, show_ip);

    // 1) 4 张链路事实卡（本地解析 / 代理入口或连接边缘 / HTTP 出口 / 地址族与脱敏）
    let resolved_rows = report
        .rows
        .iter()
        .filter(|r| r.resolver.status != "NOT_OBSERVED" && r.resolver.status != "UNOBSERVED")
        .count();
    let edge_observed = report
        .rows
        .iter()
        .filter(|r| r.destination.has_observation() || !r.connection_edge.attempts.is_empty())
        .count();
    let http_observed = report
        .rows
        .iter()
        .filter(|r| {
            r.http_egress.observed_country.is_some()
                || r.http_egress.status == "OBSERVED"
                || r.http_egress.status.contains("OK")
        })
        .count();
    let v4_ok = report
        .rows
        .iter()
        .filter(|r| r.address_family.v4 == "OK" || r.address_family.v4.contains("OK"))
        .count();
    let v6_obs = report
        .rows
        .iter()
        .filter(|r| {
            r.address_family.v6 != "UNTESTED"
                && r.address_family.v6 != "NOT_OBSERVED"
                && !r.address_family.v6.is_empty()
        })
        .count();
    let tun_hint = match report.local_path.via_tun {
        Some(true) => translate(locale, "gui.link.tun.yes", &[]),
        Some(false) => translate(locale, "gui.link.tun.no", &[]),
        None => translate(locale, "gui.link.tun.unknown", &[]),
    };

    let fact_cards = [
        (
            translate(locale, "gui.link.card.resolver", &[]),
            format!("{resolved_rows} / {}", report.rows.len()),
            if locale == Locale::EnUs {
                format!("DNS queries: {}", report.dns_query_count)
            } else {
                format!("DNS 查询次数：{}", report.dns_query_count)
            },
            IconKind::Search,
            p.accent,
        ),
        (
            translate(locale, "gui.link.card.edge", &[]),
            format!("{edge_observed} / {}", report.rows.len()),
            format!("{tun_hint} · {routing_label}"),
            IconKind::Link,
            p.info_fg,
        ),
        (
            translate(locale, "gui.link.card.egress", &[]),
            format!("{http_observed} / {}", report.rows.len()),
            if locale == Locale::EnUs {
                format!("HTTP reqs: {}", report.http_request_count)
            } else {
                format!("HTTP 请求：{}", report.http_request_count)
            },
            IconKind::Globe,
            p.ok_fg,
        ),
        (
            translate(locale, "gui.link.card.family", &[]),
            format!("v4 {v4_ok} · v6 {v6_obs}"),
            if show_ip {
                if locale == Locale::EnUs {
                    "IP visible (opt-in)".to_string()
                } else {
                    "已显式开启 IP 展示".to_string()
                }
            } else if locale == Locale::EnUs {
                "IP redacted by default".to_string()
            } else {
                "默认已脱敏隐藏 IP".to_string()
            },
            IconKind::Lock,
            p.warning_fg,
        ),
    ];

    let cols = if ui.available_width() < 680.0 { 2 } else { 4 };
    for (r_idx, chunk) in fact_cards.chunks(cols).enumerate() {
        if r_idx > 0 {
            ui.add_space(SPACE_3);
        }
        spaced_columns(ui, chunk.len(), SPACE_3, |col_ui, idx| {
            let (title, val, hint, ic, col) = &chunk[idx];
            card_frame(p).show(col_ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(84.0);
                ui.horizontal(|ui| {
                    icon(ui, *ic, 14.0, *col);
                    ui.label(RichText::new(title).size(FONT_META).color(p.text_secondary));
                });
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(val)
                        .monospace()
                        .strong()
                        .size(FONT_DISPLAY - 4.0)
                        .color(p.text_primary),
                );
                ui.add_space(SPACE_1);
                ui.add(
                    egui::Label::new(RichText::new(hint).size(FONT_META).color(p.text_muted))
                        .wrap(),
                );
            });
        });
    }

    ui.add_space(SPACE_3);

    // 2) N14：DNS 解析示例卡（明确标注样例模拟、非真实请求、零发包）
    render_dns_simulation_card(ui, &report, locale, p, view);

    ui.add_space(SPACE_3);

    // 3) 可搜索四列只读链路表格（复用 core LinkReport）
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_2);
            ui.label(
                RichText::new(translate(locale, "gui.link.title", &[]))
                    .strong()
                    .size(FONT_TITLE)
                    .color(p.text_primary),
            );
            let prev_q = view.query.clone();
            let q_w = if tier == ViewportTier::Narrow {
                ui.available_width().max(150.0)
            } else {
                240.0
            };
            ui.add(
                egui::TextEdit::singleline(&mut view.query)
                    .hint_text(translate(locale, "gui.link.search_hint", &[]))
                    .desired_width(q_w),
            );
            if view.query != prev_q {
                view.page = 0;
            }
            if !view.query.is_empty() && ui.small_button("×").clicked() {
                view.query.clear();
                view.page = 0;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                top_bar::run_picker_combo(ui, state, locale, "link_page_run_picker", actions);
            });
        });

        ui.add_space(SPACE_2);

        // 能力边界胶囊条
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            render_pill(
                ui,
                &translate(locale, "gui.link.cap.route", &[]),
                p.info_fg,
                p.info_bg,
                p.info_fg,
            );
            render_pill(
                ui,
                &translate(locale, "gui.link.cap.dns_compare", &[]),
                p.warning_fg,
                p.warning_bg,
                p.warning_fg,
            );
            render_pill(
                ui,
                &translate(locale, "gui.link.cap.dns_leak", &[]),
                p.text_secondary,
                p.card_alt,
                p.border,
            );
            render_pill(
                ui,
                &translate(locale, "gui.link.cap.quic", &[]),
                p.text_secondary,
                p.card_alt,
                p.border,
            );
            render_pill(
                ui,
                &translate(locale, "gui.link.cap.port_scan", &[]),
                p.danger_fg,
                p.danger_bg,
                p.danger_fg,
            );
        });

        ui.add_space(SPACE_3);

        let q = view.query.trim().to_ascii_lowercase();
        let filtered: Vec<&parallaxe_core::linkcheck::LinkRow> = report
            .rows
            .iter()
            .filter(|row| {
                if q.is_empty() {
                    return true;
                }
                let role = crate::views::service_matrix::peer_role_label(
                    row.destination.peer_role,
                    locale,
                    show_tech,
                )
                .to_ascii_lowercase();
                row.target.to_ascii_lowercase().contains(&q)
                    || service_name(&row.target).to_ascii_lowercase().contains(&q)
                    || row.host.to_ascii_lowercase().contains(&q)
                    || role.contains(&q)
                    || row.resolver.status.to_ascii_lowercase().contains(&q)
                    || row.http_egress.status.to_ascii_lowercase().contains(&q)
            })
            .collect();

        if filtered.is_empty() {
            subtle_well_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(if locale == Locale::EnUs {
                        "No link rows match your search."
                    } else {
                        "没有符合搜索条件的链路条目。"
                    })
                    .size(FONT_BODY)
                    .color(p.text_secondary),
                );
            });
        } else {
            let total_pages = filtered.len().div_ceil(LINK_PAGE_SIZE).max(1);
            if view.page >= total_pages {
                view.page = total_pages - 1;
            }
            let start = view.page * LINK_PAGE_SIZE;
            let slice = &filtered[start..(start + LINK_PAGE_SIZE).min(filtered.len())];

            if tier == ViewportTier::Narrow || ui.available_width() < 760.0 {
                for (idx, row) in slice.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(SPACE_2);
                    }
                    subtle_well_frame(p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            paint_service_brand_icon(ui, &row.target, 18.0, p);
                            if ui
                                .link(
                                    RichText::new(service_name(&row.target))
                                        .strong()
                                        .size(FONT_BODY)
                                        .color(p.text_primary),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::SelectTarget(row.target.clone()));
                                actions.push(UiAction::SwitchTab(ActiveTab::Services));
                            }
                            ui.label(
                                RichText::new(&row.host)
                                    .monospace()
                                    .size(FONT_META)
                                    .color(p.text_muted),
                            );
                        });
                        ui.add_space(SPACE_1);
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "DNS: {} (v4 {}, v6 {}) · Edge: {} · HTTP: {} ({}) · Dual: v4={} / v6={}",
                                    row.resolver.status,
                                    row.resolver.v4,
                                    row.resolver.v6,
                                    row.connection_edge.status,
                                    row.http_egress.status,
                                    row.http_egress.observed_country.as_deref().unwrap_or("—"),
                                    row.address_family.v4,
                                    row.address_family.v6,
                                ))
                                .size(FONT_META)
                                .color(p.text_secondary),
                            )
                            .wrap(),
                        );
                    });
                }
            } else {
                let avail_w = ui.available_width();
                let col_widths = [180.0_f32, 180.0, 210.0, 185.0, 185.0];
                let total_w: f32 = col_widths.iter().sum::<f32>() + SPACE_2 * 4.0 + SPACE_4;
                egui::Frame::none()
                    .fill(p.card)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .rounding(Rounding::same(RADIUS_MD))
                    .show(ui, |ui| {
                        ui.set_max_width(avail_w);
                        ScrollArea::horizontal()
                            .id_salt("link_page_table_hscroll")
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
                                                translate(locale, "gui.link.col.service", &[]),
                                                translate(locale, "gui.link.col.dns", &[]),
                                                translate(locale, "gui.link.col.edge", &[]),
                                                translate(locale, "gui.link.col.egress", &[]),
                                                translate(locale, "gui.link.col.dualstack", &[]),
                                            ];
                                            for (w, h) in col_widths.into_iter().zip(&headers) {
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

                                for (idx, row) in slice.iter().enumerate() {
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
                                                // 列 0：服务 + 主机
                                                ui.allocate_ui_with_layout(
                                                    vec2(col_widths[0], 0.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(col_widths[0]);
                                                        ui.horizontal(|ui| {
                                                            paint_service_brand_icon(
                                                                ui,
                                                                &row.target,
                                                                18.0,
                                                                p,
                                                            );
                                                            if ui
                                                                .link(
                                                                    RichText::new(service_name(
                                                                        &row.target,
                                                                    ))
                                                                    .strong()
                                                                    .size(FONT_BODY)
                                                                    .color(p.text_primary),
                                                                )
                                                                .clicked()
                                                            {
                                                                actions.push(
                                                                    UiAction::SelectTarget(
                                                                        row.target.clone(),
                                                                    ),
                                                                );
                                                                actions.push(UiAction::SwitchTab(
                                                                    ActiveTab::Services,
                                                                ));
                                                            }
                                                        });
                                                        ui.label(
                                                            RichText::new(&row.host)
                                                                .monospace()
                                                                .size(11.0)
                                                                .color(p.text_muted),
                                                        );
                                                    },
                                                );
                                                // 列 1：域名解析
                                                ui.allocate_ui_with_layout(
                                                    vec2(col_widths[1], 0.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(col_widths[1]);
                                                        link_status_pill(
                                                            ui,
                                                            &row.resolver.status,
                                                            p,
                                                        );
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "IPv4 {} · IPv6 {}",
                                                                row.resolver.v4, row.resolver.v6
                                                            ))
                                                            .size(FONT_META)
                                                            .color(p.text_secondary),
                                                        );
                                                        if show_ip
                                                            && !row.resolver.addresses.is_empty()
                                                        {
                                                            ui.label(
                                                                RichText::new(
                                                                    row.resolver
                                                                        .addresses
                                                                        .join(", "),
                                                                )
                                                                .monospace()
                                                                .size(11.0)
                                                                .color(p.text_primary),
                                                            );
                                                        }
                                                    },
                                                );
                                                // 列 2：实际连接边缘
                                                ui.allocate_ui_with_layout(
                                                    vec2(col_widths[2], 0.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(col_widths[2]);
                                                        link_status_pill(
                                                            ui,
                                                            &row.connection_edge.status,
                                                            p,
                                                        );
                                                        let fam = row
                                                            .connection_edge
                                                            .observed_family
                                                            .as_deref()
                                                            .unwrap_or("—");
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{fam} · {} tries",
                                                                row.connection_edge.attempts.len()
                                                            ))
                                                            .size(FONT_META)
                                                            .color(p.text_secondary),
                                                        );
                                                        if row.destination.has_observation() {
                                                            let role =
                                                                crate::views::service_matrix::peer_role_label(
                                                                    row.destination.peer_role,
                                                                    locale,
                                                                    show_tech,
                                                                );
                                                            let peer =
                                                                crate::views::service_matrix::format_peer_summary(
                                                                    &row.destination,
                                                                    locale,
                                                                    show_ip,
                                                                );
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "{role} · {peer}"
                                                                ))
                                                                .size(11.0)
                                                                .color(p.text_muted),
                                                            );
                                                        }
                                                    },
                                                );
                                                // 列 3：HTTP 出口
                                                ui.allocate_ui_with_layout(
                                                    vec2(col_widths[3], 0.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(col_widths[3]);
                                                        link_status_pill(
                                                            ui,
                                                            &row.http_egress.status,
                                                            p,
                                                        );
                                                        let country = row
                                                            .http_egress
                                                            .observed_country
                                                            .as_deref()
                                                            .unwrap_or("—");
                                                        ui.label(
                                                            RichText::new(country)
                                                                .monospace()
                                                                .strong()
                                                                .size(FONT_META)
                                                                .color(p.text_primary),
                                                        );
                                                    },
                                                );
                                                // 列 4：地址族
                                                ui.allocate_ui_with_layout(
                                                    vec2(col_widths[4], 0.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(col_widths[4]);
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "IPv4: {} · IPv6: {}",
                                                                row.address_family.v4,
                                                                row.address_family.v6
                                                            ))
                                                            .size(FONT_META)
                                                            .color(p.text_primary),
                                                        );
                                                        if row.address_family.fallback {
                                                            render_pill(
                                                                ui,
                                                                if locale == Locale::EnUs {
                                                                    "v6->v4 fallback"
                                                                } else {
                                                                    "触发 v6 回退"
                                                                },
                                                                p.warning_fg,
                                                                p.warning_bg,
                                                                p.warning_fg,
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                }
                            });
                    });
            }

            if filtered.len() > LINK_PAGE_SIZE {
                ui.add_space(SPACE_2);
                top_bar::render_pager(
                    ui,
                    p,
                    &mut view.page,
                    filtered.len(),
                    LINK_PAGE_SIZE,
                    locale,
                );
            }
        }
    });

    ui.add_space(SPACE_3);

    // 4) 底部双栈调度与接口上下文只读说明卡
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if locale == Locale::EnUs {
                    "Dual Stack & Pacing Context"
                } else {
                    "双栈与调度只读上下文"
                })
                .strong()
                .size(FONT_TITLE)
                .color(p.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if btn_outlined(
                    ui,
                    p,
                    &translate(locale, "gui.overview.settings.advanced_link", &[]),
                    true,
                )
                .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Settings));
                }
            });
        });
        ui.add_space(SPACE_2);
        kv_row(
            ui,
            p,
            if locale == Locale::EnUs {
                "Address mode"
            } else {
                "地址族模式"
            },
            110.0,
            if ipv4_only { "IPv4" } else { "IPv4 / IPv6" },
            true,
        );
        kv_row(
            ui,
            p,
            if locale == Locale::EnUs {
                "v6 fallback"
            } else {
                "IPv6 回退时限"
            },
            110.0,
            &format!("{} ms", HARD_LIMITS.v6_fallback_after_ms),
            true,
        );
        kv_row(
            ui,
            p,
            if locale == Locale::EnUs {
                "Routing"
            } else {
                "当前路径设置"
            },
            110.0,
            routing_label,
            false,
        );
        kv_row(
            ui,
            p,
            if locale == Locale::EnUs {
                "Interface"
            } else {
                "本机接口"
            },
            110.0,
            report.local_path.interface_alias.as_deref().unwrap_or("—"),
            false,
        );
    });
}

/// N14：只读 DNS 解析示例卡（复用已有 link 数据，严格零发包）。
fn render_dns_simulation_card(
    ui: &mut Ui,
    report: &LinkReport,
    locale: Locale,
    p: Palette,
    view: &mut LinkViewState,
) {
    let unique_hosts: BTreeSet<&str> = report
        .rows
        .iter()
        .map(|r| r.host.as_str())
        .filter(|h| !h.is_empty())
        .collect();
    let v4_records: u64 = report.rows.iter().map(|r| r.resolver.v4).sum();
    let v6_records: u64 = report.rows.iter().map(|r| r.resolver.v6).sum();
    let sample_status = if report.dns_query_count > 0 {
        if locale == Locale::EnUs {
            "Projected from existing resolver ledger"
        } else {
            "复用已有解析记录投影"
        }
    } else if locale == Locale::EnUs {
        "Synthetic sample (0 live DNS calls)"
    } else {
        "只读样例投影（0 次真实 DNS 请求）"
    };

    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            icon(ui, IconKind::Spark, 15.0, p.accent);
            ui.label(
                RichText::new(translate(locale, "gui.link.dns_sim.title", &[]))
                    .strong()
                    .size(FONT_TITLE)
                    .color(p.text_primary),
            );
            render_pill(
                ui,
                &translate(locale, "gui.link.dns_sim.badge", &[]),
                p.info_fg,
                p.info_bg,
                p.info_fg,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let btn_lbl = if view.dns_sim_expanded {
                    translate(locale, "gui.link.dns_sim.btn_hide", &[])
                } else {
                    translate(locale, "gui.link.dns_sim.btn_show", &[])
                };
                if btn_tonal(ui, p, &btn_lbl, true).clicked() {
                    view.dns_sim_expanded = !view.dns_sim_expanded;
                }
            });
        });

        ui.add_space(SPACE_1);
        ui.add(
            egui::Label::new(
                RichText::new(translate(locale, "gui.link.dns_sim.desc", &[]))
                    .size(FONT_META)
                    .color(p.text_secondary),
            )
            .wrap(),
        );

        ui.add_space(SPACE_2);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            render_pill(
                ui,
                &format!(
                    "{}: {}",
                    if locale == Locale::EnUs {
                        "Catalog hosts"
                    } else {
                        "去重目录主机"
                    },
                    unique_hosts.len()
                ),
                p.text_primary,
                p.card_alt,
                p.border,
            );
            render_pill(
                ui,
                &format!(
                    "{}: {}",
                    if locale == Locale::EnUs {
                        "Live DNS queries"
                    } else {
                        "真实 DNS 次数"
                    },
                    report.dns_query_count
                ),
                p.ok_fg,
                p.ok_bg,
                p.ok_fg,
            );
            render_pill(
                ui,
                &format!("IPv4: {v4_records} · IPv6: {v6_records}"),
                p.accent,
                p.accent_soft,
                p.accent,
            );
            render_pill(
                ui,
                sample_status,
                p.text_secondary,
                p.card_alt,
                p.border_subtle,
            );
        });

        if view.dns_sim_expanded {
            ui.add_space(SPACE_2);
            render_admonition(ui, p.card_alt, p.border, |ui| {
                for row in report.rows.iter().take(10) {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = SPACE_2;
                        ui.label(
                            RichText::new(&row.host)
                                .monospace()
                                .strong()
                                .size(FONT_META)
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new(format!(
                                "· v4={} · v6={} · status={} · [SAMPLE/READ-ONLY]",
                                row.resolver.v4, row.resolver.v6, row.resolver.status
                            ))
                            .monospace()
                            .size(11.0)
                            .color(p.text_secondary),
                        );
                    });
                }
            });
        }
    });
}

fn link_status_pill(ui: &mut Ui, status: &str, p: Palette) {
    let (fg, bg) = match status {
        "OBSERVED" | "RESOLVED" | "OK" => (p.ok_fg, p.ok_bg),
        "MISMATCH" | "FAILED" | "ERROR" => (p.danger_fg, p.danger_bg),
        "PARTIAL" | "FALLBACK" => (p.warning_fg, p.warning_bg),
        _ => (p.text_secondary, p.card_alt),
    };
    render_pill(ui, status, fg, bg, fg);
}
