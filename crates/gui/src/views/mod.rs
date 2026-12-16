//! GUI 视图组件集（纯只读渲染层，三维度正交重构版）。

pub mod agent_panel;
pub mod ai_debug_panel;
pub mod check_panel;
pub mod coverage_panel;
pub mod default_bundle_panel;
pub mod distribution_mode_panel;
pub mod explain_drawer;
pub mod guard_panel;
pub mod guide_panel;
pub mod impact_panel;
pub mod import_panel;
pub mod link_panel;
pub mod overview_minimal;
pub mod overview_normal;
pub mod plan;
pub mod preflight_modal;
pub mod service_matrix;
pub mod settings_page;
#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
pub mod settings_plugins;
pub mod target_tree;
pub mod timeline_view;
pub mod top_bar;

use std::path::PathBuf;

use egui::{vec2, Margin, RichText, Rounding, Stroke, Ui};
use parallaxe_core::eligibility::EligibilityNote;
use parallaxe_core::i18n::{has_key, translate, Locale};

use crate::commands::{ExportFormat, OfflineScenario};
use crate::icons::{icon, IconKind};
use crate::layout::{ActiveTab, MobileTab};
use crate::theme::{
    render_admonition, render_pill, subtle_well_frame, DensityMode, Palette, ThemeMode, FONT_BODY,
    FONT_META, RADIUS_PILL, SPACE_1, SPACE_2,
};

/// UI 控件产生的纯用户意图，由 `ParallaxeGuiApp` 统一转交给 `CommandBus` 或只读本地状态。
#[derive(Debug, Clone)]
pub enum UiAction {
    RunProfile(String),
    RunFull,
    RunCustomTargets(Vec<String>),
    /// beta2 F1：打开当前活动选集的纯本地预检弹窗（零网络）。
    OpenPreflight,
    /// beta2 A5/F1：确认预检快照并按同一 RunManifest 启动检测。
    ConfirmPreflightRun,
    /// 关闭预检弹窗并释放未使用的会话许可。
    ClosePreflightModal,
    /// beta2 A3/A4：原子受理用户导入的一次性在线检测（先判忙、再绑定 run_id 许可、再提交）。
    ConfirmUserImportOnlineRun {
        target_ids: Vec<String>,
    },
    RunSingleReprobe(String),
    /// beta2：用户主动发起重测（单选或多选共用同一预检与去重执行链路，新 run_id 不覆盖历史）。
    RunReprobeTargets(Vec<String>),
    /// beta2：在结果页/详情页把目标加入/移出「重测选中」集合（不自动发包）。
    ToggleReprobeSelection(String),
    /// beta2：按当前可见目标执行三态全选/反选切换。
    ToggleReprobeVisible(Vec<String>),
    /// beta2：将重测选中集合替换为指定目标（如仅选异常项/仅保留当前可见）。
    SetReprobeSelection(Vec<String>),
    /// beta2：清空结果页的重测勾选集合。
    ClearReprobeSelection,
    RunFixture(String),
    RunScenario(OfflineScenario),
    RunSelftest,
    RunUserImportOfflinePreview(Vec<String>),
    RunLinkResolve(Vec<String>),
    /// 运行「我的授权版」独立范围（默认规则包更换后的 user.* 目标）。
    RunAuthorizedBundledTargets,
    /// 打开「我的授权版」默认规则包弹窗。
    OpenDefaultBundleModal,
    /// 确认默认规则包专属授权（批量更换 + 仅本次/永久）。
    ConfirmDefaultBundleAuth {
        permanent: bool,
        indices: Vec<usize>,
    },
    /// 撤销默认规则包永久授权并恢复零发包基线。
    RevokeDefaultBundleAuth,
    SyncRegistry,
    CancelActiveRun,
    RequestGuardPreview {
        source_run_id: String,
        targets: Vec<String>,
    },
    OpenPlan(String),
    SelectTarget(String),
    SelectRun(String),
    SwitchTab(ActiveTab),
    SwitchMobileTab(MobileTab),
    SetTheme(ThemeMode),
    ToggleTheme,
    SetDensity(DensityMode),
    ToggleDensity,
    SetLocale(Locale),
    ToggleCatalogDrawer,
    CloseCatalogDrawer,
    ToggleExplainDrawer,
    CloseExplainDrawer,
    ToggleAboutModal,
    /// beta3 G5：Ctrl/Cmd+K 统一快速跳转对话框开关。
    ToggleFinder,
    CloseFinder,
    /// beta3 N12：侧栏折叠/展开切换（会话内保持）。
    ToggleSidebarCollapse,
    /// beta3 N13：打开只读目标目录详情弹窗。
    OpenTargetCatalogDetail(String),
    CloseTargetCatalogDetail,
    /// beta3 G5：从总览环图/英雄栏直接跳转到带筛选桶的服务矩阵。
    JumpToServiceBucket(crate::state::ServiceFilterBucket),
    /// beta3 G5：从总览环图直接跳转到指定 9 态筛选的服务矩阵。
    JumpToServiceState(parallaxe_core::contracts::State),
    ExportPreview(ExportFormat),
    ExportToFile(ExportFormat, PathBuf),
    ClearFilters,
    SetAiAutonomous(bool),
    /// 源码构建请求开启发行包模式；仅打开强制确认框，不直接提权。
    RequestDistributionModeEnable,
    /// 用户在强制确认框明确同意后开启发行包模式。
    ConfirmDistributionModeEnable,
    /// 关闭源码构建的发行包模式，恢复零发包。
    DisableDistributionMode,
    AiSelfDisableAutonomous,
    OpenAiF3AuthModal,
    ApproveAiF3Auth,
    RejectAiF3Auth,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    OpenPluginPage {
        plugin_id: String,
        page_id: String,
    },
}

