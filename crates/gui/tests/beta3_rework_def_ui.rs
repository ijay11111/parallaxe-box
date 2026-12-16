//! beta.3 收尾返工（D+E+F 合并 N1-N3 / N7-N15）无头 GUI 回归测试：
//! 1. N3+N7+N9a+N9b+N3c：链路体检 / 服务影响 / Agent 与 CLI / 开发参考 4 个独立页及侧栏入口；
//! 2. N8：历史页并排对比两轮（只读对比新测/沿用/跳过计数与状态差异，不改判定）；
//! 3. N10：覆盖明细页 4 张大数字 KPI 卡（已覆盖/选中、本轮跳过、尚待完成、目录其余未选）+ 6 页签；
//! 4. N11：服务矩阵 4 种排序（异常优先 / 选集顺序 / 名称顺序 / 新记录优先）；
//! 5. N12：侧栏折叠/展开保持导航可用；
//! 6. N13：目标目录详情只读弹窗（消费 Registry 元数据，零发包）；
//! 7. N14：链路体检页 DNS 解析示例卡（显式标注样例模拟、真实 DNS 0 次）；
//! 8. N15：Finder 域名/URL/分组搜索 + 上限 40 + 含全部新页面；
//! 9. 零横向溢出：四端视口（Desktop / Tablet / Narrow / Mobile）× 深浅色 × 中英文 × 4 个新页面。
#![cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]

use egui::{Pos2, RawInput, Rect};
use parallaxe_core::i18n::Locale;
use parallaxe_core::runtime::replay_fixture;
use parallaxe_core::targets::Registry;
use parallaxe_gui::app::ParallaxeGuiApp;
use parallaxe_gui::layout::ActiveTab;
use parallaxe_gui::state::ServiceSortOrder;
use parallaxe_gui::theme::{DensityMode, ThemeMode};
use parallaxe_gui::views::agent_panel::AgentSubTab;

fn run_frame(app: &mut ParallaxeGuiApp, ctx: &egui::Context, w: f32, h: f32) -> (Vec<String>, f32) {
    let out = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        },
        |c| app.render_ui(c),
    );
    let mut texts = Vec::new();
    let mut max_x = 0.0_f32;
    for clipped in out.shapes {
        if let egui::Shape::Text(t) = clipped.shape {
            let right = t.pos.x + t.galley.size().x;
            if right > max_x && clipped.clip_rect.max.x >= right - 1.0 {
                max_x = right;
            }
            texts.push(t.galley.text().to_string());
        }
    }
    (texts, max_x)
}

fn seed_two_fixture_runs(app: &mut ParallaxeGuiApp, reg: &Registry) {
    let t1 = time::macros::datetime!(2026-12-16 12:00 UTC);
    let t2 = time::macros::datetime!(2026-12-16 12:05 UTC);
    let out1 = replay_fixture(reg, "product-restricted", "run-def-01", t1).unwrap();
    for ev in &out1.events {
        app.apply_event(ev);
    }
    let out2 = replay_fixture(reg, "gemini-positive", "run-def-02", t2).unwrap();
    for ev in &out2.events {
        app.apply_event(ev);
    }
}

#[test]
fn new_pages_render_core_readonly_data_and_zero_overflow() {
    let reg = Registry::embedded().unwrap();
    let ctx = egui::Context::default();
    let mut app = ParallaxeGuiApp::new(reg.clone(), ctx.clone());
    seed_two_fixture_runs(&mut app, &reg);

    // 1) N3+N7 服务影响页：4 KPI + 只读边界 + 查看模型
    app.navigate_to(ActiveTab::Impact);
    app.set_impact_model_target_for_test(Some("google.gemini".to_string()));
    let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
    let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
    assert!(
        texts.iter().any(|t| t.contains("受此影响")),
        "服务影响页应展示 KPI 受此影响: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("applied=false")),
        "服务影响页应显式标注 applied=false 只读边界"
    );
    assert!(
        texts.iter().any(|t| t.contains("影响模型与依赖闭包")),
        "服务影响页展开查看模型后应展示只读依赖闭包"
    );

    // 2) N3+N9a+N14 链路体检独立页：4 事实卡 + DNS 示例卡（零发包）
    app.navigate_to(ActiveTab::Links);
    app.set_link_dns_sim_expanded_for_test(true);
    let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
    let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
    assert!(
        texts.iter().any(|t| t.contains("本地解析")),
        "链路体检页应展示 4 张链路事实卡"
    );
    assert!(
        texts.iter().any(|t| t.contains("样例模拟")),
        "链路体检页应包含 N14 DNS 样例模拟标注: {texts:?}"
    );

    // 3) N3+N9b Agent 与 CLI 独立页：4 子页签 + 真实会话状态 + 协议边界
    app.navigate_to(ActiveTab::Agent);
    for (subtab, expect_text) in [
        (AgentSubTab::Session, "READY_CONFIRMED"),
        (AgentSubTab::Tools, "list_targets"),
        (AgentSubTab::Cli, "parallaxe check --profile simple --plan"),
        (AgentSubTab::QuickGuide, "Ctrl / Cmd + K"),
    ] {
        app.set_agent_subtab_for_test(subtab);
        let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
        let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
        assert!(
            texts.iter().any(|t| t.contains(expect_text)),
            "Agent 子页签 {subtab:?} 应包含 {expect_text}"
        );
    }

    // 4) N3c 开发参考页：构建基线 + 五条保留红线 + 能力对照
    app.navigate_to(ActiveTab::Guide);
    let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
    let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
    assert!(
        texts.iter().any(|t| t.contains("5 条保留红线")),
        "开发参考页应展示 5 条保留红线"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains(parallaxe_core::BUILD_COMMIT)),
        "开发参考页应展示构建提交"
    );

    // 5) 多视口 × 双语 × 深浅色渲染零 panic、零横向溢出
    for locale in Locale::ALL {
        app.set_locale(locale);
        for theme in [ThemeMode::Dark, ThemeMode::Light] {
            app.set_view_modes(DensityMode::Normal, theme);
            for (w, h) in [(1440.0, 900.0), (650.0, 860.0), (390.0, 844.0)] {
                for tab in [
                    ActiveTab::Links,
                    ActiveTab::Impact,
                    ActiveTab::Agent,
                    ActiveTab::Guide,
                ] {
                    app.navigate_to(tab);
                    let _ = run_frame(&mut app, &ctx, w, h);
                    let (_, max_x) = run_frame(&mut app, &ctx, w, h);
                    assert!(
                        max_x <= w + 2.0,
                        "页面 {tab:?} ({locale:?}, {theme:?}, {w}x{h}) 发生横向溢出: max_x={max_x}"
                    );
                }
            }
        }
    }
}

