//! Agent 与 CLI 独立页（beta3 N3+N9b：4 子页签 + 会话状态卡 + 只读协议示例回执 + CLI 静态手册 + 协议边界卡）。
//!
//! 严格红线：
//! - 仅只读展示 core / GUI 真实状态（如 `READY_CONFIRMED` / `AUTONOMOUS_ACTIVE` / `REVOKED_BY_AI`）与协议边界；
//! - **不新增任何发包能力**：模拟请求与回执仅作只读协议结构演示，显式标注 `live_network_requests: 0`；
//! - 离线自检按钮复用既有离线 `UiAction::RunSelftest`（零网络请求）。

use egui::{vec2, Align, Layout, RichText, ScrollArea, Ui};
use parallaxe_core::ai_bridge::{MAX_BATCH_SIZE, MAX_TARGETS, MIN_INTERVAL_MS};
use parallaxe_core::contracts::ORIGIN_AGENT_AUTONOMOUS;
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::targets::Registry;

use crate::icons::{icon_tile, IconKind};
use crate::layout::ActiveTab;
use crate::state::AppState;
use crate::theme::{
    btn_outlined, btn_tonal, card_frame, kv_row, render_admonition, render_pill, spaced_columns,
    subtle_well_frame, Palette, ThemeMode, FONT_BODY, FONT_META, FONT_TITLE, SPACE_1, SPACE_2,
    SPACE_3, SPACE_4,
};
use crate::views::ai_debug_panel::{AiBridgeView, AiDebugState};
use crate::views::UiAction;

/// Agent 与 CLI 页 4 个子页签（对齐原型 `agentPage()`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentSubTab {
    #[default]
    Session,
    Tools,
    Cli,
    QuickGuide,
}

/// Agent 与 CLI 页持久状态（纯 UI 选择与静态预览状态，零网络）。
#[derive(Debug)]
pub struct AgentViewState {
    pub tab: AgentSubTab,
    pub selected_op: usize,
    pub selected_cli: usize,
    pub preview_receipt_visible: bool,
    pub copied_notice: Option<String>,
}

impl Default for AgentViewState {
    fn default() -> Self {
        Self {
            tab: AgentSubTab::Session,
            selected_op: 0,
            selected_cli: 0,
            preview_receipt_visible: true,
            copied_notice: None,
        }
    }
}

const AGENT_OPS: [(&str, &str, &str); 13] = [
    (
        "list_targets",
        "列出内置目录目标与协议能力",
        "List catalog targets & protocol capabilities",
    ),
    (
        "load_profile",
        "读取预设检测范围与硬预算上限",
        "Inspect preset profile & hard budget limits",
    ),
    (
        "check",
        "仅输出只读预检计划（零自动发包）",
        "Read-only preflight plan (0 live requests)",
    ),
    (
        "explain",
        "查询单目标观测证据与归因层",
        "Inspect evidence & attribution layers",
    ),
    (
        "selftest",
        "执行 28 项离线核心契约自检",
        "Run 28 offline core contract self-tests",
    ),
    (
        "guard_plan",
        "计算只读依赖影响闭包与拒绝理由",
        "Compute read-only Guard impact closure",
    ),
    (
        "export_report",
        "按同源契约导出脱敏报告",
        "Export redacted report from core schema",
    ),
    ("cancel", "取消当前活动运行", "Cancel active run"),
    (
        "isolate",
        "检查是否存在独立隔离路径（只读）",
        "Inspect isolated route availability (read-only)",
    ),
    (
        "ai_status",
        "查询 GUI 授权桥与自主开关投影",
        "Read GUI bridge & autonomous switch projection",
    ),
    (
        "ai_request_check",
        "提交路径 A 一次性待审批检测请求",
        "Submit Path A one-shot consent request",
    ),
    (
        "ai_request_status",
        "查询一次性请求审批与脱敏结果状态",
        "Poll request approval & redacted receipt",
    ),
    (
        "ai_autonomous",
        "AI 主动关闭自主模式（只能关、不能开）",
        "AI self-revoke autonomous mode (disable only)",
    ),
];

