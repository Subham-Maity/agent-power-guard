//! The building blocks every page is made of.

pub use super::icons::{draw_icon_inline, paint_icon, UiIcon};
use super::theme::{bold, pal};
use crate::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, Ui,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Normal,
    Danger,
}

pub fn heavy(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).family(bold()).size(size)
}

pub fn hint(ui: &mut Ui, text: impl Into<String>) {
    let t = pal(ui);
    ui.label(RichText::new(text).size(12.5).color(t.mute));
}

pub fn title_row(ui: &mut Ui, title: &str, sub: &str, right: impl FnOnce(&mut Ui)) {
    let t = pal(ui);
    ui.horizontal(|ui| {
        ui.label(heavy(title, 25.0).color(t.text));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    if !sub.is_empty() {
        ui.label(RichText::new(sub).size(13.0).color(t.mute));
    }
    ui.add_space(8.0);
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let out = app_card_frame(ui)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner;
    ui.add_space(6.0);
    out
}

pub fn card_title(ui: &mut Ui, title: &str) {
    let t = pal(ui);
    ui.label(heavy(title, 15.0).color(t.text));
}

pub fn app_card_frame(ui: &Ui) -> Frame {
    let t = pal(ui);
    Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.line))
        .corner_radius(12.0)
        .inner_margin(Margin::symmetric(18, 14))
}

pub fn app_subcard_frame(ui: &Ui) -> Frame {
    let t = pal(ui);
    Frame::new()
        .fill(t.raised)
        .corner_radius(10.0)
        .inner_margin(Margin::symmetric(14, 10))
}

pub fn button(ui: &mut Ui, text: &str, kind: Kind) -> Response {
    let t = pal(ui);
    let (fill, ink) = match kind {
        Kind::Primary => (t.accent, t.on_accent),
        Kind::Normal => (t.raised, t.text),
        Kind::Danger => (t.danger_deep, t.danger),
    };
    ui.add(
        egui::Button::new(heavy(text, 13.0).color(ink))
            .fill(fill)
            .stroke(Stroke::new(
                1.0,
                if kind == Kind::Normal { t.line } else { fill },
            ))
            .min_size(vec2(0.0, 32.0)),
    )
}

/// A lower button for the end of a row.
pub fn small(ui: &mut Ui, text: &str) -> Response {
    let t = pal(ui);
    ui.add(
        egui::Button::new(heavy(text, 12.5).color(t.text))
            .fill(t.raised)
            .stroke(Stroke::new(1.0, t.line))
            .min_size(vec2(0.0, 26.0)),
    )
}

/// A square button with only an icon. The text appears when pointing at it.
pub fn icon_only(ui: &mut Ui, icon: UiIcon, what: &str) -> Response {
    let t = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 9.0, t.hover);
    }
    paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(17.0, 17.0)),
        if resp.hovered() { t.text } else { t.soft },
        icon,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, what));
    resp.on_hover_text(what)
}

/// Used by the screens that place an icon inside the button.
pub fn icon_button(
    ui: &mut Ui,
    icon: UiIcon,
    icon_color: Color32,
    label: impl Into<RichText>,
    fill: Option<Color32>,
) -> Response {
    let t = pal(ui);
    let label: RichText = label.into();
    let ink = if fill.is_some() { t.on_accent } else { t.text };
    let mut b = egui::Button::new(RichText::new(format!("      {}", label.text())).color(ink));
    if let Some(bg) = fill {
        b = b.fill(bg);
    }
    let resp = ui.add(b);
    let r = Rect::from_center_size(
        egui::pos2(resp.rect.left() + 18.0, resp.rect.center().y),
        vec2(13.0, 13.0),
    );
    paint_icon(
        &ui.painter_at(resp.rect),
        r,
        if fill.is_some() { ink } else { icon_color },
        icon,
    );
    resp
}

pub fn icon_card_title(ui: &mut Ui, icon: UiIcon, color: Color32, title: &str) {
    ui.horizontal(|ui| {
        draw_icon_inline(ui, 15.0, color, icon);
        card_title(ui, title);
    });
}

pub fn toggle(ui: &mut Ui, on: &mut bool, what: &str) -> Response {
    let t = pal(ui);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let how = ui.ctx().animate_bool(resp.id, *on);
    let fill = t.hover.lerp_to_gamma(t.accent, how);
    ui.painter().rect(
        rect,
        11.0,
        fill,
        Stroke::new(1.0, if resp.has_focus() { t.text } else { t.line }),
        StrokeKind::Inside,
    );
    let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), how);
    ui.painter().circle_filled(
        egui::pos2(x, rect.center().y),
        8.0,
        t.soft.lerp_to_gamma(t.on_accent, how),
    );
    let state = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, state, what));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One setting: what it is on the left, the control on the right, both on the same middle line.