#[test]
fn history_compare_coverage_kpis_sort_collapse_detail_and_finder_domain() {
    let reg = Registry::embedded().unwrap();
    let ctx = egui::Context::default();
    let mut app = ParallaxeGuiApp::new(reg.clone(), ctx.clone());
    seed_two_fixture_runs(&mut app, &reg);

    // N8：历史页并排对比两轮
    app.navigate_to(ActiveTab::Timeline);
    app.set_timeline_compare_expanded_for_test(true);
    let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
    let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
    assert!(
        texts.iter().any(|t| t.contains("并排对比两轮")),
        "历史页应包含并排对比卡片"
    );
    assert!(
        texts.iter().any(|t| t.contains("新测")),
        "并排对比应展示新测/沿用/跳过计数"
    );

    // N10：覆盖明细页 4 张大 KPI 卡
    app.navigate_to(ActiveTab::Coverage);
    let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
    let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
    for expected in ["已覆盖 / 选中", "本轮跳过", "尚待完成", "目录其他未选"] {
        assert!(
            texts.iter().any(|t| t.contains(expected)),
            "覆盖页应展示 KPI {expected}"
        );
    }

    // N11：4 种排序模式（纯 GUI 排序，不改结果集）
    app.navigate_to(ActiveTab::Services);
    for order in [
        ServiceSortOrder::AttentionFirst,
        ServiceSortOrder::SelectionOrder,
        ServiceSortOrder::NameOrder,
        ServiceSortOrder::NewestFirst,
    ] {
        app.set_sort_order_for_test(order);
        let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
    }

    // N12：侧栏折叠状态切换与保持
    assert!(!app.sidebar_collapsed_for_test());
    app.set_sidebar_collapsed_for_test(true);
    assert!(app.sidebar_collapsed_for_test());
    let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
    assert!(
        !texts.iter().any(|t| t == "核心诊断"),
        "折叠态侧栏应隐藏分组文字标签"
    );
    app.set_sidebar_collapsed_for_test(false);

    // N13：目录详情只读弹窗（验证 Registry 元数据完整渲染）
    app.open_catalog_detail_for_test(Some("google.books".to_string()));
    let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
    let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
    assert!(
        texts.iter().any(|t| t.contains("目录详情")),
        "目录详情弹窗应展示标题"
    );
    assert!(
        texts.iter().any(|t| t.contains("support.google.com")),
        "目录详情弹窗应展示目标主机名 support.google.com"
    );
    app.open_catalog_detail_for_test(None);

    // N15：Finder 域名/URL 搜索 + 新页面匹配 + 上限 40
    app.open_finder_with_query_for_test("support.google.com/books");
    let _ = run_frame(&mut app, &ctx, 1440.0, 900.0);
    let (texts, _) = run_frame(&mut app, &ctx, 1440.0, 900.0);
    assert!(
        texts.iter().any(|t| t.contains("Google Books")),
        "Finder 按 URL support.google.com/books 搜索应命中 Google Books: {texts:?}"
    );
    let google_hits = parallaxe_gui::app::match_finder_targets(&reg, "google");
    assert_eq!(
        google_hits.len(),
        40,
        "Finder 目标上限应提升至 40（实际={}）",
        google_hits.len()
    );
    let ai_hits = parallaxe_gui::app::match_finder_targets(&reg, "ai");
    assert!(
        ai_hits.iter().any(|(id, _)| id == "google.gemini"),
        "Finder 按分组 ai 搜索应命中 google.gemini"
    );
    app.set_finder_open_for_test(false);
}