const CLI_MANUAL: [(&str, &str, &str, &str); 9] = [
    (
        "check --plan",
        "只读预检检测范围与预算（零发包）",
        "Read-only scope & budget preflight (0 packets)",
        "parallaxe check --profile simple --plan --format json",
    ),
    (
        "fixture",
        "离线回放内置固定样例并输出 9 态判定",
        "Replay built-in offline fixture with 9-state verdict",
        "parallaxe fixture --id gemini-positive --format json",
    ),
    (
        "link",
        "只读投影链路四列体检视图（默认脱敏）",
        "Read-only 4-column link diagnostics (redacted)",
        "parallaxe link --profile simple --format json",
    ),
    (
        "catalog",
        "列出目标目录、分组与保护标记",
        "List catalog targets, groups & protection flags",
        "parallaxe catalog --group google.ai --format json",
    ),
    (
        "guard",
        "预演屏蔽某服务的影响闭包与安全审计",
        "Preview Guard dependency closure & safety audit",
        "parallaxe guard plan --target google.books --format json",
    ),
    (
        "rules",
        "导出不污染式代理规则（rule-provider）",
        "Export non-polluting rule-provider rules",
        "parallaxe guard export --target google.books --format clash",
    ),
    (
        "info",
        "查看版本标签、构建提交与发行/源码模式",
        "Inspect release tag, build commit & build mode",
        "parallaxe info --format json",
    ),
    (
        "test",
        "运行核心离线自检套件（零网络请求）",
        "Run core offline self-test suite (0 network)",
        "parallaxe test --suite default --format json",
    ),
    (
        "agent --stdio",
        "启动 NDJSON 协议桥（v2 · 13 项白名单操作）",
        "Start NDJSON protocol bridge (v2 · 13 allowlisted ops)",
        "parallaxe agent --stdio",
    ),
];

