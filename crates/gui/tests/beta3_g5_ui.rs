//! beta.3 阶段 4（G5 + G1 关于页构建提交 + System 主题）GUI 回归测试：
//! 1. `ThemeMode::System` 默认值、跟随 OS 深浅色自动切换、手动覆盖与重启持久化；
//! 2. 关于弹窗与设置关于页展示发布标签与构建提交（G1 补齐）；
//! 3. 桌面诊断总览首屏（英雄卡 + 示意背景说明 + 判定分布环图 + 双栈链路 + 服务观测）与 Ctrl+K 快速跳转；
//! 4. 运行中常驻上下文条 `context-bar`（运行中显示、结束后隐藏、360×640 与横屏 640×360 无横向溢出）；
//! 5. 9 态徽章在 System / Dark / Light 下穷举验证（仅 OK 绿色，颜色不独立承担结论）。
#![cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]

use egui::{Event as EguiEvent, Key, Modifiers, Pos2, RawInput, Rect};
use parallaxe_core::contracts::{Event, EventName, State};
use parallaxe_core::i18n::Locale;
use parallaxe_core::runtime::{replay_fixture, CheckOptions};
use parallaxe_core::settings::Settings;
use parallaxe_core::targets::Registry;
use parallaxe_gui::app::ParallaxeGuiApp;
use parallaxe_gui::layout::ActiveTab;
use parallaxe_gui::theme::{state_badge, ThemeMode};
use parallaxe_gui::views::settings_page::SettingsPage;

fn run_frame_with_mods(
    app: &mut ParallaxeGuiApp,
    ctx: &egui::Context,
    w: f32,
    h: f32,
    modifiers: Modifiers,
    events: Vec<EguiEvent>,
) -> (Vec<String>, f32) {
    let out = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h))),
            modifiers,
            events,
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

fn run_frame(
    app: &mut ParallaxeGuiApp,
    ctx: &egui::Context,
    w: f32,
    h: f32,
    events: Vec<EguiEvent>,
) -> (Vec<String>, f32) {
    run_frame_with_mods(app, ctx, w, h, Modifiers::NONE, events)
}