pub fn setting(ui: &mut Ui, title: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    let t = pal(ui);
    let width = ui.available_width();
    let right = (width * 0.45).clamp(60.0, 330.0);
    let left = width - right - 12.0;
    let tall = |text: &str, size: f32| {
        ui.painter()
            .layout(text.into(), FontId::proportional(size), t.text, left)
            .size()
            .y
    };
    let mut text_h = tall(title, 14.0);
    if !about.is_empty() {
        text_h += 2.0 + tall(about, 12.5);
    }
    let (rect, _) = ui.allocate_exact_size(vec2(width, text_h.max(32.0) + 8.0), Sense::hover());
    let text = Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - text_h / 2.0),
        vec2(left, text_h),
    );
    let mut words = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text)
            .layout(Layout::top_down(Align::LEFT)),
    );
    words.spacing_mut().item_spacing.y = 2.0;
    words.label(RichText::new(title).size(14.0).color(t.text));
    if !about.is_empty() {
        words.label(RichText::new(about).size(12.5).color(t.mute));
    }
    let side = Rect::from_min_max(egui::pos2(rect.right() - right, rect.top()), rect.max);
    let mut tools = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(side)
            .layout(Layout::right_to_left(Align::Center)),
    );
    control(&mut tools);
}

/// A small arrow next to a value that was changed. Brings the default back.
pub fn back_to<T: PartialEq + Copy>(ui: &mut Ui, v: &mut T, normal: T, shown: &str) -> bool {
    let clicked =
        *v != normal && icon_only(ui, UiIcon::Refresh, &format!("Back to {}", shown)).clicked();
    if clicked {
        *v = normal;
    }
    clicked
}

pub fn toggle_setting(ui: &mut Ui, title: &str, about: &str, on: &mut bool) -> bool {
    let mut changed = false;
    setting(ui, title, about, |ui| {
        changed = toggle(ui, on, title).changed()
    });
    changed
}

/// A list of times. 0 is the last entry and means that there is no limit.
pub fn choose_minutes(
    ui: &mut Ui,
    id: &str,
    minutes: &mut u32,
    choices: &[u32],
    no_limit: &str,
) -> bool {
    let show = |m: u32| match m {
        0 => no_limit.to_string(),
        1..60 => format!("{} minutes", m),
        60 => "1 hour".to_string(),
        m if m % 60 == 0 => format!("{} hours", m / 60),
        m => format!("{} h {} min", m / 60, m % 60),
    };
    let before = *minutes;
    egui::ComboBox::from_id_salt(id)
        .width(180.0)
        .selected_text(show(before))
        .show_ui(ui, |ui| {
            for m in choices.iter().copied().chain([0]) {
                ui.selectable_value(minutes, m, show(m));
            }
        });
    *minutes != before
}

pub fn line(ui: &mut Ui) {
    let t = pal(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, t.line));
}

/// A choice in a row of choices.
pub fn chip(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let t = pal(ui);
    ui.add(
        egui::Button::new(heavy(text, 13.0).color(if selected { t.on_accent } else { t.soft }))
            .fill(if selected { t.accent } else { t.raised })
            .stroke(Stroke::new(1.0, if selected { t.accent } else { t.line }))
            .corner_radius(16.0)
            .min_size(vec2(0.0, 32.0)),
    )
}

/// A large choice with one line of explanation.
pub fn choice(ui: &mut Ui, title: &str, about: &str, selected: bool, width: f32) -> Response {
    let t = pal(ui);
    let pad = 14.0;
    let head = ui.painter().layout(
        title.to_string(),
        FontId::new(14.5, bold()),
        if selected { t.accent } else { t.text },
        width - 2.0 * pad,
    );
    let body = ui.painter().layout(
        about.to_string(),
        FontId::proportional(12.5),
        t.mute,
        width - 2.0 * pad,
    );
    let height = (head.size().y + body.size().y + 26.0).max(80.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    ui.painter().rect(
        rect,
        10.0,
        if selected {
            t.accent_deep
        } else if resp.hovered() {
            t.hover
        } else {
            t.raised
        },
        Stroke::new(
            1.0,
            if selected || resp.has_focus() {
                t.accent
            } else {
                t.line
            },
        ),
        StrokeKind::Inside,
    );
    let at = rect.min + vec2(pad, 11.0);
    let below = at + vec2(0.0, head.size().y + 3.0);
    ui.painter().galley(at, head, t.text);
    ui.painter().galley(below, body, t.mute);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, title));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A headline number.