/// 渲染独立「Agent 与 CLI」页面。
#[allow(clippy::too_many_arguments)]
pub fn render(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    ai: &AiDebugState,
    bridge: Option<AiBridgeView<'_>>,
    theme: ThemeMode,
    view: &mut AgentViewState,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    let p = Palette::for_theme(theme);
    let locale = state.current_locale();

    // 顶部 4 子页签分段条
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            for (tab, key) in [
                (AgentSubTab::Session, "gui.agent.tab.session"),
                (AgentSubTab::Tools, "gui.agent.tab.tools"),
                (AgentSubTab::Cli, "gui.agent.tab.cli"),
                (AgentSubTab::QuickGuide, "gui.agent.tab.quick"),
            ] {
                if ui
                    .selectable_label(view.tab == tab, translate(locale, key, &[]))
                    .clicked()
                {
                    view.tab = tab;
                    view.copied_notice = None;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                render_pill(
                    ui,
                    &translate(locale, "gui.agent.sim.readonly_badge", &[]),
                    p.info_fg,
                    p.info_bg,
                    p.info_fg,
                );
            });
        });
    });

    ui.add_space(SPACE_3);

    match view.tab {
        AgentSubTab::Session => {
            render_session_tab(ui, registry, ai, bridge, locale, p, show_tech, actions)
        }
        AgentSubTab::Tools => render_tools_tab(ui, registry, state, ai, bridge, locale, p, view),
        AgentSubTab::Cli => render_cli_tab(ui, registry, ai, bridge, locale, p, view),
        AgentSubTab::QuickGuide => render_quick_guide_tab(ui, locale, p, actions),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_session_tab(
    ui: &mut Ui,
    registry: &Registry,
    ai: &AiDebugState,
    bridge: Option<AiBridgeView<'_>>,
    locale: Locale,
    p: Palette,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    // 核心真实会话状态码（零编造）
    let (status_code, status_fg, status_bg) = if bridge.is_none() {
        ("UNAVAILABLE_ON_MOBILE", p.text_secondary, p.card_alt)
    } else if ai.autonomous_enabled {
        ("AUTONOMOUS_ACTIVE", p.warning_fg, p.warning_bg)
    } else if ai.revoked_by_ai {
        ("REVOKED_BY_AI", p.ok_fg, p.ok_bg)
    } else {
        ("READY_CONFIRMED", p.ok_fg, p.ok_bg)
    };

    let draw_status = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                icon_tile(ui, IconKind::Terminal, 26.0, p.accent, p.accent_soft);
                ui.label(
                    RichText::new(if locale == Locale::EnUs {
                        "Bridge & Session State"
                    } else {
                        "授权桥与会话状态"
                    })
                    .strong()
                    .size(FONT_TITLE)
                    .color(p.text_primary),
                );
                render_pill(ui, status_code, status_fg, status_bg, status_fg);
            });
            ui.add_space(SPACE_2);
            kv_row(
                ui,
                p,
                if locale == Locale::EnUs {
                    "Session mode"
                } else {
                    "当前授权路径"
                },
                124.0,
                if ai.autonomous_enabled {
                    if locale == Locale::EnUs {
                        "Path B · Session autonomous (in-memory only)"
                    } else {
                        "路径 B · 本会话自主模式（仅内存不落盘）"
                    }
                } else if locale == Locale::EnUs {
                    "Path A · Explicit F3 user confirmation (default)"
                } else {
                    "路径 A · 默认逐次 F3 人工确认"
                },
                false,
            );
            kv_row(
                ui,
                p,
                if locale == Locale::EnUs {
                    "Build / catalog"
                } else {
                    "模式 / 目录"
                },
                124.0,
                &format!(
                    "{} · {} targets",
                    if registry.distribution_mode() {
                        "distribution"
                    } else {
                        "source-zero-packet"
                    },
                    registry.catalog_size()
                ),
                true,
            );
            kv_row(
                ui,
                p,
                if locale == Locale::EnUs {
                    "Autonomous runs"
                } else {
                    "本会话自主运行"
                },
                124.0,
                &format!(
                    "runs={} · exports={}",
                    ai.autonomous_runs, ai.autonomous_exports
                ),
                true,
            );
            kv_row(
                ui,
                p,
                if locale == Locale::EnUs {
                    "Pending F3"
                } else {
                    "待审批 F3 请求"
                },
                124.0,
                ai.pending_f3_request
                    .as_ref()
                    .map(|r| r.request_id.as_str())
                    .unwrap_or("NONE"),
                true,
            );
            if let Some(b) = bridge {
                kv_row(
                    ui,
                    p,
                    if locale == Locale::EnUs {
                        "User targets"
                    } else {
                        "已导入用户目标"
                    },
                    124.0,
                    &b.imported_targets.to_string(),
                    true,
                );
                if show_tech {
                    if let Some(dir) = b.bridge_dir {
                        kv_row(ui, p, "bridge_dir", 124.0, dir, true);
                    }
                }
                if let Some(err) = b.last_error {
                    ui.add_space(SPACE_1);
                    ui.label(RichText::new(err).size(FONT_META).color(p.danger_fg));
                }
            }
            ui.add_space(SPACE_3);
            ui.horizontal_wrapped(|ui| {
                if btn_tonal(ui, p, &translate(locale, "gui.nav.settings", &[]), true).clicked() {
                    actions.push(UiAction::SwitchTab(ActiveTab::Settings));
                }
                if ai.pending_f3_request.is_some()
                    && btn_outlined(
                        ui,
                        p,
                        if locale == Locale::EnUs {
                            "Review pending F3"
                        } else {
                            "核对 F3 授权请求"
                        },
                        true,
                    )
                    .clicked()
                {
                    actions.push(UiAction::OpenAiF3AuthModal);
                }
            });
        });
    };

    let draw_boundary = |ui: &mut Ui| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                icon_tile(ui, IconKind::Guard, 26.0, p.info_fg, p.info_bg);
                ui.label(
                    RichText::new(translate(locale, "gui.agent.boundary.title", &[]))
                        .strong()
                        .size(FONT_TITLE)
                        .color(p.text_primary),
                );
            });
            ui.add_space(SPACE_2);
            kv_row(ui, p, "transport", 124.0, "stdio NDJSON (protocol v2)", true);
            kv_row(ui, p, "max_active_runs", 124.0, "1 (no listening socket)", true);
            kv_row(
                ui,
                p,
                "QoS floor",
                124.0,
                &format!(
                    ">= {MIN_INTERVAL_MS} ms · batch <= {MAX_BATCH_SIZE} · targets <= {MAX_TARGETS}"
                ),
                true,
            );
            kv_row(ui, p, "origin tag", 124.0, ORIGIN_AGENT_AUTONOMOUS, true);
            kv_row(
                ui,
                p,
                "hard limits",
                124.0,
                "no shell · no arbitrary URL · applied=false · redacted reports",
                true,
            );
            ui.add_space(SPACE_2);
            render_admonition(ui, p.info_bg, p.info_fg, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(if locale == Locale::EnUs {
                            "This view is strictly read-only. Agent can self-revoke autonomous mode, but can never enable it or bypass GUI F3 consent."
                        } else {
                            "本页仅作只读状态与边界展示，不新增发包通道；Agent 可随时自主关闭自主检测，但永远不能自行开启或绕过 GUI F3 确认。"
                        })
                        .size(FONT_META)
                        .color(p.text_primary),
                    )
                    .wrap(),
                );
            });
        });
    };

    if ui.available_width() >= 860.0 {
        spaced_columns(ui, 2, SPACE_4, |col_ui, idx| {
            if idx == 0 {
                draw_status(col_ui, actions);
            } else {
                draw_boundary(col_ui);
            }
        });
    } else {
        draw_status(ui, actions);
        ui.add_space(SPACE_3);
        draw_boundary(ui);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tools_tab(
    ui: &mut Ui,
    registry: &Registry,
    state: &AppState,
    ai: &AiDebugState,
    bridge: Option<AiBridgeView<'_>>,
    locale: Locale,
    p: Palette,
    view: &mut AgentViewState,
) {
    if view.selected_op >= AGENT_OPS.len() {
        view.selected_op = 0;
    }
    let (op_name, zh_desc, en_desc) = AGENT_OPS[view.selected_op];
    let run_id = state.active_run_id.as_deref().unwrap_or("run-demo-01");
    let req_json = serde_json::json!({
        "schema": "parallaxe.agent/v1",
        "id": "readonly-preview-1",
        "op": op_name,
        "args": match op_name {
            "load_profile" | "check" | "ai_request_check" => serde_json::json!({ "profile": "simple" }),
            "explain" => serde_json::json!({ "run_id": run_id, "target": "google.gemini" }),
            "guard_plan" => serde_json::json!({ "source_run_id": run_id, "targets": ["google.books"] }),
            "export_report" => serde_json::json!({ "run_id": run_id, "format": "json" }),
            "ai_autonomous" => serde_json::json!({ "enabled": false }),
            "selftest" => serde_json::json!({ "suite": "default" }),
            _ => serde_json::json!({}),
        }
    });
    let receipt_json = serde_json::json!({
        "schema": "parallaxe.agent/v1",
        "id": "readonly-preview-1",
        "op": op_name,
        "ok": true,
        "readonly_sample": true,
        "live_network_requests": 0,
        "data": {
            "protocol_version": 2,
            "catalog_size": registry.catalog_size(),
            "autonomous_enabled": ai.autonomous_enabled,
            "bridge_available": bridge.is_some(),
            "applied": false,
            "rules_written": 0
        }
    });
    let req_text = serde_json::to_string_pretty(&req_json).unwrap_or_default();
    let receipt_text = serde_json::to_string_pretty(&receipt_json).unwrap_or_default();

    let draw_left = |ui: &mut Ui, view: &mut AgentViewState| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(if locale == Locale::EnUs {
                    "13 Allowlisted Operations (Read-Only Demo)"
                } else {
                    "13 项白名单协议操作（只读演示）"
                })
                .strong()
                .size(FONT_TITLE)
                .color(p.text_primary),
            );
            ui.add_space(SPACE_2);
            let cur_lbl = format!(
                "{op_name} · {}",
                if locale == Locale::EnUs {
                    en_desc
                } else {
                    zh_desc
                }
            );
            egui::ComboBox::from_id_salt("agent_op_selector")
                .selected_text(cur_lbl)
                .width(ui.available_width().min(420.0))
                .show_ui(ui, |ui| {
                    for (idx, (op, zh, en)) in AGENT_OPS.iter().enumerate() {
                        let lbl =
                            format!("{op} · {}", if locale == Locale::EnUs { en } else { zh });
                        ui.selectable_value(&mut view.selected_op, idx, lbl);
                    }
                });
            ui.add_space(SPACE_2);
            subtle_well_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::horizontal()
                    .id_salt("agent_req_json_hscroll")
                    .show(ui, |ui| {
                        ui.monospace(&req_text);
                    });
            });
            ui.add_space(SPACE_2);
            ui.horizontal_wrapped(|ui| {
                if btn_tonal(
                    ui,
                    p,
                    &translate(locale, "gui.agent.btn.copy_request", &[]),
                    true,
                )
                .clicked()
                {
                    ui.ctx().copy_text(req_text.clone());
                    view.copied_notice = Some(if locale == Locale::EnUs {
                        "Request JSON copied.".to_string()
                    } else {
                        "已复制请求 JSON。".to_string()
                    });
                }
                if btn_outlined(
                    ui,
                    p,
                    if view.preview_receipt_visible {
                        if locale == Locale::EnUs {
                            "Hide sample receipt"
                        } else {
                            "隐藏样例回执"
                        }
                    } else if locale == Locale::EnUs {
                        "Show sample receipt"
                    } else {
                        "查看样例回执"
                    },
                    true,
                )
                .clicked()
                {
                    view.preview_receipt_visible = !view.preview_receipt_visible;
                }
            });
            if let Some(msg) = &view.copied_notice {
                ui.add_space(SPACE_1);
                ui.label(RichText::new(msg).size(FONT_META).color(p.ok_fg));
            }
        });
    };

    let draw_right = |ui: &mut Ui, show_receipt: bool| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(if locale == Locale::EnUs {
                        "Read-Only Receipt Preview"
                    } else {
                        "只读模拟回执预览"
                    })
                    .strong()
                    .size(FONT_TITLE)
                    .color(p.text_primary),
                );
                render_pill(
                    ui,
                    &translate(locale, "gui.agent.sim.readonly_badge", &[]),
                    p.info_fg,
                    p.info_bg,
                    p.info_fg,
                );
            });
            ui.add_space(SPACE_2);
            if show_receipt {
                subtle_well_frame(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::horizontal()
                        .id_salt("agent_receipt_json_hscroll")
                        .show(ui, |ui| {
                            ui.monospace(&receipt_text);
                        });
                });
            } else {
                ui.label(
                    RichText::new(if locale == Locale::EnUs {
                        "Receipt preview hidden. No network request is issued."
                    } else {
                        "样例回执已收起；本面板仅做协议格式预览，不发起任何真实请求。"
                    })
                    .size(FONT_META)
                    .color(p.text_muted),
                );
            }
        });
    };

    if ui.available_width() >= 860.0 {
        let show_receipt = view.preview_receipt_visible;
        spaced_columns(ui, 2, SPACE_4, |col_ui, idx| {
            if idx == 0 {
                draw_left(col_ui, view);
            } else {
                draw_right(col_ui, show_receipt);
            }
        });
    } else {
        draw_left(ui, view);
        ui.add_space(SPACE_3);
        draw_right(ui, view.preview_receipt_visible);
    }
}

