//! 服务结果的显示投影：国家、判定、传输尝试来自三个不同字段，绝不互相推导。
//!
//! 高密度数据表设计（参考 the_grid + gpui-kit DataTable）：
//! - 固定最小列宽 + 横向滚动防折行，确保状态徽章与 `HTTP 200`/`NOT_OBSERVED` 不被挤碎；
//! - 等宽字体对齐国家码与双栈状态；
//! - 支持「舒适 / 紧凑」表格密度切换（仅调行高与内边距，绝不隐藏冲突/UNKNOWN）；
//! - 阈值配色克制：仅明确异常与冲突行以左侧 3px 语义条微弱突出。

use crate::icons::{icon, IconKind};
use crate::{
    commands::ExportFormat,
    layout::{ActiveTab, ViewportTier},
    state::{AppState, RunView, ServiceFilterBucket, ServiceSortOrder, ServiceViewMode},
    theme::{
        btn_filled, btn_outlined, btn_tonal, card_frame, render_admonition, render_checkbox,
        render_pill, render_state_badge, spaced_columns, state_badge, subtle_well_frame,
        CheckState, Palette, TableDensity, ThemeMode, FONT_BODY, FONT_DISPLAY, FONT_META,
        FONT_TITLE, RADIUS_LG, RADIUS_MD, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3, SPACE_4,
    },
    views::{
        eligibility_badge_button, format_eligibility_summary, render_eligibility_notes_panel,
        UiAction,
    },
};
use egui::{
    pos2, vec2, Align, Layout, Margin, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, Ui,
};
use parallaxe_core::contracts::{
    reason, AttemptFamily, ResultRecord, State, Termination, ORIGIN_AGENT_AUTONOMOUS,
    ORIGIN_USER_IMPORTED,
};
use parallaxe_core::destination::{Comparison, Destination, PeerRole};
use parallaxe_core::i18n::{translate, Locale};
use parallaxe_core::targets::Registry;

pub fn service_name(id: &str) -> &str {
    match id {
        "google.gemini" => "Gemini",
        "google.books" => "Google Books",
        "google.one" => "Google One",
        "google.play" => "Google Play",
        "google.gmail" | "google.mail" => "Gmail",
        "google.drive" => "Google Drive",
        "google.home" => "Google 搜索",
        "google.news" => "Google 新闻",
        "google.youtube" => "YouTube",
        "google.youtube_music" => "YouTube Music",
        "google.maps" => "Google 地图",
        "google.photos" => "Google 相册",
        "google.scholar" => "Google 学术",
        other => other
            .strip_prefix("google.")
            .or_else(|| other.strip_prefix("user."))
            .unwrap_or(other),
    }
}

/// 服务短标识（参考优化1 HTML 原型 `.service-icon`）。
pub fn service_mark(id: &str) -> &'static str {
    match id {
        "google.home" | "google.search" => "G",
        "google.gemini" => "Ge",
        "google.books" => "B",
        "google.news" => "N",
        "google.drive" => "D",
        "google.youtube" => "Y",
        "google.youtube_music" => "M",
        "google.maps" => "Ma",
        "google.gmail" | "google.mail" => "GM",
        "google.play" => "P",
        "google.one" => "1",
        "google.photos" => "Ph",
        "google.scholar" => "S",
        other if other.starts_with("user.") => "自",
        other if other.starts_with("control.") => "CF",
        other if other.starts_with("google.") => "G",
        _ => "S",
    }
}

/// 归属分组展示名（优先用户自定义分组，其次内置家族名）。
pub fn target_group_label(registry: &Registry, target_id: &str, locale: Locale) -> String {
    if let Some(ug) = registry.user_group_of(target_id) {
        return ug.to_string();
    }
    if let Some(entry) = registry.get(target_id) {
        let fam = entry.raw.family.as_str();
        if locale == Locale::EnUs {
            return match fam {
                "identity" => "Identity & Sign-in",
                "search" => "Search",
                "content" => "Content & News",
                "workspace" => "Workspace & Docs",
                "media" => "Media & Video",
                "store" => "Store & Apps",
                "ai" => "AI Services",
                "education" => "Education",
                "cloud" => "Cloud Platform",
                "developer" => "Developer",
                "static" => "Static Assets",
                "api" => "General API",
                "cdn" => "CDN Controls",
                "domestic" => "Domestic Controls",
                "social" => "Social & Dev Controls",
                "user" => "User Imported",
                _ => "Other",
            }
            .to_string();
        }
        return match fam {
            "identity" => "身份与登录",
            "search" => "搜索与首页",
            "content" => "新闻与内容",
            "workspace" => "办公与协作",
            "media" => "媒体与视频",
            "store" => "应用与商店",
            "ai" => "AI 与生成式服务",
            "education" => "学术与教育",
            "cloud" => "云与基础服务",
            "developer" => "开发者平台",
            "static" => "静态资源域",
            "api" => "通用 API",
            "cdn" => "CDN 对照",
            "domestic" => "国内对照",
            "social" => "社交与开发对照",
            "user" => "自定义目标",
            _ => "其他分组",
        }
        .to_string();
    }
    if locale == Locale::EnUs {
        "Other".to_string()
    } else {
        "其他分组".to_string()
    }
}

/// 渲染中性色「服务返回地区」徽章（严格遵守交互规范与 HTML 原型：国家码用中性等宽胶囊，无信号显示「未观测」；
/// 版次信息留在原因行与详情页「地区证据」展示，不混入地区列以免被误读为地区证据）。
pub fn render_region_badge(ui: &mut Ui, country: Option<&str>, p: Palette, locale: Locale) {
    if let Some(code) = country {
        egui::Frame::none()
            .fill(p.card_alt)
            .stroke(Stroke::new(1.0_f32, p.border))
            .rounding(Rounding::same(RADIUS_SM))
            .inner_margin(Margin::symmetric(SPACE_2, 2.0))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(code)
                            .monospace()
                            .strong()
                            .size(FONT_META)
                            .color(p.text_primary),
                    )
                    .wrap_mode(egui::TextWrapMode::Extend),
                );
            });
    } else {
        ui.add(
            egui::Label::new(
                RichText::new(translate(locale, "gui.matrix.region_not_observed", &[]))
                    .size(FONT_META)
                    .color(p.text_muted),
            )
            .wrap_mode(egui::TextWrapMode::Extend),
        );
    }
}

/// 渲染服务短标识图标块（参考优化1 HTML 原型 `.service-icon`）。
fn render_service_mark(ui: &mut Ui, target_id: &str, p: Palette) {
    let mark = service_mark(target_id);
    // 固定 28×28：不能用 centered_and_justified——它在 horizontal 中会贪婪占满
    // 剩余宽度，把后面的服务名 Label 挤成 0 宽（卡片里只剩首字母的根因）。
    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(RADIUS_MD), p.accent_soft);
    ui.put(
        rect,
        egui::Label::new(RichText::new(mark).size(FONT_META).strong().color(p.accent))
            .selectable(false),
    );
}

/// 计算单条记录的传输可达性简述（供完整列表第二列次行与详情面板复用）。
pub fn transport_brief(r: &ResultRecord, locale: Locale) -> String {
    if let Some(last) = r
        .transport
        .attempts
        .iter()
        .rev()
        .find(|a| a.http_status.is_some())
    {
        if let Some(code) = last.http_status {
            if (300..400).contains(&code) {
                return if locale == Locale::EnUs {
                    format!("Redirect · HTTP {code}")
                } else {
                    format!("收到跳转 · HTTP {code}")
                };
            }
            return if locale == Locale::EnUs {
                format!("HTTP {code}")
            } else {
                format!("有响应 · HTTP {code}")
            };
        }
    }
    if r.transport.attempts.is_empty() {
        return if locale == Locale::EnUs {
            "No attempt".to_string()
        } else {
            "未尝试".to_string()
        };
    }
    if locale == Locale::EnUs {
        "Connection failed / timeout".to_string()
    } else {
        "连接未响应或超时".to_string()
    }
}

/// 计算单条记录的「检测执行」文案（区分完成、回放完成、超时、取消）。
pub fn execution_brief(r: &ResultRecord, run: &RunView, locale: Locale) -> String {
    if run.is_fixture {
        return translate(locale, "gui.matrix.exec.fixture", &[]);
    }
    if matches!(
        r.reason.as_deref(),
        Some(reason::TRANSPORT_TIMEOUT | reason::GLOBAL_TIMEOUT)
    ) {
        return translate(locale, "gui.matrix.exec.timeout", &[]);
    }
    if matches!(run.termination(), Some(Termination::Cancelled))
        && r.reason.as_deref() == Some(reason::CANCELLED)
    {
        return translate(locale, "gui.matrix.exec.cancelled", &[]);
    }
    match r.reason.as_deref() {
        Some(reason::TRANSPORT_TASK_FAILED) => {
            return translate(locale, "gui.matrix.exec.interrupted", &[])
        }
        Some(reason::QOS_HTTP_STOP) => return translate(locale, "gui.matrix.exec.stopped", &[]),
        _ => {}
    }
    let done = translate(locale, "gui.matrix.exec.done", &[]);
    if r.duration_ms > 0 {
        format!("{done} · {} ms", r.duration_ms)
    } else {
        done
    }
}

pub fn plain_skip_brief(code: &str, locale: Locale) -> String {
    if locale == Locale::EnUs {
        match code {
            reason::NO_ADMISSION | reason::ALLOW_ONLINE_FALSE => "Not admitted".to_string(),
            reason::SAFE_DEFAULT_FALSE => "Opt-in only".to_string(),
            reason::UNSUPPORTED_CAPABILITY => "Path not verifiable".to_string(),
            reason::AGENT_OFFLINE_ONLY => "Offline-only mode".to_string(),
            reason::CANCELLED => "Cancelled".to_string(),
            other => other.to_string(),
        }
    } else {
        match code {
            reason::NO_ADMISSION | reason::ALLOW_ONLINE_FALSE => "本次未获联网许可".to_string(),
            reason::SAFE_DEFAULT_FALSE => "默认不自动检测".to_string(),
            reason::UNSUPPORTED_CAPABILITY => "路径或网卡绑定不可验证".to_string(),
            reason::AGENT_OFFLINE_ONLY => "当前为离线模式".to_string(),
            reason::CANCELLED => "已取消".to_string(),
            other => other.to_string(),
        }
    }
}

#[derive(Clone, Copy)]
enum OpenRow<'a> {
    Pending(&'static str),
    Skipped(&'a str),
}

impl OpenRow<'_> {
    fn label(self, locale: Locale) -> String {
        let key = match self {
            Self::Pending(key) => key,
            Self::Skipped(_) => "gui.matrix.skipped_badge",
        };
        translate(locale, key, &[])
    }

    fn detail(self, locale: Locale) -> String {
        match self {
            Self::Pending(_) => translate(locale, "gui.common.running_wait", &[]),
            Self::Skipped(reason) => plain_skip_brief(reason, locale),
        }
    }
}

fn open_rows(run: &RunView) -> Vec<(&str, OpenRow<'_>)> {
    let pending = run.selected_ids.iter().filter_map(|id| {
        run.pending_reprobe_label(id)
            .map(|key| (id.as_str(), OpenRow::Pending(key)))
    });
    let skipped = run
        .effective_skipped()
        .into_iter()
        .map(|s| (s.target.as_str(), OpenRow::Skipped(s.reason.as_str())));
    pending.chain(skipped).collect()
}

fn filtered_open_rows<'a>(
    run: &'a RunView,
    state: &AppState,
    matches_group: impl Fn(&str) -> bool,
) -> Vec<(&'a str, OpenRow<'a>)> {
    if !matches!(
        state.filter_bucket,
        ServiceFilterBucket::All | ServiceFilterBucket::IdleOrSkipped
    ) || state.filter_state.is_some()
    {
        return Vec::new();
    }
    let query = state.search_query.trim().to_ascii_lowercase();
    open_rows(run).into_iter()
        .filter(|(id, _)| state.filter_bucket == ServiceFilterBucket::All
            || run.selected_ids.iter().any(|selected| selected == id))
        .filter(|(id, _)| matches_group(id))
        .filter(|(id, row)| query.is_empty()
            || id.to_ascii_lowercase().contains(&query)
            || service_name(id).to_ascii_lowercase().contains(&query)
            || matches!(row, OpenRow::Skipped(reason) if reason.to_ascii_lowercase().contains(&query)))
        .collect()
}

