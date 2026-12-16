//! 开发参考独立页（beta3 N3c：构建基线、五条保留红线、界面能力对照与离线演示入口）。
//!
//! 纯只读静态参考视图：不引入网络请求，不改变任何核心判定逻辑。

use egui::{vec2, RichText, Ui};
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::targets::Registry;

use crate::commands::OfflineScenario;
use crate::icons::{icon_tile, IconKind};
use crate::layout::ActiveTab;
use crate::theme::{
    btn_outlined, btn_tonal, card_frame, kv_row, render_pill, spaced_columns, subtle_well_frame,
    Palette, ThemeMode, FONT_BODY, FONT_META, FONT_TITLE, SPACE_1, SPACE_2, SPACE_3, SPACE_4,
};
use crate::views::UiAction;

/// 渲染独立「开发参考」只读页面。
pub fn render(
    ui: &mut Ui,
    registry: &Registry,
    theme: ThemeMode,
    locale: Locale,
    actions: &mut Vec<UiAction>,
) {
    let p = Palette::for_theme(theme);

    let draw_baseline = |ui: &mut Ui| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                icon_tile(ui, IconKind::Book, 26.0, p.accent, p.accent_soft);
                ui.label(
                    RichText::new(translate(locale, "gui.guide.baseline", &[]))
                        .strong()
                        .size(FONT_TITLE)
                        .color(p.text_primary),
                );
            });
            ui.add_space(SPACE_2);
            kv_row(
                ui,
                p,
                "Release Tag",
                124.0,
                parallaxe_core::RELEASE_TAG,
                true,
            );
            kv_row(
                ui,
                p,
                "Build Commit",
                124.0,
                parallaxe_core::BUILD_COMMIT,
                true,
            );
            kv_row(
                ui,
                p,
                "Build Mode",
                124.0,
                if registry.distribution_mode() {
                    "distribution-release"
                } else {
                    "source-zero-packet"
                },
                true,
            );
            kv_row(
                ui,
                p,
                "Catalog Size",
                124.0,
                &format!(
                    "{} targets · {} dep edges",
                    registry.catalog_size(),
                    registry.dependencies.edges.len()
                ),
                true,
            );
            kv_row(
                ui,
                p,
                "Schemas",
                124.0,
                "parallaxe.report/v1 · parallaxe.link/v1 · parallaxe.guard-audit/v1",
                true,
            );
        });
    };

    let draw_invariants = |ui: &mut Ui| {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                icon_tile(ui, IconKind::Guard, 26.0, p.ok_fg, p.ok_bg);
                ui.label(
                    RichText::new(translate(locale, "gui.guide.invariants", &[]))
                        .strong()
                        .size(FONT_TITLE)
                        .color(p.text_primary),
                );
            });
            ui.add_space(SPACE_2);
            let lines = if locale == Locale::EnUs {
                [
                    "1. GUI zero-judgment, exhaustive 9-state mapping, immutable Chinese liability notice.",
                    "2. Reachability != account/subscription eligibility; decorative globe != egress route.",
                    "3. Zero live requests by default, IP redacted, Guard applied=false & rules_written=0.",
                    "4. Partial reprobe never shrinks baseline; item-level provenance (source_run_id) preserved.",
                    "5. Page edition (edition.gl/hl) never masquerades as service region (ServiceObserved.method).",
                ]
            } else {
                [
                    "1. GUI 零判定、9 态完整列举无兜底、责任声明中文原文原样保留不翻译。",
                    "2. 可达不等于订阅或账号资格；背景图形仅为界面示意，不代表真实路由。",
                    "3. 默认脱敏零发包、Guard 始终为 applied=false, rules_written=0, rollback=NOTHING_APPLIED。",
                    "4. 局部重测不减少基线、新建运行号不覆盖旧历史，逐项来源（source_run_id）可查来源。",
                    "5. 页面版次（edition.gl/hl）不冒充服务地区，严格区分七层归因来源。",
                ]
            };
            for line in lines {
                ui.add(
                    egui::Label::new(RichText::new(line).size(FONT_META).color(p.text_primary))
                        .wrap(),
                );
                ui.add_space(SPACE_1);
            }
        });
    };

    if ui.available_width() >= 860.0 {
        spaced_columns(ui, 2, SPACE_4, |col_ui, idx| {
            if idx == 0 {
                draw_baseline(col_ui);
            } else {
                draw_invariants(col_ui);
            }
        });
    } else {
        draw_baseline(ui);
        ui.add_space(SPACE_3);
        draw_invariants(ui);
    }

    ui.add_space(SPACE_3);

    // 离线演示快捷入口（复用既有离线场景，零发包）
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(translate(locale, "gui.guide.demos", &[]))
                    .strong()
                    .size(FONT_TITLE)
                    .color(p.text_primary),
            );
            render_pill(ui, "0 live requests", p.ok_fg, p.ok_bg, p.ok_fg);
        });
        ui.add_space(SPACE_2);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_2);
            let scenarios = [
                (
                    OfflineScenario::BooksAndSharedCdnGuard,
                    "Books / 共享 CDN Guard 预演",
                    "Books / Shared-CDN guard preview",
                ),
                (
                    OfflineScenario::BlockedAndConflictMix,
                    "阻断与同层冲突并存样例",
                    "Blocked + same-layer conflict",
                ),
                (
                    OfflineScenario::Ipv6ThreeStates,
                    "IPv6 三态传输诊断样例",
                    "IPv6 three-state link demo",
                ),
                (
                    OfflineScenario::MidRunCancelled,
                    "运行中途取消与覆盖样例",
                    "Mid-run cancellation & coverage",
                ),
            ];
            for (sc, zh, en) in scenarios {
                if btn_tonal(ui, p, if locale == Locale::EnUs { en } else { zh }, true).clicked() {
                    actions.push(UiAction::RunScenario(sc));
                }
            }
            if btn_outlined(
                ui,
                p,
                &translate(locale, "gui.agent.btn.run_selftest", &[]),
                true,
            )
            .clicked()
            {
                actions.push(UiAction::RunSelftest);
            }
        });
    });

    ui.add_space(SPACE_3);

    // 界面能力对照表（一键跳转到各独立视图）
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(translate(locale, "gui.guide.capability_map", &[]))
                .strong()
                .size(FONT_TITLE)
                .color(p.text_primary),
        );
        ui.add_space(SPACE_2);
        let cap_rows = [
            (
                ActiveTab::Overview,
                "诊断总览 / 3D 总览卡 / 交互式环图 / 双栈摘要",
                "Overview / 3D hero globe / interactive donut / dual-stack summary",
            ),
            (
                ActiveTab::Services,
                "服务矩阵 / 9 态完整列举 / 4 种排序 / 局部重测来源条",
                "Service matrix / 9-state exhaustive / 4 sort modes / reprobe provenance",
            ),
            (
                ActiveTab::Coverage,
                "覆盖明细 / 4 项大 KPI 卡 / 6 筛选页签 / 28 项分页",
                "Coverage / 4 KPI cards / 6 filter tabs / 28-row pagination",
            ),
            (
                ActiveTab::Links,
                "链路体检 / 4 项事实卡 / DNS 只读示例 / 可搜索四列表",
                "Link diagnostics / 4 fact cards / read-only DNS sample / searchable table",
            ),
            (
                ActiveTab::Impact,
                "服务影响 / 4 项影响 KPI / Guard 依赖闭包与模型查看",
                "Service impact / 4 impact KPIs / Guard dependency closure & model viewer",
            ),
            (
                ActiveTab::Guard,
                "处置中心 / 共享域拦截 / 不污染规则导出 / 回滚审计",
                "Guard plan / shared-CDN veto / non-polluting rule export / rollback audit",
            ),
            (
                ActiveTab::Timeline,
                "运行历史 / 两轮并排对比 / 6 格式同源导出",
                "Run history / side-by-side run comparison / 6 core export formats",
            ),
            (
                ActiveTab::Import,
                "自定义导入 / 手动 · TXT · ZIP / 两层责任声明",
                "Custom import / manual, text, ZIP / two-layer liability consents",
            ),
            (
                ActiveTab::Agent,
                "Agent 与 CLI / 授权桥状态 / 13 项操作 / CLI 手册",
                "Agent & CLI / bridge status / 13 ops / static CLI manual",
            ),
            (
                ActiveTab::Settings,
                "工作台设置 / 跟随系统深浅色 / 减少动画 / AI 调试",
                "Settings / System theme / reduced motion / AI debug controls",
            ),
        ];
        for (tab, zh, en) in cap_rows {
            subtle_well_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                    if btn_outlined(ui, p, &tab.label_localized(locale), true).clicked() {
                        actions.push(UiAction::SwitchTab(tab));
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(if locale == Locale::EnUs { en } else { zh })
                                .size(FONT_BODY)
                                .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                });
            });
            ui.add_space(SPACE_1);
        }
    });
}