pub fn stat(ui: &mut Ui, label: &str, value: &str, note: &str) {
    let t = pal(ui);
    app_card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(RichText::new(label).size(12.5).color(t.mute));
        let size = if value.chars().count() > 16 {
            15.0
        } else {
            21.0
        };
        ui.add(
            egui::Label::new(heavy(value, size).line_height(Some(28.0)).color(t.text)).truncate(),
        )
        .on_hover_text(value);
        ui.add(egui::Label::new(RichText::new(note).size(12.0).color(t.mute)).truncate());
    });
}

/// The next round number, for the top of a graph.
pub fn round_up(v: f32) -> f32 {
    let step = 10f32.powf(v.max(0.001).log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|m| m * step)
        .find(|n| *n >= v)
        .unwrap_or(v)
}

pub struct Graph<'a> {
    pub label: &'a str,
    pub note: &'a str,
    /// One value per second, the newest last.
    pub values: Vec<f32>,
    /// The highest value of the scale; grows with the data when `None`.
    pub top: Option<f32>,
    /// From here on it counts as busy.
    pub limit: Option<f32>,
    pub show: fn(f32) -> String,
}

pub fn graph(ui: &mut Ui, g: Graph) {
    let t = pal(ui);
    app_card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        let now = g.values.last().copied().unwrap_or(0.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(g.label).size(13.0).color(t.soft));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(heavy((g.show)(now), 17.0).color(t.text));
            });
        });
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
        let plot = Rect::from_min_max(
            rect.min + vec2(0.0, 8.0),
            egui::pos2(rect.right(), rect.bottom() - 2.0),
        );
        let highest = g.values.iter().copied().fold(0.0f32, f32::max);
        let top = g.top.unwrap_or_else(|| round_up(highest.max(1.0)));
        let y = |v: f32| plot.bottom() - (v / top).clamp(0.0, 1.0) * plot.height();
        let count = g.values.len().max(2);
        let x = |i: usize| plot.left() + plot.width() * i as f32 / (count - 1) as f32;
        let p = ui.painter();
        for part in [0.0, 0.5, 1.0] {
            p.hline(
                plot.x_range(),
                y(top * part),
                Stroke::new(
                    1.0,
                    t.line.gamma_multiply(if part == 0.0 { 1.0 } else { 0.55 }),
                ),
            );
        }
        p.text(
            plot.left_top() + vec2(0.0, 2.0),
            Align2::LEFT_TOP,
            (g.show)(top),
            FontId::proportional(10.5),
            t.mute,
        );
        let points: Vec<egui::Pos2> = g
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| egui::pos2(x(i), y(*v)))
            .collect();
        // A light wash below the line, drawn as one strip so that no seams show
        let mut wash = egui::Mesh::default();
        let tint = t.mark.gamma_multiply(0.14);
        for (i, point) in points.iter().enumerate() {
            wash.colored_vertex(*point, tint);
            wash.colored_vertex(egui::pos2(point.x, plot.bottom()), tint);
            if i > 0 {
                let n = (i * 2) as u32;
                wash.add_triangle(n - 2, n - 1, n);
                wash.add_triangle(n - 1, n, n + 1);
            }
        }
        p.add(wash);
        p.line(points, Stroke::new(1.6, t.mark));
        if let Some(limit) = g.limit.filter(|l| *l <= top) {
            p.extend(egui::Shape::dashed_line(
                &[
                    egui::pos2(plot.left(), y(limit)),
                    egui::pos2(plot.right(), y(limit)),
                ],
                Stroke::new(1.0, t.soft),
                4.0,
                4.0,
            ));
        }
        if let Some(pos) = resp.hover_pos() {
            let i = (((pos.x - plot.left()) / plot.width()) * (count - 1) as f32)
                .round()
                .clamp(0.0, (count - 1) as f32) as usize;
            if let Some(v) = g.values.get(i) {
                p.vline(x(i), plot.y_range(), Stroke::new(1.0, t.mute));
                p.circle(
                    egui::pos2(x(i), y(*v)),
                    4.0,
                    t.mark,
                    Stroke::new(2.0, t.panel),
                );
                let ago = count - 1 - i;
                let when = match ago {
                    0 => "now".to_string(),
                    s if s < 60 => format!("{} s ago", s),
                    s => format!("{} min {} s ago", s / 60, s % 60),
                };
                resp.on_hover_text_at_pointer(format!("{}  ·  {}", (g.show)(*v), when));
            }
        }
        ui.label(RichText::new(g.note).size(11.5).color(t.mute));
    });
}