/// 计算当前筛选与排序下可见的目标 ID 列表（供详情抽屉「上一项 / 下一项」严格对齐可见顺序）。
pub fn visible_target_order(
    registry: &Registry,
    state: &AppState,
    group_filter: Option<&str>,
) -> Vec<String> {
    let Some(run) = state.active_run() else {
        return Vec::new();
    };
    let locale = state.current_locale();
    let matches_group = |target: &str| {
        group_filter.is_none_or(|g| target_group_label(registry, target, locale) == g)
    };
    let mut rows: Vec<&ResultRecord> = state
        .filtered_results(run)
        .into_iter()
        .filter(|r| matches_group(&r.target))
        .collect();
    if !run.running {
        sort_result_rows(&mut rows, run, state.sort_order);
    }
    let mut ids: Vec<String> = rows.into_iter().map(|r| r.target.clone()).collect();
    ids.extend(
        filtered_open_rows(run, state, matches_group)
            .into_iter()
            .map(|(id, _)| id.to_owned()),
    );
    ids
}

// 仅展示顺序。CN 与地址落点不一致是值得复核的观测值，不等于该服务受限。
pub(super) fn priority(r: &ResultRecord) -> u8 {
    let order = match r.state {
        State::Blocked | State::Restricted | State::LocalPathError => 0,
        State::Conflict => 1,
        State::SignalStale | State::Unknown | State::Unsupported => 3,
        State::ReachableOnly => 4,
        State::Ok => 5,
    };
    if r.service_observed.observed_country.as_deref() == Some("CN")
        || !r.conflicts.is_empty()
        || r.destination.has_risk_markers()
    {
        order.min(2)
    } else {
        order
    }
}

/// N11：按用户选择的 4 种排序方式整理结果行（纯 GUI 视图排序，绝不修改核心判定或统计）。
fn sort_result_rows(rows: &mut [&ResultRecord], run: &RunView, order: ServiceSortOrder) {
    match order {
        ServiceSortOrder::SelectionOrder => {}
        ServiceSortOrder::AttentionFirst => {
            rows.sort_by_key(|r| priority(r));
        }
        ServiceSortOrder::NameOrder => {
            rows.sort_by(|a, b| {
                service_name(&a.target)
                    .to_ascii_lowercase()
                    .cmp(&service_name(&b.target).to_ascii_lowercase())
                    .then_with(|| a.target.cmp(&b.target))
            });
        }
        ServiceSortOrder::NewestFirst => {
            rows.sort_by(|a, b| {
                let a_inh = run.is_inherited_result(&a.target);
                let b_inh = run.is_inherited_result(&b.target);
                let a_ts = a
                    .evidence
                    .iter()
                    .map(|e| e.observed_at.as_str())
                    .max()
                    .unwrap_or("");
                let b_ts = b
                    .evidence
                    .iter()
                    .map(|e| e.observed_at.as_str())
                    .max()
                    .unwrap_or("");
                a_inh.cmp(&b_inh).then_with(|| b_ts.cmp(a_ts))
            });
        }
    }
}

/// 从已有证据中读取服务版次（edition.gl / edition.hl），仅用于展示，不参与判定。
/// 对应优化1原型：region 留空时仍显示「仅观察到版次 XX」，避免用户误以为完全没有结果。
pub fn edition_observance(r: &ResultRecord) -> Option<String> {
    for claim in ["edition.gl", "edition.hl"] {
        if let Some(value) = r.evidence.iter().find(|e| e.claim == claim).and_then(|e| {
            e.value
                .as_str()
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        }) {
            return Some(value);
        }
    }
    None
}

pub fn summary(r: &ResultRecord, locale: Locale) -> String {
    // beta2 修复：版次证据已经是有效结果，必须对用户可见（GUI 零判定——只读展示）。
    if r.reason.as_deref() == Some(reason::EDITION_ONLY) {
        if let Some(edition) = edition_observance(r) {
            return translate(locale, "gui.matrix.summary.edition_only", &[&edition]);
        }
    }
    let key = match r.reason.as_deref() {
        Some(reason::REDIRECT_TO_LOGIN) => "gui.matrix.summary.redirect_login",
        Some(reason::CAPTCHA_CHALLENGE) => "gui.matrix.summary.captcha",
        Some(reason::RATE_LIMITED) => "gui.matrix.summary.rate_limited",
        Some(reason::FIELD_MISSING | reason::NO_REGION_SIGNAL) => "gui.matrix.summary.no_signal",
        Some(reason::TRUNCATED) => "gui.matrix.summary.truncated",
        Some(reason::DENIED_OR_AUTH) => "gui.matrix.summary.denied",
        Some(reason::REGION_RESTRICTED) => "gui.matrix.summary.region_restricted",
        Some(reason::POLICY_BLOCKED) => "gui.matrix.summary.policy_blocked",
        Some("REGION_RESTRICTED_FIXTURE") => "gui.matrix.summary.fixture_restricted",
        Some("POLICY_BLOCKED_FIXTURE") => "gui.matrix.summary.fixture_blocked",
        _ => match r.state {
            State::Ok => "gui.matrix.summary.ok",
            State::Restricted => "gui.matrix.summary.restricted",
            State::Blocked => "gui.matrix.summary.blocked",
            State::LocalPathError => "gui.matrix.summary.local_path_error",
            State::Conflict => "gui.matrix.summary.conflict",
            State::ReachableOnly => "gui.matrix.summary.reachable_only",
            State::Unknown => "gui.matrix.summary.unknown",
            State::Unsupported => "gui.matrix.summary.unsupported",
            State::SignalStale => "gui.matrix.summary.signal_stale",
        },
    };
    let why = translate(locale, key, &[]);
    let evidence = r.service_observed.evidence_ids.len();
    if evidence > 0 {
        let ev_str = evidence.to_string();
        translate(locale, "gui.matrix.summary.with_evidence", &[&why, &ev_str])
    } else {
        why
    }
}

fn path_note(r: &ResultRecord) -> Option<&'static str> {
    match r.transport.path_diagnostic.as_deref() {
        Some("IPv6_SLOW") => Some("IPv6 路径偏慢"),
        Some("IPv6_BROKEN") => Some("IPv6 路径异常"),
        Some("IPV6_ONLY_EGRESS") => Some("仅观察到 IPv6 出口"),
        Some("PROXY_REMOTE_UNVERIFIED") => Some("代理远端未验证"),
        _ => None,
    }
}

fn family(r: &ResultRecord, f: AttemptFamily, locale: Locale) -> String {
    match r.transport.attempts.iter().rev().find(|a| a.family == f) {
        None => translate(locale, "gui.matrix.no_record", &[]),
        Some(a) => match a.http_status {
            Some(n) => format!("HTTP {n}"),
            None => translate(locale, "gui.matrix.attempted", &[]),
        },
    }
}

/// 顶部优先异常提示条（采用现代 Admonition 左侧色条 + Tonal 按钮，确保全屏仅有一个 Filled 主按钮）。
pub fn finding(
    ui: &mut Ui,
    run: &RunView,
    theme: ThemeMode,
    locale: Locale,
    show_tech: bool,
    actions: &mut Vec<UiAction>,
) {
    if let Some(r) = run
        .ordered_results()
        .into_iter()
        .min_by_key(|r| priority(r))
        .filter(|r| priority(r) <= 2)
    {
        let p = Palette::for_theme(theme);
        let b = state_badge(r.state, theme);
        let unknown_reg = translate(locale, "gui.matrix.region_unknown", &[]);
        let (bg, stripe) = match r.state {
            State::Blocked | State::LocalPathError => (p.danger_bg, p.danger_fg),
            State::Restricted | State::Conflict => (p.warning_bg, p.warning_fg),
            // 其余状态理论上不会进入本提示条（priority > 2），仍显式列出以保持 9-State 穷举。
            State::Ok
            | State::ReachableOnly
            | State::Unknown
            | State::Unsupported
            | State::SignalStale => (p.info_bg, p.info_fg),
        };
        render_admonition(ui, bg, stripe, |ui| {
            let narrow_bar = ui.available_width() < 500.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                render_pill(
                    ui,
                    &translate(locale, "gui.matrix.priority_badge", &[]),
                    stripe,
                    p.card,
                    stripe,
                );
                ui.label(
                    RichText::new(format!(
                        "{}  ·  {}",
                        service_name(&r.target),
                        r.service_observed
                            .observed_country
                            .as_deref()
                            .unwrap_or(&unknown_reg),
                    ))
                    .size(FONT_TITLE)
                    .strong()
                    .color(p.text_primary),
                );
                render_state_badge(ui, r.state, theme, locale, true);
                if show_tech {
                    ui.label(
                        RichText::new(format!("({})", b.code))
                            .monospace()
                            .size(FONT_META)
                            .color(p.text_secondary),
                    );
                }
                if !narrow_bar {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if btn_tonal(ui, p, &translate(locale, "gui.matrix.open_plan", &[]), true)
                            .clicked()
                        {
                            actions.push(UiAction::OpenPlan(r.target.clone()));
                        }
                    });
                }
            });
            if narrow_bar {
                ui.add_space(SPACE_2);
                if btn_tonal(ui, p, &translate(locale, "gui.matrix.open_plan", &[]), true).clicked()
                {
                    actions.push(UiAction::OpenPlan(r.target.clone()));
                }
            }
        });
        ui.add_space(SPACE_4);
    }
}

fn cell(ui: &mut Ui, w: f32, h: f32, draw: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(w, h), Layout::top_down(Align::Min), |ui| {
        ui.set_width(w);
        draw(ui);
    });
}

pub fn peer_role_label(role: PeerRole, locale: Locale, show_tech: bool) -> String {
    let (key, code) = match role {
        PeerRole::DirectSocket => ("gui.dest.role.direct", "DIRECT_SOCKET"),
        PeerRole::ProxyNode => ("gui.dest.role.proxy", "PROXY_NODE"),
        PeerRole::NotObserved => ("gui.dest.role.not_observed", "NOT_OBSERVED"),
    };
    let plain = translate(locale, key, &[]);
    if show_tech {
        format!("{plain} ({code})")
    } else {
        plain
    }
}

pub fn comparison_label(cmp: Comparison, locale: Locale, show_tech: bool) -> String {
    let (key, code) = match cmp {
        Comparison::Match => ("gui.dest.cmp.match", "MATCH"),
        Comparison::Mismatch => ("gui.dest.cmp.mismatch", "MISMATCH"),
        Comparison::ProxyNotComparable => ("gui.dest.cmp.proxy", "PROXY_NOT_COMPARABLE"),
        Comparison::NotObserved => ("gui.dest.cmp.not_observed", "NOT_OBSERVED"),
    };
    let plain = translate(locale, key, &[]);
    if show_tech {
        format!("{plain} ({code})")
    } else {
        plain
    }
}

pub fn dest_marker_label(marker: &str, locale: Locale, show_tech: bool) -> String {
    let key = match marker {
        "ADDRESS_MISMATCH" => "gui.dest.marker.address_mismatch",
        "UNEXPECTED_REGION" => "gui.dest.marker.unexpected_region",
        _ => return marker.to_string(),
    };
    let plain = translate(locale, key, &[]);
    if show_tech {
        format!("{plain} ({marker})")
    } else {
        plain
    }
}

pub fn format_resolved_summary(d: &Destination, locale: Locale, show_ip: bool) -> String {
    if show_ip && !d.resolved_addresses.is_empty() {
        let ips = d
            .resolved_addresses
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        if !d.resolved_countries.is_empty() {
            let cs = d
                .resolved_countries
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join("/");
            format!("{cs} · {ips}")
        } else {
            ips
        }
    } else if d.resolved_count > 0 {
        let cnt = d.resolved_count.to_string();
        if !d.resolved_countries.is_empty() {
            let cs = d
                .resolved_countries
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join("/");
            translate(locale, "gui.dest.resolved_with_country", &[&cs, &cnt])
        } else {
            translate(locale, "gui.dest.resolved_count_only", &[&cnt])
        }
    } else {
        translate(locale, "gui.dest.not_observed", &[])
    }
}

pub fn format_peer_summary(d: &Destination, locale: Locale, show_ip: bool) -> String {
    if !d.peer_observed {
        return translate(locale, "gui.dest.not_observed", &[]);
    }
    let mut parts: Vec<String> = Vec::new();
    if show_ip {
        if let Some(ip) = d.peer_address {
            parts.push(ip.to_string());
        }
    }
    if let Some(cc) = d.peer_country.as_deref() {
        parts.push(cc.to_string());
    }
    if let Some(asn) = d.peer_asn {
        parts.push(format!("ASN {asn}"));
    }
    if parts.is_empty() {
        translate(locale, "gui.dest.observed_redacted", &[])
    } else {
        parts.join(" · ")
    }
}