fn render_cli_tab(
    ui: &mut Ui,
    registry: &Registry,
    ai: &AiDebugState,
    bridge: Option<AiBridgeView<'_>>,
    locale: Locale,
    p: Palette,
    view: &mut AgentViewState,
) {
    if view.selected_cli >= CLI_MANUAL.len() {
        view.selected_cli = 0;
    }
    let (cmd_id, zh_desc, en_desc, cmd_line) = CLI_MANUAL[view.selected_cli];
    let sample_out = serde_json::json!({
        "command": cmd_id,
        "readonly_reference": true,
        "release_tag": parallaxe_core::RELEASE_TAG,
        "build_commit": parallaxe_core::BUILD_COMMIT,
        "catalog_size": registry.catalog_size(),
        "distribution_mode": registry.distribution_mode(),
        "autonomous_enabled": ai.autonomous_enabled,
        "bridge_available": bridge.is_some(),
        "live_network_requests": 0
    });
    let out_text = serde_json::to_string_pretty(&sample_out).unwrap_or_default();

    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(if locale == Locale::EnUs {
                "CLI Command Index (Static Reference)"
            } else {
                "CLI 命令静态手册"
            })
            .strong()
            .size(FONT_TITLE)
            .color(p.text_primary),
        );
        ui.add_space(SPACE_2);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            for (idx, (id, _, _, _)) in CLI_MANUAL.iter().enumerate() {
                if ui.selectable_label(view.selected_cli == idx, *id).clicked() {
                    view.selected_cli = idx;
                    view.copied_notice = None;
                }
            }
        });
        ui.add_space(SPACE_2);
        ui.label(
            RichText::new(if locale == Locale::EnUs {
                en_desc
            } else {
                zh_desc
            })
            .size(FONT_BODY)
            .color(p.text_secondary),
        );
        ui.add_space(SPACE_2);
        subtle_well_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::horizontal()
                .id_salt("cli_cmd_hscroll")
                .show(ui, |ui| {
                    ui.monospace(cmd_line);
                });
        });
        ui.add_space(SPACE_2);
        ui.horizontal_wrapped(|ui| {
            if btn_tonal(
                ui,
                p,
                &translate(locale, "gui.agent.btn.copy_cli", &[]),
                true,
            )
            .clicked()
            {
                ui.ctx().copy_text(cmd_line.to_string());
                view.copied_notice = Some(if locale == Locale::EnUs {
                    "CLI command copied.".to_string()
                } else {
                    "已复制 CLI 参考命令。".to_string()
                });
            }
            if let Some(msg) = &view.copied_notice {
                ui.label(RichText::new(msg).size(FONT_META).color(p.ok_fg));
            }
        });
        ui.add_space(SPACE_3);
        ui.label(
            RichText::new(if locale == Locale::EnUs {
                "Sample Output Structure"
            } else {
                "协议输出结构示例（只读）"
            })
            .strong()
            .size(FONT_META)
            .color(p.text_secondary),
        );
        ui.add_space(SPACE_1);
        subtle_well_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::horizontal()
                .id_salt("cli_sample_out_hscroll")
                .show(ui, |ui| {
                    ui.monospace(&out_text);
                });
        });
    });
}