/// Rows of a name, a bar and a value, longest first.
pub fn bars(ui: &mut Ui, rows: &[(String, f64, String)]) {
    let t = pal(ui);
    let most = rows.iter().map(|r| r.1).fold(0.0f64, f64::max).max(1e-9);
    for (name, value, text) in rows {
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
        let name_w = (width * 0.42).min(330.0);
        let value_w = 92.0;
        let p = ui.painter_at(rect);
        let mut job = egui::text::LayoutJob::simple_singleline(
            name.clone(),
            FontId::proportional(13.0),
            t.text,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_w - 10.0);
        let galley = p.layout_job(job);
        p.galley(
            egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
            galley,
            t.text,
        );
        let room = (width - name_w - value_w).max(20.0);
        let len = (room as f64 * value / most).max(3.0) as f32;
        let bar = Rect::from_min_size(
            egui::pos2(rect.left() + name_w, rect.center().y - 6.0),
            vec2(len, 12.0),
        );
        p.rect_filled(
            bar,
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 4,
                se: 4,
            },
            t.mark,
        );
        p.text(
            egui::pos2(bar.right() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(12.5),
            t.soft,
        );
        resp.on_hover_text_at_pointer(format!("{}: {}", name, text));
    }
}

/// Upright bars, one per day.
pub fn day_bars(ui: &mut Ui, days: &[(String, f64)], show: impl Fn(f64) -> String) {
    let t = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    let plot = Rect::from_min_max(
        rect.min + vec2(0.0, 18.0),
        egui::pos2(rect.right(), rect.bottom() - 20.0),
    );
    let most = days.iter().map(|d| d.1).fold(0.0f64, f64::max);
    let top = round_up(most.max(0.001) as f32) as f64;
    let p = ui.painter();
    p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, t.line));
    p.hline(
        plot.x_range(),
        plot.top(),
        Stroke::new(1.0, t.line.gamma_multiply(0.55)),
    );
    p.text(
        plot.left_top() - vec2(0.0, 3.0),
        Align2::LEFT_BOTTOM,
        show(top),
        FontId::proportional(10.5),
        t.mute,
    );
    let slot = plot.width() / days.len().max(1) as f32;
    let hovered = resp
        .hover_pos()
        .map(|pos| ((pos.x - plot.left()) / slot).max(0.0) as usize);
    for (i, (day, value)) in days.iter().enumerate() {
        let left = plot.left() + slot * i as f32;
        let height = (plot.height() as f64 * value / top) as f32;
        let bar = Rect::from_min_max(
            egui::pos2(
                left + slot * 0.5 - (slot * 0.32).min(14.0),
                plot.bottom() - height,
            ),
            egui::pos2(left + slot * 0.5 + (slot * 0.32).min(14.0), plot.bottom()),
        );
        if height > 0.5 {
            p.rect_filled(
                bar,
                CornerRadius {
                    nw: 4,
                    ne: 4,
                    sw: 0,
                    se: 0,
                },
                if hovered == Some(i) { t.accent } else { t.mark },
            );
        }
        // Every other day when the labels would touch
        if slot > 44.0 || (days.len() - 1 - i) % 2 == 0 {
            p.text(
                egui::pos2(left + slot * 0.5, plot.bottom() + 5.0),
                Align2::CENTER_TOP,
                day,
                FontId::proportional(10.5),
                t.mute,
            );
        }
    }
    if let Some((day, value)) = hovered.and_then(|i| days.get(i)) {
        resp.on_hover_text_at_pointer(format!("{}: {}", day, show(*value)));
    }
}

/// A coloured dot with its meaning in words next to it.
pub fn status_dot(ui: &mut Ui, color: Color32, text: &str) {
    let t = pal(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, color);
        ui.label(RichText::new(text).size(12.5).color(t.soft));
    });
}

/// Puts equal columns next to each other, and below each other in a narrow window.
pub fn grid(ui: &mut Ui, min_width: f32, cells: Vec<Box<dyn FnOnce(&mut Ui) + '_>>) {
    let gap = 10.0;
    let fit = (((ui.available_width() + gap) / (min_width + gap)) as usize).max(1);
    let per_row = fit.min(cells.len().max(1));
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        let row: Vec<_> = cells.by_ref().take(per_row).collect();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.columns(per_row, |cols| {
                for (ui, cell) in cols.iter_mut().zip(row) {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    cell(ui);
                }
            });
        });
        ui.add_space(4.0);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn graph_scale_is_round() {
        for (v, top) in [
            (1.0, 1.0),
            (1.2, 2.0),
            (3.0, 5.0),
            (70.0, 100.0),
            (450.0, 500.0),
        ] {
            assert!(
                (super::round_up(v) - top).abs() < 0.01,
                "{} -> {}",
                v,
                super::round_up(v)
            );
        }
    }
}