fn destination_row(
    ui: &mut Ui,
    result: &ResultRecord,
    locale: Locale,
    show_tech: bool,
    show_ip: bool,
    p: Palette,
) {
    let mut d = result.destination.clone();
    d.set_show_ip(show_ip);
    if d.has_observation() {
        ui.add_space(SPACE_1);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            let role_text = peer_role_label(d.peer_role, locale, show_tech);
            let (role_fg, role_bg) = match d.peer_role {
                PeerRole::ProxyNode => (p.info_fg, p.info_bg),
                PeerRole::DirectSocket => (p.text_secondary, p.card_alt),
                PeerRole::NotObserved => (p.text_muted, p.card_alt),
            };
            let role_pill = render_pill(ui, &role_text, role_fg, role_bg, role_fg);
            if show_tech {
                role_pill.on_hover_text(format!("{:?}", d.peer_role));
            }

            let resolved_text = format_resolved_summary(&d, locale, show_ip);
            let peer_text = format_peer_summary(&d, locale, show_ip);
            ui.label(
                RichText::new(translate(
                    locale,
                    "gui.dest.inline_route",
                    &[&resolved_text, &peer_text],
                ))
                .size(FONT_META)
                .color(p.text_secondary),
            );

            for marker in d.markers() {
                let lbl = dest_marker_label(marker, locale, show_tech);
                let pill = render_pill(ui, &lbl, p.warning_fg, p.warning_bg, p.warning_fg);
                if show_tech {
                    pill.on_hover_text(marker);
                }
            }
            if d.peer_role == PeerRole::ProxyNode {
                let pill = render_pill(
                    ui,
                    &translate(locale, "gui.dest.proxy_layered_pill", &[]),
                    p.info_fg,
                    p.info_bg,
                    p.info_fg,
                );
                if show_tech {
                    pill.on_hover_text("PROXY_NOT_COMPARABLE");
                }
            }
        });
    }

    // 任务 C（T-10-03b）：Google 官网可用性参照（与观测地区并列，严格区分“实测观测”与“官方参照”）
    if !result.eligibility_notes.is_empty() {
        let specific = result
            .eligibility_notes
            .iter()
            .any(|n| n.summary_key.ends_with("available_regions"));
        if let Some(primary_note) = result.eligibility_notes.iter().find(|n| {
            n.summary_key.ends_with("available_regions")
                || (!specific && n.summary_key == "eligibility.gate.region_list_independent")
        }) {
            let unknown_reg = translate(locale, "gui.matrix.region_unknown", &[]);
            let country = result
                .service_observed
                .observed_country
                .as_deref()
                .unwrap_or(&unknown_reg);
            let summary_txt = format_eligibility_summary(primary_note, locale);
            ui.add_space(SPACE_1);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(SPACE_2, 2.0);
                render_pill(
                    ui,
                    &translate(locale, "gui.dest.official_ref_badge", &[]),
                    p.info_fg,
                    p.info_bg,
                    p.info_fg,
                )
                .on_hover_text(translate(
                    locale,
                    "gui.eligibility.fixed_notice",
                    &[],
                ));
                ui.add(
                    egui::Label::new(
                        RichText::new(translate(
                            locale,
                            "gui.dest.official_ref_line",
                            &[country, &summary_txt],
                        ))
                        .size(FONT_META)
                        .color(p.text_secondary),
                    )
                    .wrap(),
                );
                ui.hyperlink_to(
                    RichText::new(translate(locale, "gui.eligibility.official_link", &[]))
                        .size(FONT_META)
                        .color(p.accent),
                    &primary_note.source_url,
                );
            });
        }
    }
}

