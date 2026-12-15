//! 紧凑矢量服务品牌图标与语义环图渲染（纯 egui Painter 自绘，不引入外部图片资源）。
//!
//! 复刻 `Parallaxe_Box_Desktop.html` 的 `serviceIcon()` 与 `distribution()` 视觉语言，
//! 位于 `views/` 之外并开放给 Desktop / Android / Web 三端共用。

use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Ui};
use parallaxe_core::contracts::State;

use crate::theme::{Palette, ThemeMode};

/// 在给定 `size × size` 区域内绘制紧凑矢量服务品牌图标（无外部图片）。
pub fn paint_service_brand_icon(ui: &mut Ui, target_id: &str, size: f32, p: Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter().with_clip_rect(rect.expand(1.0));
    let s = size / 24.0;
    let pt = |x: f32, y: f32| pos2(rect.left() + x * s, rect.top() + y * s);
    let r_tile = Rounding::same(size * 0.26);

    // 统一柔和徽章底板（浅色/深色自适应）
    let tile_bg = p.card_alt;
    painter.rect_filled(rect, r_tile, tile_bg);
    painter.rect_stroke(rect, r_tile, Stroke::new(0.8_f32, p.border_subtle));

    match target_id {
        "google.home" | "google.search" => {
            // 四色 G 环
            let c = pt(12.0, 12.0);
            let rad = 7.2 * s;
            let sw = 2.8 * s;
            draw_arc_seg(
                &painter,
                c,
                rad,
                -0.75,
                0.20,
                sw,
                Color32::from_rgb(66, 133, 244),
            );
            draw_arc_seg(
                &painter,
                c,
                rad,
                0.20,
                2.25,
                sw,
                Color32::from_rgb(52, 168, 83),
            );
            draw_arc_seg(
                &painter,
                c,
                rad,
                2.25,
                3.60,
                sw,
                Color32::from_rgb(251, 188, 5),
            );
            draw_arc_seg(
                &painter,
                c,
                rad,
                3.60,
                5.45,
                sw,
                Color32::from_rgb(234, 67, 53),
            );
            painter.line_segment(
                [pt(12.0, 12.0), pt(18.8, 12.0)],
                Stroke::new(2.5 * s, Color32::from_rgb(66, 133, 244)),
            );
        }
        "google.gemini" => {
            // 四芒星（蓝/紫/粉高光）
            let poly = vec![
                pt(12.0, 2.8),
                pt(14.6, 9.4),
                pt(21.2, 12.0),
                pt(14.6, 14.6),
                pt(12.0, 21.2),
                pt(9.4, 14.6),
                pt(2.8, 12.0),
                pt(9.4, 9.4),
            ];
            painter.add(egui::Shape::convex_polygon(
                poly,
                Color32::from_rgb(71, 134, 255),
                Stroke::NONE,
            ));
            let lower = vec![pt(4.5, 12.0), pt(12.0, 12.0), pt(12.0, 19.8), pt(9.8, 14.2)];
            painter.add(egui::Shape::convex_polygon(
                lower,
                Color32::from_rgb(164, 125, 237),
                Stroke::NONE,
            ));
            painter.circle_filled(pt(12.0, 12.0), 2.1 * s, Color32::from_rgb(235, 245, 255));
        }
        "google.play" => {
            // 四色播放三角
            let left = vec![pt(5.2, 4.2), pt(13.2, 12.0), pt(5.2, 19.8)];
            painter.add(egui::Shape::convex_polygon(
                left,
                Color32::from_rgb(53, 169, 255),
                Stroke::NONE,
            ));
            let top = vec![pt(5.8, 4.0), pt(16.8, 9.6), pt(13.2, 12.0)];
            painter.add(egui::Shape::convex_polygon(
                top,
                Color32::from_rgb(20, 180, 113),
                Stroke::NONE,
            ));
            let tip = vec![
                pt(16.8, 9.6),
                pt(20.2, 12.0),
                pt(16.8, 14.4),
                pt(13.2, 12.0),
            ];
            painter.add(egui::Shape::convex_polygon(
                tip,
                Color32::from_rgb(255, 190, 33),
                Stroke::NONE,
            ));
            let bot = vec![pt(5.8, 20.0), pt(13.2, 12.0), pt(16.8, 14.4)];
            painter.add(egui::Shape::convex_polygon(
                bot,
                Color32::from_rgb(250, 72, 81),
                Stroke::NONE,
            ));
        }
        "google.one" => {
            // 四色数字 1
            let w = 3.2 * s;
            painter.line_segment(
                [pt(7.2, 8.6), pt(12.4, 4.4)],
                Stroke::new(w, Color32::from_rgb(234, 67, 53)),
            );
            painter.line_segment(
                [pt(12.4, 4.4), pt(12.4, 12.2)],
                Stroke::new(w, Color32::from_rgb(66, 133, 244)),
            );
            painter.line_segment(
                [pt(12.4, 11.4), pt(12.4, 16.4)],
                Stroke::new(w, Color32::from_rgb(251, 188, 4)),
            );
            painter.line_segment(
                [pt(12.4, 15.6), pt(12.4, 19.8)],
                Stroke::new(w, Color32::from_rgb(52, 168, 83)),
            );
        }
        "google.youtube" => {
            let pill = Rect::from_min_max(pt(2.6, 5.6), pt(21.4, 18.4));
            painter.rect_filled(pill, Rounding::same(4.2 * s), Color32::from_rgb(254, 0, 48));
            let tri = vec![pt(10.0, 8.6), pt(16.0, 12.0), pt(10.0, 15.4)];
            painter.add(egui::Shape::convex_polygon(
                tri,
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
        "google.accounts" => {
            painter.circle_filled(pt(12.0, 12.0), 8.8 * s, Color32::from_rgb(67, 135, 246));
            painter.circle_filled(pt(12.0, 9.4), 3.1 * s, Color32::WHITE);
            let body = Rect::from_min_max(pt(6.8, 13.8), pt(17.2, 18.6));
            painter.rect_filled(body, Rounding::same(4.0 * s), Color32::WHITE);
        }
        "google.drive" => {
            let left = vec![pt(9.2, 4.6), pt(12.0, 9.6), pt(6.6, 18.8), pt(3.8, 14.0)];
            painter.add(egui::Shape::convex_polygon(
                left,
                Color32::from_rgb(15, 166, 101),
                Stroke::NONE,
            ));
            let right = vec![pt(9.2, 4.6), pt(14.8, 4.6), pt(20.2, 14.0), pt(14.6, 14.0)];
            painter.add(egui::Shape::convex_polygon(
                right,
                Color32::from_rgb(255, 186, 0),
                Stroke::NONE,
            ));
            let bot = vec![pt(6.6, 18.8), pt(9.4, 14.0), pt(20.2, 14.0), pt(17.4, 18.8)];
            painter.add(egui::Shape::convex_polygon(
                bot,
                Color32::from_rgb(67, 133, 245),
                Stroke::NONE,
            ));
        }
        "google.gmail" => {
            let sw = 2.8 * s;
            painter.line_segment(
                [pt(4.6, 18.5), pt(4.6, 7.2)],
                Stroke::new(sw, Color32::from_rgb(60, 131, 245)),
            );
            painter.line_segment(
                [pt(19.4, 18.5), pt(19.4, 7.2)],
                Stroke::new(sw, Color32::from_rgb(11, 162, 93)),
            );
            painter.line_segment(
                [pt(4.2, 7.2), pt(12.0, 13.0)],
                Stroke::new(sw, Color32::from_rgb(233, 66, 54)),
            );
            painter.line_segment(
                [pt(19.8, 7.2), pt(12.0, 13.0)],
                Stroke::new(sw, Color32::from_rgb(233, 66, 54)),
            );
        }
        "google.books" => {
            let cover = Rect::from_min_max(pt(4.8, 3.5), pt(19.2, 20.5));
            painter.rect_filled(
                cover,
                Rounding::same(2.2 * s),
                Color32::from_rgb(70, 186, 246),
            );
            let fold = vec![pt(5.2, 4.2), pt(18.6, 12.0), pt(5.2, 19.8)];
            painter.add(egui::Shape::convex_polygon(
                fold,
                Color32::from_rgb(23, 112, 238),
                Stroke::NONE,
            ));
            let ribbon = Rect::from_min_max(pt(13.2, 3.5), pt(17.2, 9.6));
            painter.rect_filled(ribbon, Rounding::same(1.0), Color32::WHITE);
        }
        "control.netflix" => {
            painter.rect_filled(rect.shrink(1.0), r_tile, Color32::from_rgb(22, 25, 37));
            let sw = 2.6 * s;
            painter.line_segment(
                [pt(8.0, 5.2), pt(8.0, 18.8)],
                Stroke::new(sw, Color32::from_rgb(188, 0, 19)),
            );
            painter.line_segment(
                [pt(16.0, 5.2), pt(16.0, 18.8)],
                Stroke::new(sw, Color32::from_rgb(188, 0, 19)),
            );
            painter.line_segment(
                [pt(8.0, 5.4), pt(16.0, 18.6)],
                Stroke::new(sw, Color32::from_rgb(255, 22, 59)),
            );
        }
        "control.claude" => {
            let c = pt(12.0, 12.0);
            let col = Color32::from_rgb(220, 116, 80);
            for k in 0..12 {
                let ang = k as f32 * std::f32::consts::TAU / 12.0;
                let len = if k % 3 == 0 { 8.0 } else { 6.6 } * s;
                let end = c + vec2(ang.cos() * len, ang.sin() * len);
                painter.line_segment([c, end], Stroke::new(1.8 * s, col));
            }
            painter.circle_filled(c, 2.2 * s, col);
        }
        "control.taobao" => {
            painter.rect_filled(rect.shrink(1.0), r_tile, Color32::from_rgb(255, 99, 0));
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "TB",
                FontId::proportional((size * 0.44).max(9.0)),
                Color32::WHITE,
            );
        }
        other => {
            // 其余服务：确定性色板首字母矢量徽标
            let palette_swatches = [
                Color32::from_rgb(56, 139, 253),
                Color32::from_rgb(19, 179, 148),
                Color32::from_rgb(148, 121, 235),
                Color32::from_rgb(245, 166, 52),
                Color32::from_rgb(236, 98, 128),
                Color32::from_rgb(46, 184, 210),
            ];
            let hash = other.bytes().fold(0usize, |acc, b| {
                acc.wrapping_mul(31).wrapping_add(b as usize)
            });
            let accent = palette_swatches[hash % palette_swatches.len()];
            painter.rect_filled(rect.shrink(1.0), r_tile, accent.gamma_multiply(0.22));
            painter.rect_stroke(
                rect.shrink(1.0),
                r_tile,
                Stroke::new(1.0_f32, accent.gamma_multiply(0.55)),
            );
            let label = other
                .rsplit('.')
                .next()
                .unwrap_or(other)
                .chars()
                .find(|c| c.is_ascii_alphanumeric())
                .map(|c| c.to_ascii_uppercase().to_string())
                .unwrap_or_else(|| "S".to_string());
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional((size * 0.48).max(10.0)),
                accent,
            );
        }
    }
}

/// 环图分片数据（只消费 core 已有 9 态计数，绝不做任何二次判定）。
#[derive(Debug, Clone)]
pub struct DonutSlice {
    pub state: Option<State>,
    pub label: String,
    pub count: usize,
    pub color: Color32,
}

/// 9 态对应的原型级环图语义色（与 `Parallaxe_Box_Desktop.html:2361-2370` 对齐，仅 `State::Ok` 为绿）。
pub fn donut_color_for_state(state: Option<State>, theme: ThemeMode) -> Color32 {
    let light = matches!(theme, ThemeMode::Light);
    match state {
        Some(State::Ok) => Color32::from_rgb(19, 179, 148),
        Some(State::ReachableOnly) => Color32::from_rgb(57, 120, 251),
        Some(State::Restricted) => Color32::from_rgb(244, 101, 98),
        Some(State::Blocked) => Color32::from_rgb(225, 59, 77),
        Some(State::LocalPathError) => Color32::from_rgb(238, 108, 77),
        Some(State::Conflict) => Color32::from_rgb(245, 166, 52),
        Some(State::Unknown) => {
            if light {
                Color32::from_rgb(142, 162, 192)
            } else {
                Color32::from_rgb(157, 174, 200)
            }
        }
        Some(State::SignalStale) => Color32::from_rgb(148, 121, 235),
        Some(State::Unsupported) => Color32::from_rgb(98, 114, 141),
        None => {
            if light {
                Color32::from_rgb(182, 190, 202)
            } else {
                Color32::from_rgb(92, 108, 134)
            }
        }
    }
}

/// 高清抗锯齿分段环图（支持扫入动效、悬停高亮 + 非悬停分片柔和降暗、点击回传分片索引）。
#[allow(clippy::too_many_arguments)]
pub fn paint_interactive_donut(
    ui: &mut Ui,
    id: egui::Id,
    diameter: f32,
    total_count: usize,
    total_label: &str,
    slices: &[DonutSlice],
    hovered_idx: Option<usize>,
    animate: bool,
    p: Palette,
) -> (Option<usize>, Option<usize>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click());
    let mut newly_hovered = None;
    let mut clicked = None;

    if !ui.is_rect_visible(rect) {
        return (None, None);
    }

    let sweep_t = if animate {
        ui.ctx().animate_value_with_time(id, 1.0_f32, 0.36)
    } else {
        1.0_f32
    };

    let center = rect.center();
    let radius = (diameter * 0.5 - 12.0).max(24.0);
    let base_thickness = (diameter * 0.115).clamp(11.0, 17.0);
    let painter = ui.painter();

    // 底轨道
    painter.circle_stroke(center, radius, Stroke::new(base_thickness, p.border_subtle));

    let slice_sum: usize = slices.iter().map(|s| s.count).sum();
    if slice_sum > 0 {
        // 指针命中检测（极坐标落在环带内）
        if let Some(pointer) = resp.hover_pos() {
            let v = pointer - center;
            let dist = v.length();
            if dist >= radius - base_thickness * 0.9 && dist <= radius + base_thickness * 0.9 {
                let mut angle = v.y.atan2(v.x) + std::f32::consts::FRAC_PI_2;
                if angle < 0.0 {
                    angle += std::f32::consts::TAU;
                }
                let mut acc = 0.0_f32;
                for (idx, s) in slices.iter().enumerate() {
                    let span = (s.count as f32 / slice_sum as f32) * std::f32::consts::TAU;
                    if angle >= acc && angle <= acc + span {
                        newly_hovered = Some(idx);
                        if resp.clicked() {
                            clicked = Some(idx);
                        }
                        break;
                    }
                    acc += span;
                }
            }
        }

        let active_hover = newly_hovered.or(hovered_idx);
        let gap_rad = if slices.len() > 1 { 0.045_f32 } else { 0.0 };
        let mut cursor = -std::f32::consts::FRAC_PI_2;

        for (idx, slice) in slices.iter().enumerate() {
            let full_span = (slice.count as f32 / slice_sum as f32) * std::f32::consts::TAU;
            let span = full_span * sweep_t;
            let trim = (gap_rad * 0.5).min(span * 0.22);
            let a0 = cursor + trim;
            let a1 = (cursor + span - trim).max(a0 + 0.02);
            let is_hi = active_hover == Some(idx);
            let is_dim = active_hover.is_some() && !is_hi;
            let thickness = if is_hi {
                base_thickness + 3.2
            } else {
                base_thickness
            };
            let color = if is_dim {
                slice.color.gamma_multiply(0.32)
            } else {
                slice.color
            };
            draw_arc_seg(painter, center, radius, a0, a1, thickness, color);
            cursor += full_span;
        }
    }

    // 中心数值与标题
    painter.text(
        center + vec2(0.0, -7.0),
        Align2::CENTER_CENTER,
        total_count.to_string(),
        FontId::monospace((diameter * 0.21).clamp(20.0, 30.0)),
        p.text_primary,
    );
    painter.text(
        center + vec2(0.0, 14.0),
        Align2::CENTER_CENTER,
        total_label,
        FontId::proportional((diameter * 0.088).clamp(11.0, 13.0)),
        p.text_muted,
    );

    (newly_hovered, clicked)
}

fn draw_arc_seg(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start: f32,
    end: f32,
    width: f32,
    color: Color32,
) {
    let span = (end - start).max(0.01);
    let steps = ((span * radius / 4.5).ceil() as usize).clamp(4, 48);
    let pts: Vec<Pos2> = (0..=steps)
        .map(|s| {
            let a = start + span * (s as f32 / steps as f32);
            center + vec2(a.cos() * radius, a.sin() * radius)
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(width, color)));
}
