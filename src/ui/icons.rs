//! Small line icons, drawn so that no icon font is needed.

use crate::egui;

#[derive(Clone, Copy)]
pub enum UiIcon {
    Shield,
    Pause,
    Bolt,
    Info,
    Sleep,
    Clock,
    Sliders,
    Tray,
    Sun,
    Moon,
    History,
    Coin,
    Bell,
    Globe,
    Search,
    Copy,
    Folder,
    Trash,
    Download,
    Check,
    Warning,
    Lock,
    Battery,
    Cpu,
    Refresh,
    Activity,
}

pub fn paint_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, icon: UiIcon) {
    let w = rect.width();
    let h = rect.height();
    let l = rect.left();
    let t = rect.top();
    let p = |x: f32, y: f32| egui::pos2(l + x * w, t + y * h);
    let st = egui::Stroke::new(1.5, color);

    match icon {
        UiIcon::Shield => {
            let pts = [
                p(0.50, 0.10),
                p(0.86, 0.24),
                p(0.82, 0.58),
                p(0.50, 0.90),
                p(0.18, 0.58),
                p(0.14, 0.24),
                p(0.50, 0.10),
            ];
            for seg in pts.windows(2) {
                painter.line_segment([seg[0], seg[1]], st);
            }
            painter.line_segment([p(0.35, 0.50), p(0.46, 0.62)], st);
            painter.line_segment([p(0.46, 0.62), p(0.68, 0.38)], st);
        }
        UiIcon::Pause => {
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.24, 0.18), p(0.42, 0.82)),
                1.0,
                color,
            );
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.58, 0.18), p(0.76, 0.82)),
                1.0,
                color,
            );
        }
        UiIcon::Bolt => {
            painter.line_segment([p(0.58, 0.10), p(0.26, 0.52)], st);
            painter.line_segment([p(0.26, 0.52), p(0.52, 0.52)], st);
            painter.line_segment([p(0.52, 0.52), p(0.40, 0.90)], st);
            painter.line_segment([p(0.40, 0.90), p(0.74, 0.44)], st);
            painter.line_segment([p(0.74, 0.44), p(0.48, 0.44)], st);
            painter.line_segment([p(0.48, 0.44), p(0.58, 0.10)], st);
        }
        UiIcon::Info => {
            painter.circle_stroke(rect.center(), w * 0.40, st);
            painter.circle_filled(p(0.50, 0.30), 1.1, color);
            painter.line_segment([p(0.50, 0.44), p(0.50, 0.72)], st);
        }
        UiIcon::Sleep => {
            // Crescent moon + Z
            painter.circle_stroke(rect.center(), w * 0.38, st);
            painter.line_segment([p(0.36, 0.36), p(0.64, 0.36)], st);
            painter.line_segment([p(0.64, 0.36), p(0.36, 0.64)], st);
            painter.line_segment([p(0.36, 0.64), p(0.64, 0.64)], st);
        }
        UiIcon::Clock => {
            painter.circle_stroke(rect.center(), w * 0.40, st);
            painter.line_segment([p(0.50, 0.26), p(0.50, 0.52)], st);
            painter.line_segment([p(0.50, 0.52), p(0.68, 0.62)], st);
        }
        UiIcon::Sliders => {
            for y in [0.26, 0.50, 0.74] {
                painter.line_segment([p(0.14, y), p(0.86, y)], st);
            }
            painter.circle_filled(p(0.36, 0.26), 2.1, color);
            painter.circle_filled(p(0.66, 0.50), 2.1, color);
            painter.circle_filled(p(0.44, 0.74), 2.1, color);
        }
        UiIcon::Tray => {
            painter.line_segment([p(0.18, 0.60), p(0.18, 0.84)], st);
            painter.line_segment([p(0.18, 0.84), p(0.82, 0.84)], st);
            painter.line_segment([p(0.82, 0.84), p(0.82, 0.60)], st);
            painter.line_segment([p(0.50, 0.16), p(0.50, 0.64)], st);
            painter.line_segment([p(0.32, 0.48), p(0.50, 0.66)], st);
            painter.line_segment([p(0.68, 0.48), p(0.50, 0.66)], st);
        }
        UiIcon::Sun => {
            painter.circle_stroke(rect.center(), w * 0.22, st);
            for (dx, dy) in [
                (0.0, -1.0),
                (0.0, 1.0),
                (-1.0, 0.0),
                (1.0, 0.0),
                (-0.7, -0.7),
                (0.7, -0.7),
                (-0.7, 0.7),
                (0.7, 0.7),
            ] {
                let c = rect.center();
                let r1 = w * 0.30;
                let r2 = w * 0.43;
                painter.line_segment(
                    [
                        egui::pos2(c.x + dx * r1, c.y + dy * r1),
                        egui::pos2(c.x + dx * r2, c.y + dy * r2),
                    ],
                    st,
                );
            }
        }
        UiIcon::Moon => {
            let pts = [
                p(0.62, 0.16),
                p(0.42, 0.24),
                p(0.32, 0.42),
                p(0.34, 0.62),
                p(0.48, 0.78),
                p(0.68, 0.84),
                p(0.82, 0.78),
                p(0.64, 0.70),
                p(0.56, 0.52),
                p(0.58, 0.34),
                p(0.72, 0.20),
                p(0.62, 0.16),
            ];
            for seg in pts.windows(2) {
                painter.line_segment([seg[0], seg[1]], st);
            }
        }
        UiIcon::History => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.18, 0.16), p(0.82, 0.84)),
                2.0,
                st,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(0.32, 0.36), p(0.68, 0.36)], st);
            painter.line_segment([p(0.32, 0.52), p(0.68, 0.52)], st);
            painter.line_segment([p(0.32, 0.68), p(0.56, 0.68)], st);
        }
        UiIcon::Coin => {
            painter.line_segment([p(0.16, 0.78), p(0.84, 0.78)], st);
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.22, 0.54), p(0.34, 0.74)),
                1.0,
                color,
            );
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.44, 0.38), p(0.56, 0.74)),
                1.0,
                color,
            );
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.66, 0.20), p(0.78, 0.74)),
                1.0,
                color,
            );
        }
        UiIcon::Bell => {
            painter.line_segment([p(0.28, 0.68), p(0.32, 0.32)], st);
            painter.line_segment([p(0.32, 0.32), p(0.50, 0.16)], st);
            painter.line_segment([p(0.50, 0.16), p(0.68, 0.32)], st);
            painter.line_segment([p(0.68, 0.32), p(0.72, 0.68)], st);
            painter.line_segment([p(0.20, 0.68), p(0.80, 0.68)], st);
            painter.circle_filled(p(0.50, 0.82), 1.6, color);
        }
        UiIcon::Globe => {
            painter.circle_stroke(rect.center(), w * 0.40, st);
            painter.line_segment([p(0.12, 0.50), p(0.88, 0.50)], st);
            painter.line_segment([p(0.50, 0.12), p(0.50, 0.88)], st);
        }
        UiIcon::Search => {
            painter.circle_stroke(p(0.43, 0.43), w * 0.27, st);
            painter.line_segment([p(0.63, 0.63), p(0.86, 0.86)], st);
        }
        UiIcon::Copy => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.32, 0.16), p(0.84, 0.68)),
                1.5,
                st,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(0.20, 0.34), p(0.20, 0.82)], st);
            painter.line_segment([p(0.20, 0.82), p(0.68, 0.82)], st);
        }
        UiIcon::Folder => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.14, 0.28), p(0.86, 0.80)),
                1.5,
                st,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(0.16, 0.28), p(0.24, 0.18)], st);
            painter.line_segment([p(0.24, 0.18), p(0.48, 0.18)], st);
            painter.line_segment([p(0.48, 0.18), p(0.56, 0.28)], st);
        }
        UiIcon::Trash => {
            painter.line_segment([p(0.20, 0.26), p(0.80, 0.26)], st);
            painter.line_segment([p(0.38, 0.16), p(0.62, 0.16)], st);
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.26, 0.28), p(0.74, 0.84)),
                1.5,
                st,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(0.42, 0.42), p(0.42, 0.72)], st);
            painter.line_segment([p(0.58, 0.42), p(0.58, 0.72)], st);
        }
        UiIcon::Download => {
            painter.line_segment([p(0.50, 0.14), p(0.50, 0.64)], st);
            painter.line_segment([p(0.32, 0.48), p(0.50, 0.66)], st);
            painter.line_segment([p(0.68, 0.48), p(0.50, 0.66)], st);
            painter.line_segment([p(0.18, 0.82), p(0.82, 0.82)], st);
        }
        UiIcon::Check => {
            painter.line_segment([p(0.18, 0.54), p(0.42, 0.76)], st);
            painter.line_segment([p(0.42, 0.76), p(0.84, 0.26)], st);
        }
        UiIcon::Warning => {
            painter.line_segment([p(0.50, 0.14), p(0.86, 0.82)], st);
            painter.line_segment([p(0.86, 0.82), p(0.14, 0.82)], st);
            painter.line_segment([p(0.14, 0.82), p(0.50, 0.14)], st);
            painter.line_segment([p(0.50, 0.38), p(0.50, 0.58)], st);
            painter.circle_filled(p(0.50, 0.70), 1.1, color);
        }
        UiIcon::Lock => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.22, 0.46), p(0.78, 0.86)),
                1.5,
                st,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(0.34, 0.46), p(0.34, 0.28)], st);
            painter.line_segment([p(0.34, 0.28), p(0.66, 0.28)], st);
            painter.line_segment([p(0.66, 0.28), p(0.66, 0.46)], st);
        }
        UiIcon::Battery => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.14, 0.28), p(0.80, 0.72)),
                1.5,
                st,
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.80, 0.40), p(0.88, 0.60)),
                1.0,
                color,
            );
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.22, 0.36), p(0.60, 0.64)),
                1.0,
                color,
            );
        }
        UiIcon::Cpu => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.26, 0.26), p(0.74, 0.74)),
                1.5,
                st,
                egui::StrokeKind::Inside,
            );
            for pos in [0.38, 0.62] {
                painter.line_segment([p(pos, 0.12), p(pos, 0.26)], st);
                painter.line_segment([p(pos, 0.74), p(pos, 0.88)], st);
                painter.line_segment([p(0.12, pos), p(0.26, pos)], st);
                painter.line_segment([p(0.74, pos), p(0.88, pos)], st);
            }
        }
        UiIcon::Refresh => {
            painter.circle_stroke(rect.center(), w * 0.34, st);
            painter.line_segment([p(0.64, 0.18), p(0.84, 0.26)], st);
            painter.line_segment([p(0.84, 0.26), p(0.76, 0.44)], st);
        }
        UiIcon::Activity => {
            let pts = [
                p(0.10, 0.52),
                p(0.28, 0.52),
                p(0.38, 0.18),
                p(0.54, 0.86),
                p(0.66, 0.36),
                p(0.74, 0.52),
                p(0.90, 0.52),
            ];
            for seg in pts.windows(2) {
                painter.line_segment([seg[0], seg[1]], st);
            }
        }
    }
}

pub fn draw_icon_inline(ui: &mut egui::Ui, size: f32, color: egui::Color32, icon: UiIcon) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    paint_icon(&ui.painter_at(rect), rect, color, icon);
}