fn render_quick_guide_tab(ui: &mut Ui, locale: Locale, p: Palette, actions: &mut Vec<UiAction>) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(if locale == Locale::EnUs {
                "Shortcuts & Offline Verification"
            } else {
                "快速操作与离线自检说明"
            })
            .strong()
            .size(FONT_TITLE)
            .color(p.text_primary),
        );
        ui.add_space(SPACE_2);
        kv_row(
            ui,
            p,
            "Ctrl / Cmd + K",
            124.0,
            if locale == Locale::EnUs {
                "Open Quick Find (pages, services, domains & groups)"
            } else {
                "打开快速跳转（支持搜索功能、服务名、域名与分组）"
            },
            false,
        );
        kv_row(
            ui,
            p,
            "F3",
            124.0,
            if locale == Locale::EnUs {
                "Review pending Path A one-shot Agent consent request"
            } else {
                "核对待审批的路径 A 一次性 AI 检测授权请求"
            },
            false,
        );
        kv_row(
            ui,
            p,
            "Esc",
            124.0,
            if locale == Locale::EnUs {
                "Close active modal, finder, or detail drawer"
            } else {
                "关闭当前弹窗、快速查找或侧边详情面板"
            },
            false,
        );
        ui.add_space(SPACE_3);
        ui.horizontal_wrapped(|ui| {
            if btn_tonal(
                ui,
                p,
                &translate(locale, "gui.agent.btn.run_selftest", &[]),
                true,
            )
            .clicked()
            {
                actions.push(UiAction::RunSelftest);
            }
            if btn_outlined(ui, p, &translate(locale, "gui.nav.guide", &[]), true).clicked() {
                actions.push(UiAction::SwitchTab(ActiveTab::Guide));
            }
        });
    });
}
