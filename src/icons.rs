use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

#[derive(Clone, Copy)]
pub enum IconKind {
    Play,
    Pause,
    Stop,
    Crop,
    Volume,
    Layers,
    Sliders,
    Keyboard,
    Radio,
    Trash,
    Plus,
    Copy,
    Eye,
    Spark,
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, kind: IconKind, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let stroke = Stroke::new((r * 0.22).max(1.3), color);

    match kind {
        IconKind::Play => {
            let pts = vec![
                Pos2::new(c.x - r * 0.45, c.y - r * 0.65),
                Pos2::new(c.x + r * 0.65, c.y),
                Pos2::new(c.x - r * 0.45, c.y + r * 0.65),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Pause => {
            let w = r * 0.32;
            let h = r * 1.15;
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - r * 0.36, c.y), Vec2::new(w, h)),
                1.0,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + r * 0.36, c.y), Vec2::new(w, h)),
                1.0,
                color,
            );
        }
        IconKind::Stop => {
            painter.rect_filled(
                Rect::from_center_size(c, Vec2::splat(r * 1.15)),
                2.0,
                color,
            );
        }
        IconKind::Crop => {
            let d = r * 0.85;
            let len = r * 0.48;
            // Esquinas de recorte
            painter.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x - d + len, c.y - d)], stroke);
            painter.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x - d, c.y - d + len)], stroke);

            painter.line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x + d - len, c.y - d)], stroke);
            painter.line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x + d, c.y - d + len)], stroke);

            painter.line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x - d + len, c.y + d)], stroke);
            painter.line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x - d, c.y + d - len)], stroke);

            painter.line_segment([Pos2::new(c.x + d, c.y + d), Pos2::new(c.x + d - len, c.y + d)], stroke);
            painter.line_segment([Pos2::new(c.x + d, c.y + d), Pos2::new(c.x + d, c.y + d - len)], stroke);
        }
        IconKind::Volume => {
            let pts = vec![
                Pos2::new(c.x - r * 0.75, c.y - r * 0.30),
                Pos2::new(c.x - r * 0.32, c.y - r * 0.30),
                Pos2::new(c.x + r * 0.12, c.y - r * 0.68),
                Pos2::new(c.x + r * 0.12, c.y + r * 0.68),
                Pos2::new(c.x - r * 0.32, c.y + r * 0.30),
                Pos2::new(c.x - r * 0.75, c.y + r * 0.30),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            painter.line_segment(
                [Pos2::new(c.x + r * 0.42, c.y - r * 0.32), Pos2::new(c.x + r * 0.42, c.y + r * 0.32)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.74, c.y - r * 0.56), Pos2::new(c.x + r * 0.74, c.y + r * 0.56)],
                stroke,
            );
        }
        IconKind::Layers => {
            for (dy, alpha) in [(-0.42, 1.0), (0.0, 0.8), (0.42, 0.6)] {
                let col = color.linear_multiply(alpha);
                let s = Stroke::new((r * 0.19).max(1.2), col);
                painter.line_segment(
                    [Pos2::new(c.x - r * 0.75, c.y + r * dy), Pos2::new(c.x + r * 0.75, c.y + r * dy)],
                    s,
                );
            }
        }
        IconKind::Sliders => {
            for (dy, knob) in [(-0.48, -0.25), (0.0, 0.32), (0.48, -0.05)] {
                painter.line_segment(
                    [Pos2::new(c.x - r * 0.78, c.y + r * dy), Pos2::new(c.x + r * 0.78, c.y + r * dy)],
                    Stroke::new(1.4, color),
                );
                painter.circle_filled(Pos2::new(c.x + r * knob, c.y + r * dy), r * 0.22, color);
            }
        }
        IconKind::Keyboard => {
            let kr = Rect::from_center_size(c, Vec2::new(r * 1.65, r * 1.1));
            painter.rect_stroke(kr, 2.0, stroke, egui::StrokeKind::Inside);
            for ix in -1..=1 {
                painter.circle_filled(Pos2::new(c.x + ix as f32 * r * 0.42, c.y - r * 0.16), r * 0.1, color);
            }
            painter.line_segment(
                [Pos2::new(c.x - r * 0.45, c.y + r * 0.24), Pos2::new(c.x + r * 0.45, c.y + r * 0.24)],
                stroke,
            );
        }
        IconKind::Radio => {
            painter.circle_filled(c, r * 0.32, color);
            painter.circle_stroke(c, r * 0.78, stroke);
        }
        IconKind::Trash => {
            painter.line_segment(
                [Pos2::new(c.x - r * 0.65, c.y - r * 0.42), Pos2::new(c.x + r * 0.65, c.y - r * 0.42)],
                stroke,
            );
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.46, c.y - r * 0.36),
                Pos2::new(c.x + r * 0.46, c.y + r * 0.72),
            );
            painter.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Inside);
        }
        IconKind::Plus => {
            painter.line_segment([Pos2::new(c.x - r * 0.62, c.y), Pos2::new(c.x + r * 0.62, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.62), Pos2::new(c.x, c.y + r * 0.62)], stroke);
        }
        IconKind::Copy => {
            let b1 = Rect::from_min_max(
                Pos2::new(c.x - r * 0.62, c.y - r * 0.62),
                Pos2::new(c.x + r * 0.22, c.y + r * 0.22),
            );
            let b2 = Rect::from_min_max(
                Pos2::new(c.x - r * 0.22, c.y - r * 0.22),
                Pos2::new(c.x + r * 0.62, c.y + r * 0.62),
            );
            painter.rect_stroke(b1, 1.5, stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(b2, 1.5, stroke, egui::StrokeKind::Inside);
        }
        IconKind::Eye => {
            let rx = r * 0.78;
            let ry = r * 0.46;
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(rx * 2.0, ry * 2.0)),
                ry,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.circle_filled(c, r * 0.25, color);
        }
        IconKind::Spark => {
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.78), Pos2::new(c.x, c.y + r * 0.78)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.78, c.y), Pos2::new(c.x + r * 0.78, c.y)], stroke);
        }
    }
}