#[test]
fn theme_system_is_default_follows_os_and_persists_manual_override() {
    assert_eq!(Settings::default().theme, "system");
    assert_eq!(ThemeMode::default(), ThemeMode::System);

    let dir = std::env::temp_dir().join(format!(
        "parallaxe_b3_g5_theme_{}_{}",
        std::process::id(),
        time::OffsetDateTime::now_utc().unix_timestamp_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let settings_path = dir.join("settings.jsonl");

    let reg = Registry::embedded().unwrap();
    let ctx = egui::Context::default();
    let mut app = ParallaxeGuiApp::new_with_settings_path(
        reg.clone(),
        ctx.clone(),
        Some(settings_path.clone()),
    );
    assert_eq!(app.theme_mode(), ThemeMode::System);

    // 1) OS 切浅色 -> System 自动解析为 Light
    app.set_system_theme_for_test(Some(false));
    let _ = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert_eq!(app.resolved_theme(&ctx), ThemeMode::Light);
    assert!(!ctx.style().visuals.dark_mode);

    // 2) OS 切深色 -> System 自动解析为 Dark
    app.set_system_theme_for_test(Some(true));
    let _ = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert_eq!(app.resolved_theme(&ctx), ThemeMode::Dark);
    assert!(ctx.style().visuals.dark_mode);

    // 3) 用户手动选择 Light，即使 OS 仍为深色也保持 Light，并持久化
    app.set_theme_and_persist(ThemeMode::Light);
    let _ = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert_eq!(app.resolved_theme(&ctx), ThemeMode::Light);
    assert!(!ctx.style().visuals.dark_mode);
    assert_eq!(app.settings_snapshot().theme, "light");

    // 4) 模拟重启，确认手动选择保持
    let ctx2 = egui::Context::default();
    let app2 =
        ParallaxeGuiApp::new_with_settings_path(reg.clone(), ctx2, Some(settings_path.clone()));
    assert_eq!(app2.theme_mode(), ThemeMode::Light);
    assert_eq!(app2.settings_snapshot().theme, "light");

    // 5) 切回 System 并持久化，重启后恢复默认跟随系统
    app.set_theme_and_persist(ThemeMode::System);
    let ctx3 = egui::Context::default();
    let mut app3 = ParallaxeGuiApp::new_with_settings_path(reg, ctx3.clone(), Some(settings_path));
    assert_eq!(app3.theme_mode(), ThemeMode::System);
    app3.set_system_theme_for_test(Some(false));
    let _ = run_frame(&mut app3, &ctx3, 1280.0, 820.0, vec![]);
    assert_eq!(app3.resolved_theme(&ctx3), ThemeMode::Light);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn about_modal_and_settings_about_show_release_tag_and_build_commit() {
    assert!(!parallaxe_core::BUILD_COMMIT.trim().is_empty());
    assert!(!parallaxe_core::RELEASE_TAG.trim().is_empty());

    let ctx = egui::Context::default();
    let mut app = ParallaxeGuiApp::new(Registry::embedded().unwrap(), ctx.clone());

    // 关于弹窗（egui::Window 首帧测尺寸、次帧完整渲染）
    app.set_about_modal_open(true);
    let _ = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    let (texts, _) = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert!(
        texts
            .iter()
            .any(|t| t.contains(parallaxe_core::BUILD_COMMIT)),
        "关于弹窗应显示构建提交 {}: {texts:?}",
        parallaxe_core::BUILD_COMMIT
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains(parallaxe_core::RELEASE_TAG)),
        "关于弹窗应显示发布标签 {}",
        parallaxe_core::RELEASE_TAG
    );

    // 设置 -> 关于二级页
    app.set_about_modal_open(false);
    app.navigate_to(ActiveTab::Settings);
    app.open_settings_page(SettingsPage::About);
    let _ = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    let (about_texts, _) = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert!(about_texts
        .iter()
        .any(|t| t.contains(parallaxe_core::BUILD_COMMIT)));
    assert!(about_texts
        .iter()
        .any(|t| t.contains(parallaxe_core::RELEASE_TAG)));
}

#[test]
fn desktop_overview_renders_hero_donut_dual_stack_and_ctrl_k_finder() {
    let reg = Registry::embedded().unwrap();
    let now = time::macros::datetime!(2026-12-15 12:00 UTC);
    let fixture = replay_fixture(&reg, "gemini-positive", "run-g5-overview", now).unwrap();

    let ctx = egui::Context::default();
    let mut app = ParallaxeGuiApp::new(reg, ctx.clone());
    for ev in &fixture.events {
        app.apply_event(ev);
    }
    app.navigate_to(ActiveTab::Overview);

    // 1) 完整纵向展开检查总览全部原型区块（英雄卡 + 判定分布环图 + 双栈链路 + 服务观测 + 示意声明）
    for locale in [Locale::ZhCn, Locale::EnUs] {
        app.set_locale(locale);
        let (texts, max_x) = run_frame(&mut app, &ctx, 1440.0, 2200.0, vec![]);
        assert!(max_x <= 1442.0, "1440 宽屏溢出：{max_x}");
        if locale == Locale::ZhCn {
            assert!(texts.iter().any(|t| t.contains("已覆盖")));
            assert!(texts.iter().any(|t| t.contains("判定分布")));
            assert!(texts.iter().any(|t| t.contains("双栈链路")));
            assert!(texts.iter().any(|t| t.contains("服务观测")));
            assert!(texts.iter().any(|t| t.contains("不代表真实出口位置")));
        } else {
            assert!(texts.iter().any(|t| t.contains("Covered")));
            assert!(texts.iter().any(|t| t.contains("Verdict Distribution")));
            assert!(texts.iter().any(|t| t.contains("IP Paths")));
            assert!(texts.iter().any(|t| t.contains("Service Observations")));
        }
    }

    // 2) 多视口防横向溢出检查（桌面宽屏 1440 / 手机竖屏 360×640 / 手机横屏 640×360）
    for (w, h, locale) in [
        (1440.0_f32, 900.0_f32, Locale::ZhCn),
        (1440.0_f32, 900.0_f32, Locale::EnUs),
        (360.0_f32, 640.0_f32, Locale::ZhCn),
        (640.0_f32, 360.0_f32, Locale::EnUs),
    ] {
        app.set_locale(locale);
        let (_, max_x) = run_frame(&mut app, &ctx, w, h, vec![]);
        assert!(
            max_x <= w + 2.0,
            "总览页在 {w}x{h} ({locale:?}) 横向溢出：max_x={max_x}"
        );
    }

    // 3) Ctrl+K 打开快速跳转（首帧触发开关、次帧渲染窗口内容），Escape 关闭
    app.set_locale(Locale::ZhCn);
    let ctrl_k = EguiEvent::Key {
        key: Key::K,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    let _ = run_frame_with_mods(
        &mut app,
        &ctx,
        1280.0,
        820.0,
        Modifiers::COMMAND,
        vec![ctrl_k],
    );
    let (finder_texts, _) = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert!(
        finder_texts.iter().any(|t| t.contains("功能页面")),
        "Ctrl+K 应打开快速跳转弹窗：{finder_texts:?}"
    );
    let esc = EguiEvent::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let _ = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![esc]);
    let (after_esc, _) = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert!(
        !after_esc.iter().any(|t| t.contains("功能页面")),
        "Escape 应关闭快速跳转弹窗"
    );
}

#[test]
fn running_context_bar_visibility_and_mobile_bounds() {
    let reg = Registry::embedded().unwrap();
    let ctx = egui::Context::default();
    let mut app = ParallaxeGuiApp::new(reg.clone(), ctx.clone());

    // 空闲态不显示运行上下文条
    let (idle_texts, _) = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert!(!idle_texts.iter().any(|t| t.contains("检测中")));

    // 注入运行中事件 -> 显示常驻运行上下文条（桌面 1440 + 手机竖屏 360 + 横屏 640 均不溢出）
    app.apply_event(&Event::new(
        "run-live-ctx",
        1,
        "2026-12-15T12:00:00Z",
        false,
        EventName::RunStarted,
        serde_json::json!({
            "mode": "ONLINE",
            "profile": "simple",
            "catalog_revision": "rev",
            "selected_ids": ["google.gemini", "google.one"]
        }),
    ));
    for (w, h) in [(1440.0, 900.0), (360.0, 640.0), (640.0, 360.0)] {
        let (running_texts, max_x) = run_frame(&mut app, &ctx, w, h, vec![]);
        assert!(
            running_texts.iter().any(|t| t.contains("检测中")),
            "运行中在 {w}x{h} 应显示上下文条"
        );
        assert!(
            running_texts.iter().any(|t| t == "取消"),
            "运行中在 {w}x{h} 应提供取消入口"
        );
        assert!(max_x <= w + 2.0, "运行上下文条在 {w}x{h} 溢出：{max_x}");
    }

    // 终结后自动隐藏
    let now = time::macros::datetime!(2026-12-15 12:00 UTC);
    let _opts = CheckOptions::default();
    let fixture = replay_fixture(&reg, "gemini-positive", "run-live-ctx", now).unwrap();
    if let Some(fin) = fixture.events.last() {
        let mut fin_ev = fin.clone();
        fin_ev.seq = 2;
        app.apply_event(&fin_ev);
    }
    let (done_texts, _) = run_frame(&mut app, &ctx, 1280.0, 820.0, vec![]);
    assert!(!done_texts.iter().any(|t| t.contains("检测中")));
}

#[test]
fn nine_states_exhaustive_under_system_dark_and_light() {
    for theme in [ThemeMode::System, ThemeMode::Dark, ThemeMode::Light] {
        for st in State::ALL {
            let badge = state_badge(st, theme);
            assert_eq!(badge.is_green, st == State::Ok);
            assert!(!badge.symbol.is_empty());
            assert!(!badge.label(Locale::ZhCn).is_empty());
            assert!(!badge.label(Locale::EnUs).is_empty());
        }
    }
}