/// 格式化单条资格说明文本：若当前语言包缺失该 `summary_key`，安全回退到中文并显式附注缺失 key（不 panic）。
pub fn format_eligibility_summary(note: &EligibilityNote, locale: Locale) -> String {
    if has_key(locale, &note.summary_key) {
        note.summary(locale)
    } else if has_key(Locale::ZhCn, &note.summary_key) {
        format!(
            "{} {}",
            note.summary(Locale::ZhCn),
            translate(
                locale,
                "gui.eligibility.missing_key_fallback",
                &[&note.summary_key],
            )
        )
    } else {
        translate(
            locale,
            "gui.eligibility.missing_key_fallback",
            &[&note.summary_key],
        )
    }
}

/// 绘制克制的 `ⓘ 资格说明` 交互式胶囊按钮（矢量 `IconKind::Info` 零豆腐块，不弹窗、不阻塞）。
pub fn eligibility_badge_button(
    ui: &mut Ui,
    p: Palette,
    locale: Locale,
    count: usize,
    expanded: bool,
) -> egui::Response {
    let count_str = count.to_string();
    let label = if count > 1 {
        translate(locale, "gui.eligibility.badge_count", &[&count_str])
    } else {
        translate(locale, "gui.eligibility.badge", &[])
    };
    let fill = if expanded { p.accent_soft } else { p.info_bg };
    let border = if expanded { p.accent } else { p.info_fg };
    let fg = if expanded { p.accent } else { p.info_fg };
    let frame = egui::Frame::none()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border.gamma_multiply(0.75)))
        .rounding(Rounding::same(RADIUS_PILL))
        .inner_margin(Margin::symmetric(SPACE_2, SPACE_1));
    let inner = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            icon(ui, IconKind::Info, 12.5, fg);
            ui.add(
                egui::Label::new(RichText::new(label).color(fg).strong().size(FONT_META))
                    .wrap_mode(egui::TextWrapMode::Extend),
            );
        });
    });
    let resp = ui.interact(
        inner.response.rect,
        ui.make_persistent_id(("elig_badge_btn", count)),
        egui::Sense::click(),
    );
    resp.on_hover_text(translate(locale, "gui.eligibility.fixed_notice", &[]))
}

/// 渲染展开后的只读资格说明列表（逐条显示摘要 + 可点击官方帮助链接 + 固定免责说明；`verified=` 仅在技术细节模式或悬停提示展示）。
pub fn render_eligibility_notes_panel(
    ui: &mut Ui,
    notes: &[EligibilityNote],
    locale: Locale,
    p: Palette,
    show_tech: bool,
) {
    if notes.is_empty() {
        return;
    }
    render_admonition(ui, p.info_bg, p.info_fg, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            icon(ui, IconKind::Info, 14.0, p.info_fg);
            ui.label(
                RichText::new(translate(locale, "gui.eligibility.panel_title", &[]))
                    .size(FONT_META)
                    .strong()
                    .color(p.info_fg),
            );
            render_pill(
                ui,
                &translate(locale, "gui.eligibility.unverified_pill", &[]),
                p.text_secondary,
                p.card,
                p.border,
            );
            if show_tech {
                ui.label(
                    RichText::new("verified=false")
                        .monospace()
                        .size(FONT_META)
                        .color(p.text_muted),
                );
            }
        });
        ui.add_space(SPACE_1);
        ui.label(
            RichText::new(translate(locale, "gui.eligibility.fixed_notice", &[]))
                .size(FONT_META)
                .color(p.text_secondary),
        );
        ui.add_space(SPACE_2);
        for (idx, note) in notes.iter().enumerate() {
            if idx > 0 {
                ui.add_space(SPACE_1);
            }
            subtle_well_frame(p)
                .inner_margin(Margin::symmetric(SPACE_2, SPACE_2))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format_eligibility_summary(note, locale))
                            .size(FONT_BODY)
                            .color(p.text_primary),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                        ui.hyperlink_to(
                            RichText::new(format!(
                                "{}  ({})",
                                translate(locale, "gui.eligibility.official_link", &[]),
                                note.source_url
                            ))
                            .size(FONT_META)
                            .color(p.accent),
                            &note.source_url,
                        );
                        if show_tech {
                            ui.label(
                                RichText::new(format!("verified={}", note.verified))
                                    .monospace()
                                    .size(FONT_META)
                                    .color(p.text_muted),
                            );
                        }
                    });
                });
        }
    });
}