/// 任务 B 专属视图：「服务送往哪里」地址落点映射表（脱敏展示角色/解析落点/实际连接落点/ASN/一致性，
/// 一眼识别部分 Google 服务被送往异常地区；代理场景分层表达绝不误报；支持一键导出）。
#[allow(clippy::too_many_arguments)]
fn render_destination_map_card(
    ui: &mut Ui,
    rows: &[&ResultRecord],
    locale: Locale,
    tier: ViewportTier,
    show_tech: bool,
    show_ip: bool,
    p: Palette,
    actions: &mut Vec<UiAction>,
) {
    let observed_rows: Vec<&ResultRecord> = rows
        .iter()
        .copied()
        .filter(|r| r.destination.has_observation())
        .collect();
    if observed_rows.is_empty() {
        return;
    }

    let mismatch_count = observed_rows
        .iter()
        .filter(|r| r.destination.has_risk_markers())
        .count();

    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let split_header = tier == ViewportTier::Narrow || ui.available_width() < 760.0;
        let render_header_badges = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
            let cnt_str = observed_rows.len().to_string();
            render_pill(
                ui,
                &translate(locale, "gui.matrix.total_pill", &[&cnt_str]),
                p.text_secondary,
                p.card_alt,
                p.border,
            );
            if mismatch_count > 0 {
                let m_str = mismatch_count.to_string();
                render_pill(
                    ui,
                    &translate(locale, "gui.dest.map.mismatch_pill", &[&m_str]),
                    p.warning_fg,
                    p.warning_bg,
                    p.warning_fg,
                );
            }
            render_pill(
                ui,
                &translate(locale, "gui.dest.map.risk_only_pill", &[]),
                p.info_fg,
                p.info_bg,
                p.info_fg,
            );
            if btn_outlined(
                ui,
                p,
                &translate(locale, "gui.dest.map.export_btn", &[]),
                true,
            )
            .clicked()
            {
                actions.push(UiAction::SwitchTab(ActiveTab::Timeline));
                actions.push(UiAction::ExportPreview(ExportFormat::Markdown));
            }
        };
        if split_header {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = SPACE_2;
                icon(ui, IconKind::Globe, 16.0, p.accent);
                ui.add(
                    egui::Label::new(
                        RichText::new(translate(locale, "gui.dest.map.title", &[]))
                            .size(FONT_TITLE)
                            .strong()
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
            });
            ui.add_space(SPACE_2);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                render_header_badges(ui, actions);
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                icon(ui, IconKind::Globe, 16.0, p.accent);
                ui.label(
                    RichText::new(translate(locale, "gui.dest.map.title", &[]))
                        .size(FONT_TITLE)
                        .strong()
                        .color(p.text_primary),
                );
                render_header_badges(ui, actions);
            });
        }
        ui.add_space(SPACE_1);
        ui.add(
            egui::Label::new(
                RichText::new(translate(locale, "gui.dest.map.subtitle", &[]))
                    .size(FONT_META)
                    .color(p.text_secondary),
            )
            .wrap(),
        );
        ui.add_space(SPACE_3);

        let stacked = tier == ViewportTier::Narrow || ui.available_width() < 740.0;
        if stacked {
            for (idx, r) in observed_rows.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(SPACE_2);
                }
                let mut d = r.destination.clone();
                d.set_show_ip(show_ip);
                let bg = if d.has_risk_markers() {
                    p.warning_bg.gamma_multiply(0.45)
                } else {
                    p.card_alt
                };
                egui::Frame::none()
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .rounding(Rounding::same(RADIUS_MD))
                    .inner_margin(Margin::same(SPACE_3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                            ui.label(
                                RichText::new(service_name(&r.target))
                                    .size(FONT_BODY)
                                    .strong()
                                    .color(p.text_primary),
                            );
                            render_pill(
                                ui,
                                &peer_role_label(d.peer_role, locale, show_tech),
                                if d.peer_role == PeerRole::ProxyNode {
                                    p.info_fg
                                } else {
                                    p.text_secondary
                                },
                                if d.peer_role == PeerRole::ProxyNode {
                                    p.info_bg
                                } else {
                                    p.card
                                },
                                p.border,
                            );
                        });
                        let markers: Vec<&'static str> = d.markers().collect();
                        if !markers.is_empty() {
                            ui.add_space(SPACE_1);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                                for marker in markers {
                                    let pill = render_pill(
                                        ui,
                                        &dest_marker_label(marker, locale, show_tech),
                                        p.warning_fg,
                                        p.warning_bg,
                                        p.warning_fg,
                                    );
                                    if show_tech {
                                        pill.on_hover_text(marker);
                                    }
                                }
                            });
                        }
                        ui.add_space(SPACE_1);
                        ui.label(
                            RichText::new(format!(
                                "{}：{}",
                                translate(locale, "gui.dest.col.resolved", &[]),
                                format_resolved_summary(&d, locale, show_ip)
                            ))
                            .size(FONT_META)
                            .color(p.text_secondary),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{}：{}",
                                translate(locale, "gui.dest.col.peer", &[]),
                                format_peer_summary(&d, locale, show_ip)
                            ))
                            .size(FONT_META)
                            .color(p.text_primary),
                        );
                        let expected_str = d.expected_country.as_deref().unwrap_or("—");
                        ui.label(
                            RichText::new(format!(
                                "{}：{} · {}",
                                translate(locale, "gui.dest.col.consistency", &[]),
                                expected_str,
                                comparison_label(d.region_consistency, locale, show_tech)
                            ))
                            .size(FONT_META)
                            .color(p.text_muted),
                        );
                    });
            }
        } else {
            let outer_w = ui.available_width();
            let col_gap = SPACE_2;
            let w_svc = 136.0_f32;
            let w_role = 132.0_f32;
            let w_res = 160.0_f32;
            let w_peer = 168.0_f32;
            let w_cmp = 128.0_f32;
            let fixed = w_svc + w_role + w_res + w_peer + w_cmp + col_gap * 5.0;
            let w_risk = (outer_w - SPACE_4 - 6.0 - fixed).max(160.0);
            let widths = [w_svc, w_role, w_res, w_peer, w_cmp, w_risk];
            let total_w: f32 = widths.iter().sum::<f32>() + col_gap * 5.0 + SPACE_4;
            let headers = [
                translate(locale, "gui.matrix.col.service", &[]),
                translate(locale, "gui.dest.col.role", &[]),
                translate(locale, "gui.dest.col.resolved", &[]),
                translate(locale, "gui.dest.col.peer", &[]),
                translate(locale, "gui.dest.col.consistency", &[]),
                translate(locale, "gui.dest.col.risk", &[]),
            ];
            egui::Frame::none()
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .rounding(Rounding::same(RADIUS_MD))
                .show(ui, |ui| {
                    ui.set_max_width(outer_w);
                    ScrollArea::horizontal()
                        .id_salt("destination_map_hscroll")
                        .max_width(outer_w)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_min_width(total_w.min(outer_w - 2.0).max(total_w));
                            egui::Frame::none()
                                .fill(p.table_head_bg)
                                .inner_margin(Margin::symmetric(SPACE_2, SPACE_2))
                                .show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        ui.spacing_mut().item_spacing.x = col_gap;
                                        for (w, h) in widths.into_iter().zip(&headers) {
                                            cell(ui, w, 18.0, |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(h)
                                                            .size(FONT_META)
                                                            .strong()
                                                            .color(p.text_secondary),
                                                    )
                                                    .wrap_mode(egui::TextWrapMode::Extend),
                                                );
                                            });
                                        }
                                    });
                                });
                            for (idx, r) in observed_rows.iter().enumerate() {
                                let mut d = r.destination.clone();
                                d.set_show_ip(show_ip);
                                let bg = if d.has_risk_markers() {
                                    p.warning_bg.gamma_multiply(0.32)
                                } else if idx % 2 == 1 {
                                    p.table_even_bg
                                } else {
                                    p.card
                                };
                                egui::Frame::none()
                                    .fill(bg)
                                    .inner_margin(Margin::symmetric(SPACE_2, SPACE_2))
                                    .show(ui, |ui| {
                                        ui.horizontal_top(|ui| {
                                            ui.spacing_mut().item_spacing.x = col_gap;
                                            cell(ui, widths[0], 30.0, |ui| {
                                                let resp = ui.label(
                                                    RichText::new(service_name(&r.target))
                                                        .size(FONT_BODY)
                                                        .strong()
                                                        .color(p.text_primary),
                                                );
                                                if show_tech {
                                                    resp.on_hover_text(&r.target);
                                                }
                                            });
                                            cell(ui, widths[1], 30.0, |ui| {
                                                render_pill(
                                                    ui,
                                                    &peer_role_label(
                                                        d.peer_role,
                                                        locale,
                                                        show_tech,
                                                    ),
                                                    if d.peer_role == PeerRole::ProxyNode {
                                                        p.info_fg
                                                    } else {
                                                        p.text_secondary
                                                    },
                                                    if d.peer_role == PeerRole::ProxyNode {
                                                        p.info_bg
                                                    } else {
                                                        p.card_alt
                                                    },
                                                    p.border,
                                                );
                                            });
                                            cell(ui, widths[2], 30.0, |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(format_resolved_summary(
                                                            &d, locale, show_ip,
                                                        ))
                                                        .size(FONT_META)
                                                        .color(p.text_secondary),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                            cell(ui, widths[3], 30.0, |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(format_peer_summary(
                                                            &d, locale, show_ip,
                                                        ))
                                                        .size(FONT_META)
                                                        .strong()
                                                        .color(if d.has_risk_markers() {
                                                            p.warning_fg
                                                        } else {
                                                            p.text_primary
                                                        }),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                            cell(ui, widths[4], 30.0, |ui| {
                                                let cmp = if d.expected_country.is_some() {
                                                    d.region_consistency
                                                } else {
                                                    d.address_consistency
                                                };
                                                let txt = comparison_label(cmp, locale, show_tech);
                                                let color = match cmp {
                                                    Comparison::Mismatch => p.warning_fg,
                                                    Comparison::Match => p.ok_fg,
                                                    Comparison::ProxyNotComparable => p.info_fg,
                                                    Comparison::NotObserved => p.text_muted,
                                                };
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(txt)
                                                            .size(FONT_META)
                                                            .color(color),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                            cell(ui, widths[5], 30.0, |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing =
                                                        vec2(SPACE_1, 2.0);
                                                    let markers: Vec<&str> = d.markers().collect();
                                                    if !markers.is_empty() {
                                                        for m in markers {
                                                            let pill = render_pill(
                                                                ui,
                                                                &dest_marker_label(
                                                                    m, locale, show_tech,
                                                                ),
                                                                p.warning_fg,
                                                                p.warning_bg,
                                                                p.warning_fg,
                                                            );
                                                            if show_tech {
                                                                pill.on_hover_text(m);
                                                            }
                                                        }
                                                    } else if d.peer_role == PeerRole::ProxyNode {
                                                        render_pill(
                                                            ui,
                                                            &translate(
                                                                locale,
                                                                "gui.dest.proxy_layered_pill",
                                                                &[],
                                                            ),
                                                            p.info_fg,
                                                            p.info_bg,
                                                            p.info_fg,
                                                        );
                                                    } else {
                                                        ui.label(
                                                            RichText::new(translate(
                                                                locale,
                                                                "gui.dest.no_anomaly",
                                                                &[],
                                                            ))
                                                            .size(FONT_META)
                                                            .color(p.ok_fg),
                                                        );
                                                    }
                                                });
                                            });
                                        });
                                    });
                            }
                        });
                });
        }
    });
    ui.add_space(SPACE_4);
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    ui: &mut Ui,
    registry: &Registry,
    state: &mut AppState,
    theme: ThemeMode,
    tier: ViewportTier,
    table_density: &mut TableDensity,
    show_stat_cards: bool,
    show_tech: bool,
    show_ip: bool,
    group_filter: &mut Option<String>,
    actions: &mut Vec<UiAction>,
) {
    let p = Palette::for_theme(theme);
    let locale = state.current_locale();
    let group_filter_value = group_filter.clone();
    let matches_group = |target: &str| {
        group_filter_value
            .as_deref()
            .is_none_or(|g| target_group_label(registry, target, locale) == g)
    };
    if let Some(run) = state.active_run() {
        let mut dest_rows: Vec<&ResultRecord> = state
            .filtered_results(run)
            .into_iter()
            .filter(|r| matches_group(&r.target))
            .collect();
        dest_rows.sort_by_key(|r| priority(r));
        // beta2 修复：链路地图是「传输层细节」，不是第二张服务结果表。
        // 原型结果页只有一张服务列表；这里默认折叠，避免与服务矩阵重复、顶掉主列表。
        let observed = dest_rows
            .iter()
            .filter(|r| r.destination.has_observation())
            .count();
        let has_mismatch = dest_rows.iter().any(|r| r.destination.has_risk_markers());
        if observed > 0 {
            egui::CollapsingHeader::new(
                RichText::new(translate(
                    locale,
                    "gui.matrix.dest_details_toggle",
                    &[&observed.to_string()],
                ))
                .size(FONT_META)
                .color(p.text_secondary),
            )
            .id_salt("result_dest_details")
            // 有落点异常时默认展开（风险不能被折叠藏起来）；否则折叠避免与主列表重复。
            .default_open(has_mismatch)
            .show(ui, |ui| {
                render_destination_map_card(
                    ui, &dest_rows, locale, tier, show_tech, show_ip, p, actions,
                );
            });
        }
    }

    // ── 优化1 HTML 原型风格：顶部 4 卡可点击状态筛选条（本次选中 / 需关注 / 通过 / 待测／跳过）──
    if let Some(run) = state.active_run() {
        // Cards summarize only this run. The matrix below also shows tagged history.
        let all_results = run.current_run_results();
        let total_run_items = run.selected_ids.len().max(all_results.len());
        let attention_count = all_results.iter().filter(|r| r.state != State::Ok).count();
        let ok_count = all_results.len() - attention_count;
        let idle_count = total_run_items.saturating_sub(all_results.len());

        let stat_cards = [
            (
                ServiceFilterBucket::All,
                translate(locale, "gui.matrix.stat.all", &[]),
                total_run_items,
                p.text_primary,
            ),
            (
                ServiceFilterBucket::Attention,
                translate(locale, "gui.matrix.stat.attention", &[]),
                attention_count,
                if attention_count > 0 {
                    p.warning_fg
                } else {
                    p.text_primary
                },
            ),
            (
                ServiceFilterBucket::Ok,
                translate(locale, "gui.matrix.stat.ok", &[]),
                ok_count,
                if ok_count > 0 {
                    p.ok_fg
                } else {
                    p.text_primary
                },
            ),
            (
                ServiceFilterBucket::IdleOrSkipped,
                translate(locale, "gui.matrix.stat.idle", &[]),
                idle_count,
                p.text_secondary,
            ),
        ];

        if show_stat_cards {
            let mut clicked_bucket: Option<ServiceFilterBucket> = None;
            let cols = if ui.available_width() < 620.0 { 2 } else { 4 };
            for (row_idx, chunk) in stat_cards.chunks(cols).enumerate() {
                if row_idx > 0 {
                    ui.add_space(SPACE_2);
                }
                spaced_columns(ui, chunk.len(), SPACE_3, |col_ui, idx| {
                    let (bucket, label, count, num_col) = &chunk[idx];
                    let active = state.filter_bucket == *bucket;
                    let card_id = col_ui.make_persistent_id(("svc_stat_card", *bucket as u8));
                    let hovered = col_ui
                        .ctx()
                        .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));
                    let (fill, stroke, lbl_col) = if active {
                        (p.accent_soft, Stroke::new(1.5_f32, p.accent), p.accent)
                    } else if hovered {
                        (
                            p.surface_hover,
                            Stroke::new(1.0_f32, p.accent.gamma_multiply(0.6)),
                            p.text_primary,
                        )
                    } else {
                        (p.card, Stroke::new(1.0_f32, p.border), p.text_secondary)
                    };
                    let frame_resp = egui::Frame::none()
                        .fill(fill)
                        .stroke(stroke)
                        .rounding(Rounding::same(RADIUS_LG))
                        .inner_margin(Margin::symmetric(SPACE_3, SPACE_2))
                        .show(col_ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(label).size(FONT_META).strong().color(lbl_col));
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(count.to_string())
                                    .monospace()
                                    .strong()
                                    .size(FONT_DISPLAY)
                                    .color(if active { p.accent } else { *num_col }),
                            );
                        });
                    let click = col_ui
                        .interact(frame_resp.response.rect, card_id, Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    col_ui
                        .ctx()
                        .data_mut(|d| d.insert_temp(card_id, click.hovered()));
                    if click.clicked() {
                        clicked_bucket = Some(*bucket);
                    }
                });
            }
            if let Some(bucket) = clicked_bucket {
                state.filter_bucket = bucket;
                if bucket != ServiceFilterBucket::All {
                    state.filter_state = None;
                }
            }
            ui.add_space(SPACE_3);
        }
    }

    // ── 优化1 HTML 原型控制条（搜索 + 分组 + 排序 + 状态 | 需关注一键重测 + 极简/完整分段）──
    let total_results_count = state
        .active_run()
        .map(|r| r.ordered_results().len())
        .unwrap_or(0);
    let total_run_count =
        total_results_count + state.active_run().map_or(0, |r| open_rows(r).len());
    let is_running = state.active_run().is_some_and(|r| r.running);
    let is_fixture_run = state.active_run().is_some_and(|r| r.is_fixture);
    let is_autonomous = state
        .active_run()
        .and_then(|r| r.report.as_ref())
        .and_then(|rep| rep.origin.as_deref())
        == Some(ORIGIN_AGENT_AUTONOMOUS);

    if is_autonomous {
        let auto_lbl = if show_tech {
            format!(
                "{} ({ORIGIN_AGENT_AUTONOMOUS})",
                translate(locale, "gui.ai.badge.autonomous_run", &[])
            )
        } else {
            translate(locale, "gui.ai.badge.autonomous_run", &[])
        };
        render_pill(ui, &auto_lbl, p.warning_fg, p.warning_bg, p.warning_fg);
        ui.add_space(SPACE_2);
    }

    if total_run_count > 0 {
        let mut available_groups: Vec<String> = Vec::new();
        if let Some(run) = state.active_run() {
            let mut seen = std::collections::BTreeSet::new();
            for r in run.ordered_results() {
                seen.insert(target_group_label(registry, &r.target, locale));
            }
            for (id, _) in open_rows(run) {
                seen.insert(target_group_label(registry, id, locale));
            }
            available_groups = seen.into_iter().collect();
        }

        let attention_retry_ids: Vec<String> = if state.filter_bucket
            == ServiceFilterBucket::Attention
            && !is_fixture_run
            && !is_running
            && state.reprobe_selection.is_empty()
        {
            state
                .active_run()
                .map(|run| {
                    state
                        .filtered_results(run)
                        .into_iter()
                        .filter(|r| matches_group(&r.target))
                        .map(|r| r.target.clone())
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_2);
            let search_resp = ui.add(
                egui::TextEdit::singleline(&mut state.search_query)
                    .desired_width(if tier == ViewportTier::Narrow {
                        148.0
                    } else {
                        180.0
                    })
                    .hint_text(translate(locale, "gui.matrix.search_hint", &[])),
            );
            if tier == ViewportTier::Narrow && search_resp.has_focus() {
                search_resp.scroll_to_me(Some(Align::Center));
            }
            let all_grp_lbl = translate(locale, "gui.matrix.group.all", &[]);
            let grp_text = group_filter.clone().unwrap_or_else(|| all_grp_lbl.clone());
            egui::ComboBox::from_id_salt("svc_group_filter")
                .selected_text(grp_text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(group_filter, None, &all_grp_lbl);
                    for g in &available_groups {
                        ui.selectable_value(group_filter, Some(g.clone()), g);
                    }
                });
            let sort_lbl = match state.sort_order {
                ServiceSortOrder::AttentionFirst => {
                    translate(locale, "gui.matrix.sort.attention", &[])
                }
                ServiceSortOrder::SelectionOrder => {
                    translate(locale, "gui.matrix.sort.source", &[])
                }
                ServiceSortOrder::NameOrder => translate(locale, "gui.matrix.sort.name", &[]),
                ServiceSortOrder::NewestFirst => translate(locale, "gui.matrix.sort.newest", &[]),
            };
            ui.add_enabled_ui(!is_running, |ui| {
                egui::ComboBox::from_id_salt("svc_sort_order")
                    .selected_text(sort_lbl)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut state.sort_order,
                            ServiceSortOrder::AttentionFirst,
                            translate(locale, "gui.matrix.sort.attention", &[]),
                        );
                        ui.selectable_value(
                            &mut state.sort_order,
                            ServiceSortOrder::SelectionOrder,
                            translate(locale, "gui.matrix.sort.source", &[]),
                        );
                        ui.selectable_value(
                            &mut state.sort_order,
                            ServiceSortOrder::NameOrder,
                            translate(locale, "gui.matrix.sort.name", &[]),
                        );
                        ui.selectable_value(
                            &mut state.sort_order,
                            ServiceSortOrder::NewestFirst,
                            translate(locale, "gui.matrix.sort.newest", &[]),
                        );
                    });
            });
            let all_states_lbl = translate(locale, "gui.matrix.all_states", &[]);
            let selected_state_text = state
                .filter_state
                .map(|s| state_badge(s, theme).label(locale))
                .unwrap_or_else(|| all_states_lbl.clone());
            egui::ComboBox::from_id_salt("state_filter")
                .selected_text(selected_state_text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.filter_state, None, &all_states_lbl);
                    for s in State::ALL {
                        if ui
                            .selectable_value(
                                &mut state.filter_state,
                                Some(s),
                                state_badge(s, theme).label(locale),
                            )
                            .clicked()
                        {
                            state.filter_bucket = ServiceFilterBucket::All;
                        }
                    }
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = SPACE_2;
                // 极简卡片 / 完整列表分段切换（视觉从左到右：极简 | 完整）
                egui::Frame::none()
                    .fill(p.card_alt)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .rounding(Rounding::same(RADIUS_MD))
                    .inner_margin(Margin::same(2.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (vm, key) in [
                                (ServiceViewMode::Table, "gui.matrix.view.table"),
                                (ServiceViewMode::Cards, "gui.matrix.view.cards"),
                            ] {
                                let active = state.service_view_mode == vm;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(translate(locale, key, &[]))
                                                .size(FONT_META)
                                                .strong()
                                                .color(if active {
                                                    p.accent
                                                } else {
                                                    p.text_secondary
                                                }),
                                        )
                                        .fill(if active {
                                            p.card
                                        } else {
                                            egui::Color32::TRANSPARENT
                                        })
                                        .stroke(if active {
                                            Stroke::new(1.0_f32, p.border_subtle)
                                        } else {
                                            Stroke::NONE
                                        })
                                        .rounding(Rounding::same(RADIUS_SM))
                                        .min_size(vec2(52.0, 26.0)),
                                    )
                                    .clicked()
                                {
                                    state.service_view_mode = vm;
                                }
                            }
                        });
                    });

                if state.service_view_mode == ServiceViewMode::Table && tier != ViewportTier::Narrow
                {
                    egui::Frame::none()
                        .fill(p.card_alt)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .rounding(Rounding::same(RADIUS_SM))
                        .inner_margin(Margin::same(2.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for preset in [TableDensity::Compact, TableDensity::Comfortable] {
                                    let active = *table_density == preset;
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(preset.label_localized(locale))
                                                    .size(FONT_META)
                                                    .color(if active {
                                                        p.accent
                                                    } else {
                                                        p.text_secondary
                                                    }),
                                            )
                                            .fill(if active {
                                                p.accent_soft
                                            } else {
                                                egui::Color32::TRANSPARENT
                                            })
                                            .stroke(Stroke::NONE)
                                            .rounding(Rounding::same(4.0))
                                            .min_size(vec2(42.0, 24.0)),
                                        )
                                        .on_hover_text(translate(
                                            locale,
                                            "gui.matrix.density_tip",
                                            &[],
                                        ))
                                        .clicked()
                                    {
                                        *table_density = preset;
                                    }
                                }
                            });
                        });
                }

                // 原型控制条右侧：运行中显示取消；筛选「需关注」且非 fixture 时显示「重测这 N 项」
                if is_running {
                    if btn_outlined(
                        ui,
                        p,
                        &translate(locale, "gui.action.cancel_check", &[]),
                        true,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::CancelActiveRun);
                    }
                } else if !attention_retry_ids.is_empty() {
                    let retry_lbl = translate(
                        locale,
                        "gui.matrix.retry_filtered",
                        &[&attention_retry_ids.len().to_string()],
                    );
                    if btn_outlined(ui, p, &retry_lbl, true).clicked() {
                        actions.push(UiAction::RunReprobeTargets(attention_retry_ids));
                    }
                }
            });
        });
    }

    ui.add_space(SPACE_2);
    let Some(run) = state.active_run() else {
        subtle_well_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(translate(locale, "gui.matrix.empty_idle", &[]))
                    .size(FONT_BODY)
                    .color(p.text_secondary),
            );
        });
        return;
    };

    let only_inherited_id = ui.make_persistent_id(("matrix_only_inherited", run.run_id.as_str()));
    let mut only_inherited: bool = ui
        .ctx()
        .data(|d| d.get_temp(only_inherited_id))
        .unwrap_or(false);

    // L1：结果页顶部「来源提示条」（局部重测 / 含历史保留结果时，显式交代本轮新记录 vs 保留历史及来源轮次 + 「按来源查看」）
    if show_stat_cards && (run.reprobe_from.is_some() || run.has_inherited_results()) {
        let total_res = run.ordered_results().len();
        let inherited_n = run.inherited_count();
        let fresh_n = total_res.saturating_sub(inherited_n);
        let cur_ord = state
            .run_ordinal(&run.run_id)
            .map(|n| format!("{n:02}"))
            .unwrap_or_else(|| "01".to_string());
        let parent_ord = run
            .reprobe_from
            .as_deref()
            .and_then(|pid| state.run_ordinal(pid))
            .map(|n| format!("{n:02}"))
            .unwrap_or_else(|| "—".to_string());
        render_admonition(ui, p.info_bg, p.info_fg, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                ui.label(
                    RichText::new(translate(
                        locale,
                        "gui.matrix.source_banner.title",
                        &[&fresh_n.to_string(), &inherited_n.to_string()],
                    ))
                    .size(FONT_BODY)
                    .strong()
                    .color(p.text_primary),
                );
                ui.label(
                    RichText::new(translate(
                        locale,
                        "gui.matrix.source_banner.runs",
                        &[&cur_ord, &parent_ord],
                    ))
                    .size(FONT_META)
                    .color(p.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let btn_key = if only_inherited {
                        "gui.matrix.source_banner.btn_all"
                    } else {
                        "gui.matrix.source_banner.btn_inherited"
                    };
                    if btn_outlined(ui, p, &translate(locale, btn_key, &[]), true).clicked() {
                        only_inherited = !only_inherited;
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(only_inherited_id, only_inherited));
                    }
                });
            });
        });
        ui.add_space(SPACE_2);
    }

    let mut rows: Vec<&ResultRecord> = state
        .filtered_results(run)
        .into_iter()
        .filter(|r| matches_group(&r.target))
        .filter(|r| !only_inherited || run.is_inherited_result(&r.target))
        .collect();
    if !run.running {
        sort_result_rows(&mut rows, run, state.sort_order);
    }

    let open_rows = if only_inherited {
        Vec::new()
    } else {
        filtered_open_rows(run, state, matches_group)
    };
    let shown_count = rows.len() + open_rows.len();
    let any_filter = state.has_active_filters() || group_filter.is_some() || only_inherited;
    let can_select_reprobe = !is_fixture_run;
    let can_launch_reprobe = !is_fixture_run && !is_running;
    let mut visible_selectable_ids: Vec<String> = Vec::with_capacity(shown_count);
    for r in &rows {
        visible_selectable_ids.push(r.target.clone());
    }
    for (tid, _) in &open_rows {
        visible_selectable_ids.push((*tid).to_string());
    }
    let attention_visible_ids: Vec<String> = rows
        .iter()
        .filter(|r| r.state != State::Ok)
        .map(|r| r.target.clone())
        .collect();
    let (reprobe_total, reprobe_visible, reprobe_hidden) =
        state.reprobe_selection_counts(&visible_selectable_ids);
    let visible_check_state =
        CheckState::from_counts(reprobe_visible, visible_selectable_ids.len());

    // ── 显示元信息条（当前显示 X 项 · 本轮 Y 项 + 局部重测继承提示 + 快捷勾选 + 清除筛选）──
    if total_run_count > 0 && (show_stat_cards || any_filter || total_run_count > 1) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
            let s_cnt = shown_count.to_string();
            let t_cnt = total_run_count.to_string();
            ui.label(
                RichText::new(translate(
                    locale,
                    "gui.matrix.meta.showing",
                    &[&s_cnt, &t_cnt],
                ))
                .size(FONT_META)
                .color(p.text_muted),
            );
            if let Some(parent_id) = run.reprobe_from.as_deref() {
                let parent_ord = state
                    .run_ordinal(parent_id)
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| parent_id.to_string());
                let rep_n = run.reprobe_targets.len().to_string();
                render_pill(
                    ui,
                    &translate(
                        locale,
                        "gui.matrix.reprobe_inherited_badge",
                        &[&parent_ord, &rep_n],
                    ),
                    p.info_fg,
                    p.info_bg,
                    p.info_fg,
                );
            }
            if can_select_reprobe && reprobe_total == 0 && !visible_selectable_ids.is_empty() {
                if ui
                    .link(
                        RichText::new(translate(
                            locale,
                            "gui.matrix.reprobe_select_visible",
                            &[&visible_selectable_ids.len().to_string()],
                        ))
                        .size(FONT_META)
                        .color(p.accent),
                    )
                    .clicked()
                {
                    actions.push(UiAction::ToggleReprobeVisible(
                        visible_selectable_ids.clone(),
                    ));
                }
                if !attention_visible_ids.is_empty()
                    && state.filter_bucket != ServiceFilterBucket::Attention
                    && ui
                        .link(
                            RichText::new(translate(
                                locale,
                                "gui.matrix.reprobe_select_attention",
                                &[&attention_visible_ids.len().to_string()],
                            ))
                            .size(FONT_META)
                            .color(p.warning_fg),
                        )
                        .clicked()
                {
                    actions.push(UiAction::SetReprobeSelection(attention_visible_ids.clone()));
                }
            }
            if any_filter {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .link(
                            RichText::new(translate(locale, "gui.matrix.clear_filter", &[]))
                                .size(FONT_META)
                                .color(p.accent),
                        )
                        .clicked()
                    {
                        *group_filter = None;
                        actions.push(UiAction::ClearFilters);
                    }
                });
            }
        });
        ui.add_space(SPACE_2);
    }

    // ── 批量重测选中操作条（非 fixture 且已勾选 ≥1 项时常驻显眼提示，运行中禁用但不消失）───
    if can_select_reprobe && reprobe_total > 0 {
        egui::Frame::none()
            .fill(p.accent_soft)
            .stroke(Stroke::new(1.0_f32, p.accent))
            .rounding(Rounding::same(RADIUS_MD))
            .inner_margin(Margin::symmetric(SPACE_3, SPACE_2))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(SPACE_2, SPACE_1);
                    if !visible_selectable_ids.is_empty()
                        && render_checkbox(ui, p, visible_check_state, true)
                            .on_hover_text(translate(locale, "gui.matrix.reprobe_header_hint", &[]))
                            .clicked()
                    {
                        actions.push(UiAction::ToggleReprobeVisible(
                            visible_selectable_ids.clone(),
                        ));
                    }
                    ui.label(
                        RichText::new(translate(
                            locale,
                            "gui.matrix.reprobe_bar_count",
                            &[&reprobe_total.to_string()],
                        ))
                        .size(FONT_BODY)
                        .strong()
                        .color(p.text_primary),
                    );
                    if reprobe_hidden > 0 {
                        ui.label(
                            RichText::new(translate(
                                locale,
                                "gui.matrix.reprobe_bar_hidden",
                                &[&reprobe_hidden.to_string()],
                            ))
                            .size(FONT_META)
                            .color(p.text_secondary),
                        );
                    }
                    let run_lbl = translate(
                        locale,
                        "gui.matrix.reprobe_selected",
                        &[&reprobe_total.to_string()],
                    );
                    let run_resp = btn_filled(ui, p, &run_lbl, can_launch_reprobe);
                    let run_resp = if !can_launch_reprobe {
                        run_resp.on_disabled_hover_text(translate(
                            locale,
                            "gui.matrix.reprobe_running_hint",
                            &[],
                        ))
                    } else {
                        run_resp
                    };
                    if run_resp.clicked() {
                        actions.push(UiAction::RunReprobeTargets(state.reprobe_targets()));
                    }
                    if reprobe_visible < visible_selectable_ids.len()
                        && btn_outlined(
                            ui,
                            p,
                            &translate(
                                locale,
                                "gui.matrix.reprobe_select_visible",
                                &[&visible_selectable_ids.len().to_string()],
                            ),
                            true,
                        )
                        .clicked()
                    {
                        actions.push(UiAction::ToggleReprobeVisible(
                            visible_selectable_ids.clone(),
                        ));
                    }
                    if reprobe_hidden > 0 && reprobe_visible > 0 {
                        let visible_only: Vec<String> = visible_selectable_ids
                            .iter()
                            .filter(|id| state.reprobe_selection.contains(*id))
                            .cloned()
                            .collect();
                        if ui
                            .link(
                                RichText::new(translate(
                                    locale,
                                    "gui.matrix.reprobe_keep_visible",
                                    &[&reprobe_visible.to_string()],
                                ))
                                .size(FONT_META)
                                .color(p.accent),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::SetReprobeSelection(visible_only));
                        }
                    }
                    if ui
                        .link(
                            RichText::new(translate(locale, "gui.matrix.reprobe_clear", &[]))
                                .size(FONT_META)
                                .color(p.text_secondary),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::ClearReprobeSelection);
                    }
                });
            });
        ui.add_space(SPACE_2);
    }

    if shown_count == 0 {
        subtle_well_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if any_filter {
                ui.label(
                    RichText::new(translate(locale, "gui.matrix.empty_filtered", &[]))
                        .size(FONT_BODY)
                        .color(p.text_secondary),
                );
                ui.add_space(SPACE_2);
                if btn_outlined(
                    ui,
                    p,
                    &translate(locale, "gui.matrix.clear_filter", &[]),
                    true,
                )
                .clicked()
                {
                    *group_filter = None;
                    actions.push(UiAction::ClearFilters);
                }
            } else {
                let msg_key = if run.is_zero_admission_online() {
                    "gui.matrix.empty_zero_admission"
                } else if run.running {
                    "gui.matrix.empty_running"
                } else {
                    "gui.matrix.empty_none"
                };
                ui.label(
                    RichText::new(translate(locale, msg_key, &[]))
                        .size(FONT_BODY)
                        .color(p.text_secondary),
                );
                ui.add_space(SPACE_2);
                ui.horizontal_wrapped(|ui| {
                    if btn_outlined(
                        ui,
                        p,
                        &translate(locale, "gui.matrix.btn.coverage", &[]),
                        true,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::SwitchTab(ActiveTab::Coverage));
                    }
                    if ui
                        .link(translate(locale, "gui.matrix.btn.demo_books", &[]))
                        .clicked()
                    {
                        actions.push(UiAction::RunScenario(
                            crate::commands::OfflineScenario::BooksAndSharedCdnGuard,
                        ));
                    }
                });
            }
        });
        return;
    }

    let mut toggled_elig: Option<String> = None;
    let user_imp_lbl = translate(locale, "gui.matrix.user_imported", &[]);
    let selected_target_id = state.selected_target_id.clone();

    // L4：长结果列表按 35 项/页分页（切页保留已选重测集合与筛选状态）
    const RESULTS_PAGE_SIZE: usize = 35;
    let page_mem_id = ui.make_persistent_id(("matrix_results_page", run.run_id.as_str()));
    let mut results_page: usize = ui.ctx().data(|d| d.get_temp(page_mem_id)).unwrap_or(0);
    let total_pages = shown_count.div_ceil(RESULTS_PAGE_SIZE).max(1);
    if results_page >= total_pages {
        results_page = total_pages - 1;
    }
    let page_start = results_page * RESULTS_PAGE_SIZE;
    let page_end = (page_start + RESULTS_PAGE_SIZE).min(shown_count);
    let r_len = rows.len();
    let rows_slice_start = page_start.min(r_len);
    let rows_slice_end = page_end.min(r_len);
    let rows = &rows[rows_slice_start..rows_slice_end];
    let open_slice_start = page_start.saturating_sub(r_len).min(open_rows.len());
    let open_slice_end = page_end.saturating_sub(r_len).min(open_rows.len());
    let open_rows = &open_rows[open_slice_start..open_slice_end];

    // 零准入在线运行：即使下方列出了全部已跳过目标，仍在顶部给出诚实说明与离线演示入口。
    if run.is_zero_admission_online() && rows.is_empty() {
        render_admonition(ui, p.info_bg, p.info_fg, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(translate(locale, "gui.matrix.empty_zero_admission", &[]))
                        .size(FONT_META)
                        .color(p.text_primary),
                )
                .wrap(),
            );
            ui.add_space(SPACE_2);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(SPACE_3, SPACE_1);
                if btn_outlined(
                    ui,
                    p,
                    &translate(locale, "gui.matrix.btn.coverage", &[]),
                    true,
                )
                .clicked()
                {
                    actions.push(UiAction::SwitchTab(ActiveTab::Coverage));
                }
                if ui
                    .link(translate(locale, "gui.matrix.btn.demo_books", &[]))
                    .clicked()
                {
                    actions.push(UiAction::RunScenario(
                        crate::commands::OfflineScenario::BooksAndSharedCdnGuard,
                    ));
                }
            });
        });
        ui.add_space(SPACE_2);
    }

    // ── 视图 1：极简卡片网格（严格对齐优化1 HTML 原型 `.results` / `.result-card`）────────
    if state.service_view_mode == ServiceViewMode::Cards {
        let avail_w = ui.available_width();
        let cols = if avail_w >= 860.0 {
            3
        } else if avail_w >= 360.0 {
            2
        } else {
            1
        };
        let compact_card = avail_w < 460.0;

        enum CardEntry<'a> {
            Result(&'a ResultRecord),
            Open(&'a str, OpenRow<'a>),
        }
        let mut entries: Vec<CardEntry<'_>> = rows.iter().copied().map(CardEntry::Result).collect();
        for (tid, row) in open_rows {
            entries.push(CardEntry::Open(tid, *row));
        }

        for (chunk_idx, chunk) in entries.chunks(cols).enumerate() {
            if chunk_idx > 0 {
                ui.add_space(if compact_card { SPACE_2 } else { SPACE_3 });
            }
            spaced_columns(
                ui,
                cols,
                if compact_card { SPACE_2 } else { SPACE_3 },
                |col_ui, idx| {
                    let Some(entry) = chunk.get(idx) else {
                        return;
                    };
                    match entry {
                        CardEntry::Result(r) => {
                            let is_selected =
                                selected_target_id.as_deref() == Some(r.target.as_str());
                            let is_checked =
                                can_select_reprobe && state.reprobe_selection.contains(&r.target);
                            let card_id = col_ui.make_persistent_id(("svc_card", &r.target));
                            let hovered = col_ui
                                .ctx()
                                .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));
                            let (fill, stroke) = match (is_selected, is_checked, hovered) {
                                (true, true, _) => (p.accent_soft, Stroke::new(2.0_f32, p.accent)),
                                (true, false, _) => (p.accent_soft, Stroke::new(1.5_f32, p.accent)),
                                (false, true, _) => (
                                    p.accent_soft.gamma_multiply(0.55),
                                    Stroke::new(1.5_f32, p.accent),
                                ),
                                (false, false, true) => (
                                    p.surface_hover,
                                    Stroke::new(1.0_f32, p.accent.gamma_multiply(0.65)),
                                ),
                                (false, false, false) => (p.card, Stroke::new(1.0_f32, p.border)),
                            };
                            let mut cb_clicked = false;
                            let mut cb_rect: Option<Rect> = None;
                            let frame_resp = egui::Frame::none()
                                .fill(fill)
                                .stroke(stroke)
                                .rounding(Rounding::same(RADIUS_LG))
                                .inner_margin(Margin::same(if compact_card {
                                    SPACE_2
                                } else {
                                    SPACE_3
                                }))
                                .show(col_ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_min_height(if compact_card { 104.0 } else { 114.0 });
                                    // 行 1：[可选极小勾选框] + 固定 28×28 图标块 + 完整服务名 + 右侧地区徽章/未观测
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = SPACE_2;
                                        if can_select_reprobe {
                                            let cb = render_checkbox(
                                                ui,
                                                p,
                                                CheckState::from_bool(is_checked),
                                                true,
                                            )
                                            .on_hover_text(translate(
                                                locale,
                                                "gui.matrix.reprobe_toggle_hint",
                                                &[],
                                            ));
                                            cb_rect = Some(cb.rect);
                                            if cb.clicked() {
                                                cb_clicked = true;
                                                actions.push(UiAction::ToggleReprobeSelection(
                                                    r.target.clone(),
                                                ));
                                            }
                                        }
                                        if !compact_card {
                                            render_service_mark(ui, &r.target, p);
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(service_name(&r.target))
                                                    .size(if compact_card {
                                                        FONT_META
                                                    } else {
                                                        FONT_BODY
                                                    })
                                                    .strong()
                                                    .color(p.text_primary),
                                            )
                                            .selectable(false)
                                            .truncate(),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                render_region_badge(
                                                    ui,
                                                    r.service_observed.observed_country.as_deref(),
                                                    p,
                                                    locale,
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(SPACE_2);
                                    // 行 2：9 态状态徽章 + 右侧 ↗ 详情引导箭头（无拥挤按钮，重测收进右侧详情）
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = SPACE_2;
                                        render_state_badge(ui, r.state, theme, locale, true);
                                        if is_checked {
                                            render_pill(
                                                ui,
                                                &translate(
                                                    locale,
                                                    "gui.matrix.reprobe_selected_badge",
                                                    &[],
                                                ),
                                                p.accent,
                                                p.card,
                                                p.accent,
                                            );
                                        }
                                        if r.origin.as_deref() == Some(ORIGIN_USER_IMPORTED) {
                                            render_pill(
                                                ui,
                                                &user_imp_lbl,
                                                p.warning_fg,
                                                p.warning_bg,
                                                p.warning_fg,
                                            );
                                        }
                                        if !compact_card {
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new("↗")
                                                                .size(FONT_TITLE)
                                                                .color(p.accent),
                                                        )
                                                        .selectable(false),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                    ui.add_space(SPACE_2);
                                    // 行 3：简洁一行原因（edition-only 场景展示「仅观察到服务版次 XX，服务地区未观测」）
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(summary(r, locale))
                                                .size(FONT_META)
                                                .color(p.text_secondary),
                                        )
                                        .selectable(false)
                                        .wrap(),
                                    );
                                });
                            let card_click = col_ui
                                .interact(frame_resp.response.rect, card_id, Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let pointer_on_cb = cb_rect.is_some_and(|rc| {
                                card_click
                                    .interact_pointer_pos()
                                    .is_some_and(|pt| rc.contains(pt))
                            });
                            col_ui
                                .ctx()
                                .data_mut(|d| d.insert_temp(card_id, card_click.hovered()));
                            if !cb_clicked && !pointer_on_cb && card_click.clicked() {
                                actions.push(UiAction::SelectTarget(r.target.clone()));
                            }
                        }
                        CardEntry::Open(tid, row) => {
                            let is_selected = selected_target_id.as_deref() == Some(*tid);
                            let is_checked =
                                can_select_reprobe && state.reprobe_selection.contains(*tid);
                            let card_id = col_ui.make_persistent_id(("svc_card_skip", *tid));
                            let hovered = col_ui
                                .ctx()
                                .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));
                            let (fill, stroke) = match (is_selected, is_checked, hovered) {
                                (true, true, _) => (p.accent_soft, Stroke::new(2.0_f32, p.accent)),
                                (true, false, _) => (p.accent_soft, Stroke::new(1.5_f32, p.accent)),
                                (false, true, _) => (
                                    p.accent_soft.gamma_multiply(0.55),
                                    Stroke::new(1.5_f32, p.accent),
                                ),
                                (false, false, true) => (
                                    p.surface_hover,
                                    Stroke::new(1.0_f32, p.accent.gamma_multiply(0.6)),
                                ),
                                (false, false, false) => {
                                    (p.card_alt, Stroke::new(1.0_f32, p.border_subtle))
                                }
                            };
                            let mut cb_clicked = false;
                            let mut cb_rect: Option<Rect> = None;
                            let frame_resp = egui::Frame::none()
                                .fill(fill)
                                .stroke(stroke)
                                .rounding(Rounding::same(RADIUS_LG))
                                .inner_margin(Margin::same(if compact_card {
                                    SPACE_2
                                } else {
                                    SPACE_3
                                }))
                                .show(col_ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_min_height(if compact_card { 104.0 } else { 114.0 });
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = SPACE_2;
                                        if can_select_reprobe {
                                            let cb = render_checkbox(
                                                ui,
                                                p,
                                                CheckState::from_bool(is_checked),
                                                true,
                                            )
                                            .on_hover_text(translate(
                                                locale,
                                                "gui.matrix.reprobe_toggle_hint",
                                                &[],
                                            ));
                                            cb_rect = Some(cb.rect);
                                            if cb.clicked() {
                                                cb_clicked = true;
                                                actions.push(UiAction::ToggleReprobeSelection(
                                                    (*tid).to_string(),
                                                ));
                                            }
                                        }
                                        if !compact_card {
                                            render_service_mark(ui, tid, p);
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(service_name(tid))
                                                    .size(if compact_card {
                                                        FONT_META
                                                    } else {
                                                        FONT_BODY
                                                    })
                                                    .strong()
                                                    .color(p.text_primary),
                                            )
                                            .selectable(false)
                                            .truncate(),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                render_region_badge(ui, None, p, locale);
                                            },
                                        );
                                    });
                                    ui.add_space(SPACE_2);
                                    ui.horizontal(|ui| {
                                        render_pill(
                                            ui,
                                            &format!("· {}", row.label(locale)),
                                            p.text_secondary,
                                            p.card,
                                            p.border,
                                        );
                                        if !compact_card {
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new("↗")
                                                                .size(FONT_TITLE)
                                                                .color(p.text_muted),
                                                        )
                                                        .selectable(false),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                    ui.add_space(SPACE_2);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(row.detail(locale))
                                                .size(FONT_META)
                                                .color(p.text_muted),
                                        )
                                        .selectable(false)
                                        .wrap(),
                                    );
                                });
                            let card_click = col_ui
                                .interact(frame_resp.response.rect, card_id, Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let pointer_on_cb = cb_rect.is_some_and(|rc| {
                                card_click
                                    .interact_pointer_pos()
                                    .is_some_and(|pt| rc.contains(pt))
                            });
                            col_ui
                                .ctx()
                                .data_mut(|d| d.insert_temp(card_id, card_click.hovered()));
                            if !cb_clicked && !pointer_on_cb && card_click.clicked() {
                                actions.push(UiAction::SelectTarget((*tid).to_string()));
                            }
                        }
                    }
                },
            );
        }
        return;
    }

    // ── 视图 2：完整列表（宽屏严格 4 列无操作列；窄屏/移动端对齐原型 `@media(max-width:650px)` 两列 data-label 卡）──
    let col_labels = [
        translate(locale, "gui.matrix.col.service", &[]),
        translate(locale, "gui.matrix.col.reach_verdict", &[]),
        translate(locale, "gui.matrix.col.region", &[]),
        translate(locale, "gui.matrix.col.execution", &[]),
    ];
    let stacked = tier == ViewportTier::Narrow || ui.available_width() < 640.0;
    if stacked {
        for (idx, r) in rows.iter().enumerate() {
            if idx > 0 {
                ui.add_space(SPACE_2);
            }
            ui.push_id(&r.target, |ui| {
                let is_selected = selected_target_id.as_deref() == Some(r.target.as_str());
                let is_checked = can_select_reprobe && state.reprobe_selection.contains(&r.target);
                let card_id = ui.make_persistent_id(("svc_mobile_row", &r.target));
                let hovered = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));
                let row_bg = if is_selected {
                    p.accent_soft
                } else if is_checked {
                    p.accent_soft.gamma_multiply(0.55)
                } else if hovered {
                    p.surface_hover
                } else {
                    p.card
                };
                let elig_expanded = state.expanded_eligibility.contains(&r.target);
                let grp_label = target_group_label(registry, &r.target, locale);
                let mut child_clicked = false;
                let mut child_rects: Vec<Rect> = Vec::new();
                let frame_resp = egui::Frame::none()
                    .fill(row_bg)
                    .stroke(Stroke::new(
                        if is_selected || is_checked {
                            1.5_f32
                        } else {
                            1.0_f32
                        },
                        if is_selected || is_checked {
                            p.accent
                        } else {
                            p.border
                        },
                    ))
                    .rounding(Rounding::same(RADIUS_LG))
                    .inner_margin(Margin::same(SPACE_3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // 第 1 行（2 列）：服务名称 | 可达性与判定
                        spaced_columns(ui, 2, SPACE_2, |col_ui, cidx| {
                            if cidx == 0 {
                                col_ui.label(
                                    RichText::new(&col_labels[0]).size(11.0).color(p.text_muted),
                                );
                                col_ui.add_space(2.0);
                                col_ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(SPACE_1, 2.0);
                                    if can_select_reprobe {
                                        let cb = render_checkbox(
                                            ui,
                                            p,
                                            CheckState::from_bool(is_checked),
                                            true,
                                        )
                                        .on_hover_text(translate(
                                            locale,
                                            "gui.matrix.reprobe_toggle_hint",
                                            &[],
                                        ));
                                        child_rects.push(cb.rect);
                                        if cb.clicked() {
                                            child_clicked = true;
                                            actions.push(UiAction::ToggleReprobeSelection(
                                                r.target.clone(),
                                            ));
                                        }
                                    }
                                    crate::brand_icons::paint_service_brand_icon(
                                        ui, &r.target, 22.0, p,
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(service_name(&r.target))
                                                .size(FONT_BODY)
                                                .strong()
                                                .color(p.text_primary),
                                        )
                                        .selectable(false)
                                        .wrap(),
                                    );
                                });
                                col_ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(SPACE_1, 2.0);
                                    ui.label(
                                        RichText::new(&grp_label)
                                            .size(FONT_META)
                                            .color(p.text_muted),
                                    );
                                    if r.origin.as_deref() == Some(ORIGIN_USER_IMPORTED) {
                                        render_pill(
                                            ui,
                                            &user_imp_lbl,
                                            p.warning_fg,
                                            p.warning_bg,
                                            p.warning_fg,
                                        );
                                    }
                                    if !r.eligibility_notes.is_empty() {
                                        let eb = eligibility_badge_button(
                                            ui,
                                            p,
                                            locale,
                                            r.eligibility_notes.len(),
                                            elig_expanded,
                                        );
                                        child_rects.push(eb.rect);
                                        if eb.clicked() {
                                            child_clicked = true;
                                            toggled_elig = Some(r.target.clone());
                                        }
                                    }
                                });
                            } else {
                                col_ui.label(
                                    RichText::new(&col_labels[1]).size(11.0).color(p.text_muted),
                                );
                                col_ui.add_space(2.0);
                                render_state_badge(col_ui, r.state, theme, locale, true);
                                col_ui.label(
                                    RichText::new(transport_brief(r, locale))
                                        .size(FONT_META)
                                        .color(p.text_secondary),
                                );
                            }
                        });
                        ui.add_space(SPACE_2);
                        // 第 2 行（2 列）：服务返回地区 | 检测执行
                        spaced_columns(ui, 2, SPACE_2, |col_ui, cidx| {
                            if cidx == 0 {
                                col_ui.label(
                                    RichText::new(&col_labels[2]).size(11.0).color(p.text_muted),
                                );
                                col_ui.add_space(2.0);
                                render_region_badge(
                                    col_ui,
                                    r.service_observed.observed_country.as_deref(),
                                    p,
                                    locale,
                                );
                            } else {
                                col_ui.label(
                                    RichText::new(&col_labels[3]).size(11.0).color(p.text_muted),
                                );
                                col_ui.add_space(2.0);
                                col_ui.label(
                                    RichText::new(execution_brief(r, run, locale))
                                        .size(FONT_META)
                                        .color(p.text_primary),
                                );
                                col_ui.add(
                                    egui::Label::new(
                                        RichText::new(summary(r, locale))
                                            .size(FONT_META)
                                            .color(p.text_secondary),
                                    )
                                    .selectable(false)
                                    .wrap(),
                                );
                            }
                        });
                        if let Some(note) = path_note(r) {
                            ui.add_space(SPACE_1);
                            ui.colored_label(p.warning_fg, note);
                        }
                        destination_row(ui, r, locale, show_tech, show_ip, p);
                        if elig_expanded && !r.eligibility_notes.is_empty() {
                            ui.add_space(SPACE_2);
                            render_eligibility_notes_panel(
                                ui,
                                &r.eligibility_notes,
                                locale,
                                p,
                                show_tech,
                            );
                        }
                    });
                let click = ui
                    .interact(frame_resp.response.rect, card_id, Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let pointer_on_child = click
                    .interact_pointer_pos()
                    .is_some_and(|pt| child_rects.iter().any(|rc| rc.contains(pt)));
                ui.ctx()
                    .data_mut(|d| d.insert_temp(card_id, click.hovered()));
                if !child_clicked && !pointer_on_child && click.clicked() {
                    actions.push(UiAction::SelectTarget(r.target.clone()));
                }
            });
        }
        for (tid, row) in open_rows {
            ui.add_space(SPACE_2);
            let is_selected = selected_target_id.as_deref() == Some(*tid);
            let is_checked = can_select_reprobe && state.reprobe_selection.contains(*tid);
            let card_id = ui.make_persistent_id(("svc_mobile_skip", *tid));
            let grp_label = target_group_label(registry, tid, locale);
            let mut cb_clicked = false;
            let mut cb_rect: Option<Rect> = None;
            let frame_resp = egui::Frame::none()
                .fill(if is_selected {
                    p.accent_soft
                } else if is_checked {
                    p.accent_soft.gamma_multiply(0.55)
                } else {
                    p.card_alt
                })
                .stroke(Stroke::new(
                    if is_selected || is_checked {
                        1.5_f32
                    } else {
                        1.0_f32
                    },
                    if is_selected || is_checked {
                        p.accent
                    } else {
                        p.border_subtle
                    },
                ))
                .rounding(Rounding::same(RADIUS_LG))
                .inner_margin(Margin::same(SPACE_3))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    spaced_columns(ui, 2, SPACE_2, |col_ui, cidx| {
                        if cidx == 0 {
                            col_ui.label(
                                RichText::new(&col_labels[0]).size(11.0).color(p.text_muted),
                            );
                            col_ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(SPACE_1, 2.0);
                                if can_select_reprobe {
                                    let cb = render_checkbox(
                                        ui,
                                        p,
                                        CheckState::from_bool(is_checked),
                                        true,
                                    )
                                    .on_hover_text(translate(
                                        locale,
                                        "gui.matrix.reprobe_toggle_hint",
                                        &[],
                                    ));
                                    cb_rect = Some(cb.rect);
                                    if cb.clicked() {
                                        cb_clicked = true;
                                        actions.push(UiAction::ToggleReprobeSelection(
                                            (*tid).to_string(),
                                        ));
                                    }
                                }
                                ui.label(
                                    RichText::new(service_name(tid))
                                        .strong()
                                        .color(p.text_primary),
                                );
                            });
                            col_ui.label(
                                RichText::new(&grp_label)
                                    .size(FONT_META)
                                    .color(p.text_muted),
                            );
                        } else {
                            col_ui.label(
                                RichText::new(&col_labels[1]).size(11.0).color(p.text_muted),
                            );
                            render_pill(
                                col_ui,
                                &format!("· {}", row.label(locale)),
                                p.text_secondary,
                                p.card,
                                p.border,
                            );
                        }
                    });
                    ui.add_space(SPACE_2);
                    spaced_columns(ui, 2, SPACE_2, |col_ui, cidx| {
                        if cidx == 0 {
                            col_ui.label(
                                RichText::new(&col_labels[2]).size(11.0).color(p.text_muted),
                            );
                            render_region_badge(col_ui, None, p, locale);
                        } else {
                            col_ui.label(
                                RichText::new(&col_labels[3]).size(11.0).color(p.text_muted),
                            );
                            col_ui.label(
                                RichText::new(row.detail(locale))
                                    .size(FONT_META)
                                    .color(p.text_muted),
                            );
                        }
                    });
                });
            let click = ui
                .interact(frame_resp.response.rect, card_id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let pointer_on_cb = cb_rect.is_some_and(|rc| {
                click
                    .interact_pointer_pos()
                    .is_some_and(|pt| rc.contains(pt))
            });
            if !cb_clicked && !pointer_on_cb && click.clicked() {
                actions.push(UiAction::SelectTarget((*tid).to_string()));
            }
        }
        if let Some(id) = toggled_elig {
            state.toggle_eligibility_expanded(&id);
        }
        if tier == ViewportTier::Narrow {
            ui.add_space(SPACE_4);
        }
        return;
    }

    // 桌面端完整列表：严格对齐优化1 HTML 原型 4 列（服务名称 / 可达性与判定 / 服务返回地区 / 检测执行），无操作列
    let col_gap = SPACE_2;
    let table_outer_w = ui.available_width();
    let avail_inner = (table_outer_w - SPACE_4 - col_gap * 3.0 - 4.0).max(560.0);
    let col_service = (avail_inner * 0.31).max(176.0);
    let col_verdict = (avail_inner * 0.30).max(168.0);
    let col_region = (avail_inner * 0.14).max(96.0);
    let col_exec = (avail_inner - col_service - col_verdict - col_region).max(150.0);
    let widths = [col_service, col_verdict, col_region, col_exec];
    let total_w: f32 = widths.iter().sum::<f32>() + col_gap * 3.0 + SPACE_4;
    let row_h = table_density.row_height();
    let v_pad = table_density.cell_v_pad();

    egui::Frame::none()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(RADIUS_LG))
        .show(ui, |ui| {
            ui.set_max_width(table_outer_w);
            ScrollArea::horizontal()
                .id_salt("service_matrix_hscroll")
                .max_width(table_outer_w)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_min_width(total_w.max(table_outer_w - 2.0));
                    // 固定表头（首列含三态全选复选框）
                    egui::Frame::none()
                        .fill(p.table_head_bg)
                        .inner_margin(Margin::symmetric(SPACE_2, SPACE_2))
                        .show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = col_gap;
                                for (col_idx, (w, header)) in
                                    widths.into_iter().zip(&col_labels).enumerate()
                                {
                                    cell(ui, w, 20.0, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = SPACE_2;
                                            if col_idx == 0
                                                && can_select_reprobe
                                                && !visible_selectable_ids.is_empty()
                                                && render_checkbox(ui, p, visible_check_state, true)
                                                    .on_hover_text(translate(
                                                        locale,
                                                        "gui.matrix.reprobe_header_hint",
                                                        &[],
                                                    ))
                                                    .clicked()
                                            {
                                                actions.push(UiAction::ToggleReprobeVisible(
                                                    visible_selectable_ids.clone(),
                                                ));
                                            }
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(header)
                                                        .size(FONT_META)
                                                        .strong()
                                                        .color(p.text_secondary),
                                                )
                                                .wrap_mode(egui::TextWrapMode::Extend),
                                            );
                                        });
                                    });
                                }
                            });
                        });

                    // 数据行（点击整行打开右侧详情分栏；首列复选框仅切换重测勾选）
                    for (idx, r) in rows.iter().enumerate() {
                        ui.push_id(&r.target, |ui| {
                            let is_selected =
                                selected_target_id.as_deref() == Some(r.target.as_str());
                            let is_checked =
                                can_select_reprobe && state.reprobe_selection.contains(&r.target);
                            let row_id = ui.make_persistent_id(("svc_table_row", &r.target));
                            let hovered = ui
                                .ctx()
                                .data(|d| d.get_temp::<bool>(row_id).unwrap_or(false));
                            let stripe_color = if is_selected {
                                Some(p.accent)
                            } else if is_checked {
                                Some(p.accent.gamma_multiply(0.8))
                            } else {
                                match r.state {
                                    State::Blocked | State::LocalPathError => Some(p.danger_fg),
                                    State::Restricted | State::Conflict => Some(p.warning_fg),
                                    State::Ok
                                    | State::ReachableOnly
                                    | State::Unknown
                                    | State::Unsupported
                                    | State::SignalStale => None,
                                }
                            };
                            let row_bg = if is_selected {
                                p.accent_soft
                            } else if is_checked {
                                p.accent_soft.gamma_multiply(0.48)
                            } else if hovered {
                                p.surface_hover
                            } else if idx % 2 == 1 {
                                p.table_even_bg
                            } else {
                                p.card
                            };
                            let elig_expanded = state.expanded_eligibility.contains(&r.target);
                            let grp_label = target_group_label(registry, &r.target, locale);
                            let mut child_clicked = false;
                            let mut child_rects: Vec<Rect> = Vec::new();
                            let row_resp = egui::Frame::none()
                                .fill(row_bg)
                                .inner_margin(Margin::symmetric(SPACE_2, v_pad))
                                .show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        ui.spacing_mut().item_spacing.x = col_gap;
                                        let content_h = (row_h - v_pad * 2.0).max(34.0);
                                        // 列 1：复选框 + 服务名称 + 分组次行 + 资格/用户导入徽章
                                        cell(ui, widths[0], content_h, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = SPACE_2;
                                                if can_select_reprobe {
                                                    let cb = render_checkbox(
                                                        ui,
                                                        p,
                                                        CheckState::from_bool(is_checked),
                                                        true,
                                                    )
                                                    .on_hover_text(translate(
                                                        locale,
                                                        "gui.matrix.reprobe_toggle_hint",
                                                        &[],
                                                    ));
                                                    child_rects.push(cb.rect);
                                                    if cb.clicked() {
                                                        child_clicked = true;
                                                        actions.push(
                                                            UiAction::ToggleReprobeSelection(
                                                                r.target.clone(),
                                                            ),
                                                        );
                                                    }
                                                }
                                                crate::brand_icons::paint_service_brand_icon(
                                                    ui, &r.target, 24.0, p,
                                                );
                                                let lbl_resp = ui.add(
                                                    egui::Label::new(
                                                        RichText::new(service_name(&r.target))
                                                            .size(FONT_BODY)
                                                            .strong()
                                                            .color(if is_selected {
                                                                p.accent
                                                            } else {
                                                                p.text_primary
                                                            }),
                                                    )
                                                    .selectable(false)
                                                    .truncate(),
                                                );
                                                if show_tech {
                                                    lbl_resp.on_hover_text(&r.target);
                                                }
                                            });
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(SPACE_1, 2.0);
                                                ui.label(
                                                    RichText::new(&grp_label)
                                                        .size(FONT_META)
                                                        .color(p.text_muted),
                                                );
                                                if is_checked {
                                                    render_pill(
                                                        ui,
                                                        &translate(
                                                            locale,
                                                            "gui.matrix.reprobe_selected_badge",
                                                            &[],
                                                        ),
                                                        p.accent,
                                                        p.card,
                                                        p.accent,
                                                    );
                                                }
                                                if r.origin.as_deref() == Some(ORIGIN_USER_IMPORTED)
                                                {
                                                    render_pill(
                                                        ui,
                                                        &user_imp_lbl,
                                                        p.warning_fg,
                                                        p.warning_bg,
                                                        p.warning_fg,
                                                    );
                                                }
                                                if !r.eligibility_notes.is_empty() {
                                                    let eb = eligibility_badge_button(
                                                        ui,
                                                        p,
                                                        locale,
                                                        r.eligibility_notes.len(),
                                                        elig_expanded,
                                                    );
                                                    child_rects.push(eb.rect);
                                                    if eb.clicked() {
                                                        child_clicked = true;
                                                        toggled_elig = Some(r.target.clone());
                                                    }
                                                }
                                            });
                                        });
                                        // 列 2：可达性与判定（9 态徽章 + 传输观测次行）
                                        cell(ui, widths[1], content_h, |ui| {
                                            render_state_badge(ui, r.state, theme, locale, true);
                                            let v4 = family(r, AttemptFamily::V4, locale);
                                            let v6 = family(r, AttemptFamily::V6, locale);
                                            let t_brief = transport_brief(r, locale);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(t_brief)
                                                        .size(FONT_META)
                                                        .color(p.text_secondary),
                                                )
                                                .selectable(false),
                                            )
                                            .on_hover_text(format!("IPv4: {v4} · IPv6: {v6}"));
                                            if let Some(note) = path_note(r) {
                                                ui.label(
                                                    RichText::new(note)
                                                        .size(FONT_META)
                                                        .color(p.warning_fg),
                                                );
                                            }
                                        });
                                        // 列 3：服务返回地区（严格遵循原型：国家码中性胶囊或「未观测」）
                                        cell(ui, widths[2], content_h, |ui| {
                                            render_region_badge(
                                                ui,
                                                r.service_observed.observed_country.as_deref(),
                                                p,
                                                locale,
                                            );
                                        });
                                        // 列 4：检测执行 + 简洁原因摘要（含版次提示与继承来源提示）
                                        cell(ui, widths[3], content_h, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(SPACE_1, 2.0);
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(execution_brief(
                                                            r, run, locale,
                                                        ))
                                                        .size(FONT_META)
                                                        .strong()
                                                        .color(p.text_primary),
                                                    )
                                                    .selectable(false),
                                                );
                                                if run.is_inherited_result(&r.target) {
                                                    let src_id = run.source_run_id_for(&r.target);
                                                    let src_ord = state
                                                        .run_ordinal(src_id)
                                                        .map(|n| n.to_string())
                                                        .unwrap_or_else(|| src_id.to_string());
                                                    ui.label(
                                                        RichText::new(translate(
                                                            locale,
                                                            "gui.matrix.exec.inherited_tag",
                                                            &[&src_ord],
                                                        ))
                                                        .size(11.0)
                                                        .color(p.text_muted),
                                                    );
                                                }
                                            });
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(summary(r, locale))
                                                        .size(FONT_META)
                                                        .color(p.text_secondary),
                                                )
                                                .selectable(false)
                                                .wrap(),
                                            );
                                        });
                                    });
                                    destination_row(ui, r, locale, show_tech, show_ip, p);
                                    if elig_expanded && !r.eligibility_notes.is_empty() {
                                        ui.add_space(SPACE_2);
                                        render_eligibility_notes_panel(
                                            ui,
                                            &r.eligibility_notes,
                                            locale,
                                            p,
                                            show_tech,
                                        );
                                    }
                                });

                            let rect = row_resp.response.rect;
                            let click = ui
                                .interact(rect, row_id, Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let pointer_on_child = click
                                .interact_pointer_pos()
                                .is_some_and(|pt| child_rects.iter().any(|rc| rc.contains(pt)));
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(row_id, click.hovered()));
                            if !child_clicked && !pointer_on_child && click.clicked() {
                                actions.push(UiAction::SelectTarget(r.target.clone()));
                            }
                            ui.painter().line_segment(
                                [
                                    pos2(rect.left(), rect.top()),
                                    pos2(rect.right(), rect.top()),
                                ],
                                Stroke::new(1.0_f32, p.border_subtle),
                            );
                            if let Some(sc) = stripe_color {
                                let bar = Rect::from_min_max(
                                    pos2(rect.left() + 1.0, rect.top() + 4.0),
                                    pos2(rect.left() + 4.0, rect.bottom() - 4.0),
                                );
                                ui.painter().rect_filled(bar, Rounding::same(1.5), sc);
                            }
                        });
                    }

                    // 待测或跳过行（严格对齐 4 列，整行点击查看详情）
                    for (s_idx, (tid, row)) in open_rows.iter().enumerate() {
                        ui.push_id(("skip_row", *tid), |ui| {
                            let is_selected = selected_target_id.as_deref() == Some(*tid);
                            let is_checked =
                                can_select_reprobe && state.reprobe_selection.contains(*tid);
                            let row_id = ui.make_persistent_id(("svc_table_skip", *tid));
                            let hovered = ui
                                .ctx()
                                .data(|d| d.get_temp::<bool>(row_id).unwrap_or(false));
                            let row_bg = if is_selected {
                                p.accent_soft
                            } else if is_checked {
                                p.accent_soft.gamma_multiply(0.48)
                            } else if hovered {
                                p.surface_hover
                            } else if s_idx % 2 == 1 {
                                p.table_even_bg
                            } else {
                                p.card
                            };
                            let grp_label = target_group_label(registry, tid, locale);
                            let mut cb_clicked = false;
                            let mut cb_rect: Option<Rect> = None;
                            let row_resp = egui::Frame::none()
                                .fill(row_bg)
                                .inner_margin(Margin::symmetric(SPACE_2, v_pad))
                                .show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        ui.spacing_mut().item_spacing.x = col_gap;
                                        let content_h = (row_h - v_pad * 2.0).max(28.0);
                                        cell(ui, widths[0], content_h, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = SPACE_2;
                                                if can_select_reprobe {
                                                    let cb = render_checkbox(
                                                        ui,
                                                        p,
                                                        CheckState::from_bool(is_checked),
                                                        true,
                                                    )
                                                    .on_hover_text(translate(
                                                        locale,
                                                        "gui.matrix.reprobe_toggle_hint",
                                                        &[],
                                                    ));
                                                    cb_rect = Some(cb.rect);
                                                    if cb.clicked() {
                                                        cb_clicked = true;
                                                        actions.push(
                                                            UiAction::ToggleReprobeSelection(
                                                                (*tid).to_string(),
                                                            ),
                                                        );
                                                    }
                                                }
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(service_name(tid))
                                                            .size(FONT_BODY)
                                                            .strong()
                                                            .color(p.text_primary),
                                                    )
                                                    .selectable(false)
                                                    .truncate(),
                                                );
                                            });
                                            ui.label(
                                                RichText::new(&grp_label)
                                                    .size(FONT_META)
                                                    .color(p.text_muted),
                                            );
                                        });
                                        cell(ui, widths[1], content_h, |ui| {
                                            render_pill(
                                                ui,
                                                &format!("· {}", row.label(locale)),
                                                p.text_secondary,
                                                p.card_alt,
                                                p.border,
                                            );
                                        });
                                        cell(ui, widths[2], content_h, |ui| {
                                            render_region_badge(ui, None, p, locale);
                                        });
                                        cell(ui, widths[3], content_h, |ui| {
                                            ui.label(
                                                RichText::new(row.label(locale))
                                                    .size(FONT_META)
                                                    .color(p.text_muted),
                                            );
                                            ui.label(
                                                RichText::new(row.detail(locale))
                                                    .size(FONT_META)
                                                    .color(p.text_muted),
                                            );
                                        });
                                    });
                                });
                            let rect = row_resp.response.rect;
                            let click = ui
                                .interact(rect, row_id, Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let pointer_on_cb = cb_rect.is_some_and(|rc| {
                                click
                                    .interact_pointer_pos()
                                    .is_some_and(|pt| rc.contains(pt))
                            });
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(row_id, click.hovered()));
                            if !cb_clicked && !pointer_on_cb && click.clicked() {
                                actions.push(UiAction::SelectTarget((*tid).to_string()));
                            }
                            ui.painter().line_segment(
                                [
                                    pos2(rect.left(), rect.top()),
                                    pos2(rect.right(), rect.top()),
                                ],
                                Stroke::new(1.0_f32, p.border_subtle),
                            );
                            if is_selected || is_checked {
                                let bar = Rect::from_min_max(
                                    pos2(rect.left() + 1.0, rect.top() + 4.0),
                                    pos2(rect.left() + 4.0, rect.bottom() - 4.0),
                                );
                                ui.painter().rect_filled(
                                    bar,
                                    Rounding::same(1.5),
                                    if is_selected {
                                        p.accent
                                    } else {
                                        p.accent.gamma_multiply(0.8)
                                    },
                                );
                            }
                        });
                    }
                });
        });

    if shown_count > RESULTS_PAGE_SIZE {
        ui.add_space(SPACE_3);
        crate::views::top_bar::render_pager(
            ui,
            p,
            &mut results_page,
            shown_count,
            RESULTS_PAGE_SIZE,
            locale,
        );
        ui.ctx()
            .data_mut(|d| d.insert_temp(page_mem_id, results_page));
    }

    if let Some(id) = toggled_elig {
        state.toggle_eligibility_expanded(&id);
    }
}
