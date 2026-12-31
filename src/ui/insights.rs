//! What the PC and its programs did, from one day to a year. At the bottom of the dashboard.

use super::parts::*;
use super::theme::pal;
use super::Local;
use crate::egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind};
use crate::usage::{self, Action, Program, Report, Slot, Span};
use crate::*;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Measure {
    #[default]
    Processor,
    Memory,
    Graphics,
    Disk,
    Network,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum By {
    #[default]
    Work,
    Memory,
    Data,
    Awake,
}

/// What is chosen, and the numbers for it. Adding up a year for every frame would be a waste.
#[derive(Default)]
pub struct View {
    span: Span,
    back: u64,
    measure: Measure,
    by: By,
    open: Option<String>,
    all_programs: bool,
    ready: Option<((Span, u64, u64), Rc<Report>)>,
}

fn percent(v: f64) -> String {
    if v < 10.0 {
        format!("{:.1}%", v)
    } else {
        format!("{:.0}%", v)
    }
}

fn size(mb: f64) -> String {
    if mb >= 1_048_576.0 {
        format!("{:.1} TB", mb / 1_048_576.0)
    } else if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{:.0} MB", mb)
    }
}

fn duration(secs: f64) -> String {
    match secs.max(0.0) as u64 {
        0 => "none".to_string(),
        s if s < 60 => format!("{} s", s),
        s if s < 3600 => format!("{} min", s / 60),
        s if s < 360_000 => format!("{} h {} min", s / 3600, s % 3600 / 60),
        s => format!("{} h", s / 3600),
    }
}

fn name_of(p: &Program) -> &str {
    if p.name.is_empty() {
        "Everything else"
    } else {
        &p.name
    }
}

pub fn section(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    let view = &mut local.insights;
    ui.add_space(14.0);
    title_row(
        ui,
        "Insights",
        "What your PC and its programs did, and where you can save.",
        |_| {},
    );
    let now = now_epoch();
    ui.horizontal_wrapped(|ui| {
        for (span, name) in [
            (Span::Day, "Day"),
            (Span::Week, "7 days"),
            (Span::Month, "30 days"),
            (Span::Year, "Year"),
        ] {
            if chip(ui, name, view.span == span).clicked() {
                view.span = span;
                view.back = 0;
            }
        }
    });

    let key = (view.span, view.back, now / 60);
    if view.ready.as_ref().is_none_or(|(k, _)| *k != key) {
        let report = s
            .usage
            .report(view.span, view.back, now, local_offset_secs());
        view.ready = Some((key, Rc::new(report)));
    }
    let Some(r) = view.ready.as_ref().map(|(_, r)| Rc::clone(r)) else {
        return;
    };

    ui.horizontal(|ui| {
        if r.earlier && small(ui, "Earlier").clicked() {
            view.back += 1;
        }
        ui.label(heavy(r.title.as_str(), 14.0).color(pal(ui).text));
        if view.back > 0 && small(ui, "Later").clicked() {
            view.back -= 1;
        }
    });
    ui.add_space(4.0);

    if r.on_secs() < 1.0 {
        card(ui, |ui| {
            card_title(ui, "Nothing recorded here");
            hint(
                ui,
                if s.config.record_usage {
                    "The app writes down what programs use from now on. The first numbers appear after a minute."
                } else {
                    "Switch on \"Record what programs use\" below."
                },
            );
        });
    } else {
        numbers(ui, s, &r);
        advice(ui, s, &r);
        presence(ui, &r);
        busy(ui, view, &r);
        programs(ui, s, view, &r);
        if view.span != Span::Day {
            week(ui, &r);
        }
    }
    storage(ui, s, local);
}

fn numbers(ui: &mut egui::Ui, s: &SharedState, r: &Report) {
    let c = &s.config;
    let lit = (r.on_secs() - r.sum.dark).max(0.0) * c.active_watts as f64;
    let dark = r.sum.dark * (c.active_watts - c.monitor_watts).max(0.0) as f64;
    let kwh = (lit + dark) / 3_600_000.0;
    let cost = format!(
        "about {}{:.2}, an estimate",
        c.currency_symbol,
        kwh * c.electricity_rate_kwh as f64
    );
    let with_you = format!("{} with you", duration(r.sum.here));
    let memory = format!("memory {} on average", percent(r.average(r.sum.mem)));
    let list = [
        ("The PC was on", duration(r.on_secs()), with_you),
        (
            "On for nothing",
            duration(r.sum.idle),
            "nobody there, no job".to_string(),
        ),
        ("Electricity used", format!("{:.2} kWh", kwh), cost),
        ("Processor", percent(r.average(r.sum.cpu)), memory),
    ];
    let cells: Vec<Box<dyn FnOnce(&mut egui::Ui) + '_>> = list
        .iter()
        .map(|(label, value, note)| {
            Box::new(move |ui: &mut egui::Ui| stat(ui, label, value, note))
                as Box<dyn FnOnce(&mut egui::Ui)>
        })
        .collect();
    grid(ui, 190.0, cells);
}

fn advice(ui: &mut egui::Ui, s: &mut SharedState, r: &Report) {
    let tips = usage::tips(r, s.live_mem_total_gb as f64 * 1024.0, |process| {
        probes::is_ignored_app(process, &s.config.ignored_apps)
    });
    if tips.is_empty() {
        return;
    }
    card(ui, |ui| {
        card_title(ui, "Worth knowing");
        for (i, tip) in tips.iter().enumerate() {
            if i > 0 {
                line(ui);
            }
            setting(ui, &tip.title, &tip.about, |ui| match &tip.action {
                Action::None => {}
                Action::Times => {
                    if small(ui, "Change times").clicked() {
                        s.page = Page::Timing;
                    }
                }
                Action::Ignore(process) => {
                    if small(ui, "Ignore")
                        .on_hover_text("It will never keep the PC awake again")
                        .clicked()
                    {
                        s.ignore_app(process);
                    }
                }
            });
        }
    });
}

/// The part of a chart where the pointer is, with a light band behind it.
fn hovered_slot(
    ui: &egui::Ui,
    resp: &egui::Response,
    plot: Rect,
    slot: f32,
    count: usize,
) -> Option<usize> {
    let i = ((resp.hover_pos()?.x - plot.left()) / slot).max(0.0) as usize;
    if i >= count {
        return None;
    }
    let left = plot.left() + slot * i as f32;
    ui.painter().rect_filled(
        Rect::from_min_max(pos2(left, plot.top()), pos2(left + slot, plot.bottom())),
        4.0,
        pal(ui).raised,
    );
    Some(i)
}

/// When the PC was on: with someone, working alone, or for nothing.
fn presence(ui: &mut egui::Ui, r: &Report) {
    let t = pal(ui);
    const NAMES: [&str; 3] = ["You were here", "Working without you", "On for nothing"];
    let parts = |h: &usage::Hour| [h.here, h.work, h.idle];
    card(ui, |ui| {
        card_title(ui, "When the PC was on");
        ui.horizontal_wrapped(|ui| {
            for ((name, secs), color) in NAMES.iter().zip(parts(&r.sum)).zip(t.series) {
                status_dot(ui, color, &format!("{}: {}", name, duration(secs)));
                ui.add_space(10.0);
            }
        });
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
        let plot = Rect::from_min_max(
            rect.min + vec2(0.0, 20.0),
            pos2(rect.right(), rect.bottom() - 20.0),
        );
        let slot = plot.width() / r.slots.len().max(1) as f32;
        let hovered = hovered_slot(ui, &resp, plot, slot, r.slots.len());
        let most = r
            .slots
            .iter()
            .map(|x| parts(&x.sum).iter().sum::<f64>())
            .fold(0.0, f64::max);
        // Whole hours are easier to read than round thousands of seconds.
        let top = if most <= 3600.0 {
            3600.0
        } else {
            (most / 3600.0).ceil() * 3600.0
        };
        let p = ui.painter();
        p.hline(
            plot.x_range(),
            plot.top(),
            Stroke::new(1.0, t.line.gamma_multiply(0.55)),
        );
        p.text(
            plot.left_top() - vec2(0.0, 3.0),
            Align2::LEFT_BOTTOM,
            if top <= 3600.0 {
                "60 min".to_string()
            } else {
                format!("{:.0} h", top / 3600.0)
            },
            FontId::proportional(10.5),
            t.mute,
        );
        for (i, x) in r.slots.iter().enumerate() {
            let middle = plot.left() + slot * (i as f32 + 0.5);
            let half = (slot * 0.32).min(14.0);
            let mut bottom = plot.bottom();
            let values = parts(&x.sum);
            let highest = values.iter().rposition(|v| *v > 0.0);
            for (n, (secs, color)) in values.iter().zip(t.series).enumerate() {
                let height = (plot.height() as f64 * secs / top) as f32;
                if height < 0.5 {
                    continue;
                }
                let round = if highest == Some(n) { 4 } else { 0 };
                p.rect_filled(
                    Rect::from_min_max(
                        pos2(middle - half, bottom - height),
                        pos2(middle + half, bottom),
                    ),
                    CornerRadius {
                        nw: round,
                        ne: round,
                        sw: 0,
                        se: 0,
                    },
                    color,
                );
                // A gap in the colour of the card keeps the parts apart
                bottom -= height;
                if highest != Some(n) {
                    p.hline(
                        middle - half..=middle + half,
                        bottom,
                        Stroke::new(2.0, t.panel),
                    );
                }
            }
        }
        p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, t.line));
        labels(ui, plot, slot, &r.slots);
        if let Some(x) = hovered.and_then(|i| r.slots.get(i)) {
            let mut text = x.title.clone();
            for (name, secs) in NAMES.iter().zip(parts(&x.sum)) {
                text += &format!("\n{}: {}", name, duration(secs));
            }
            resp.on_hover_text_at_pointer(text);
        }
    });
}

/// The words below a chart, fewer of them when they would touch.
fn labels(ui: &egui::Ui, plot: Rect, slot: f32, slots: &[Slot]) {
    let widest = slots
        .iter()
        .map(|s| s.label.chars().count())
        .max()
        .unwrap_or(1) as f32
        * 6.0
        + 8.0;
    let step = (widest / slot.max(1.0)).ceil().max(1.0) as usize;
    for (i, s) in slots.iter().enumerate() {
        if i % step == 0 {
            ui.painter().text(
                pos2(plot.left() + slot * (i as f32 + 0.5), plot.bottom() + 5.0),
                Align2::CENTER_TOP,
                &s.label,
                FontId::proportional(10.5),
                pal(ui).mute,
            );
        }
    }
}

/// Bars of one kind over time.
fn columns(
    ui: &mut egui::Ui,
    height: f32,
    slots: &[Slot],
    values: &[f64],
    show: fn(f64) -> String,
) {
    let t = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let plot = Rect::from_min_max(
        rect.min + vec2(0.0, 20.0),
        pos2(rect.right(), rect.bottom() - 20.0),
    );
    let slot = plot.width() / slots.len().max(1) as f32;
    let hovered = hovered_slot(ui, &resp, plot, slot, slots.len());
    let most = values.iter().copied().fold(0.0, f64::max);
    let top = round_up(most.max(0.1) as f32) as f64;
    let p = ui.painter();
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
    for (i, v) in values.iter().enumerate() {
        let tall = (plot.height() as f64 * v / top) as f32;
        if tall < 0.5 {
            continue;
        }
        let middle = plot.left() + slot * (i as f32 + 0.5);
        let half = (slot * 0.32).min(14.0);
        p.rect_filled(
            Rect::from_min_max(
                pos2(middle - half, plot.bottom() - tall),
                pos2(middle + half, plot.bottom()),
            ),
            CornerRadius {
                nw: 4,
                ne: 4,
                sw: 0,
                se: 0,
            },
            if hovered == Some(i) { t.accent } else { t.mark },
        );
    }
    p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, t.line));
    labels(ui, plot, slot, slots);
    if let Some((s, v)) = hovered.and_then(|i| Some((slots.get(i)?, values.get(i)?))) {
        resp.on_hover_text_at_pointer(format!("{}\n{}", s.title, show(*v)));
    }
}

fn busy(ui: &mut egui::Ui, view: &mut View, r: &Report) {
    card(ui, |ui| {
        card_title(ui, "How busy it was");
        ui.horizontal_wrapped(|ui| {
            for (m, name) in [
                (Measure::Processor, "Processor"),
                (Measure::Memory, "Memory"),
                (Measure::Graphics, "Graphics card"),
                (Measure::Disk, "Disk"),
                (Measure::Network, "Network"),
            ] {
                if chip(ui, name, view.measure == m).clicked() {
                    view.measure = m;
                }
            }
        });
        let measure = view.measure;
        let value = |x: &Slot| match measure {
            Measure::Processor => x.average(x.sum.cpu),
            Measure::Memory => x.average(x.sum.mem),
            Measure::Graphics => x.average(x.sum.gpu),
            Measure::Disk => x.sum.disk,
            Measure::Network => x.sum.net,
        };
        let values: Vec<f64> = r.slots.iter().map(value).collect();
        let (show, about): (fn(f64) -> String, String) = match measure {
            Measure::Processor => (percent, average_text(r, r.sum.cpu)),
            Measure::Memory => (percent, average_text(r, r.sum.mem)),
            Measure::Graphics => (percent, average_text(r, r.sum.gpu)),
            Measure::Disk => (size, format!("{} read and written.", size(r.sum.disk))),
            Measure::Network => (size, format!("{} sent and received.", size(r.sum.net))),
        };
        hint(ui, about);
        columns(ui, 150.0, &r.slots, &values, show);
    });
}

fn average_text(r: &Report, sum: f64) -> String {
    format!(
        "{} on average while the PC was on.",
        percent(r.average(sum))
    )
}

fn programs(ui: &mut egui::Ui, s: &mut SharedState, view: &mut View, r: &Report) {
    let t = pal(ui);
    card(ui, |ui| {
        card_title(ui, "Which programs used the most");
        ui.horizontal_wrapped(|ui| {
            for (by, name) in [
                (By::Work, "Processor"),
                (By::Memory, "Memory"),
                (By::Data, "Read and written"),
                (By::Awake, "Kept the PC awake"),
            ] {
                if chip(ui, name, view.by == by).clicked() {
                    view.by = by;
                    view.all_programs = false;
                }
            }
        });
        let by = view.by;
        hint(
            ui,
            match by {
                By::Work => "Part of all the work that programs did. Click a program for more.",
                By::Memory => "On average while it was open. Click a program for more.",
                By::Data => {
                    "Files, and on Windows also what it exchanged with other programs and the network."
                }
                By::Awake => "While you were away.",
            },
        );
        let value = |p: &Program| match by {
            By::Work => r.share(p) * 100.0,
            // Memory of something that ran for a moment says nothing
            By::Memory if p.sum.secs < 0.02 * r.on_secs() => 0.0,
            By::Memory => p.sum.mem_mb(),
            By::Data => p.sum.data,
            By::Awake => p.sum.awake,
        };
        let show = |v: f64| match by {
            By::Work => percent(v),
            By::Memory | By::Data => size(v),
            By::Awake => duration(v),
        };
        let mut rows: Vec<(&Program, f64)> = r
            .programs
            .iter()
            .map(|p| (p, value(p)))
            .filter(|(p, v)| {
                let enough = match by {
                    By::Work => 0.05,
                    By::Memory | By::Data => 1.0,
                    By::Awake => 1.0,
                };
                // "Everything else" is many programs, so it only fits where parts add up
                *v >= enough && (by == By::Work || !p.name.is_empty())
            })
            .collect();
        rows.sort_by(|a, b| {
            (a.0.name.is_empty())
                .cmp(&b.0.name.is_empty())
                .then(b.1.total_cmp(&a.1))
        });
        if rows.is_empty() {
            hint(ui, "None in this period.");
            return;
        }
        let most = rows.iter().map(|x| x.1).fold(1e-9, f64::max);
        let count = rows.len();
        let limit = if view.all_programs { 40 } else { 8 };
        for (p, v) in rows.into_iter().take(limit) {
            let open = view.open.as_deref() == Some(name_of(p));
            if program_row(ui, name_of(p), &show(v), v / most, open).clicked() {
                view.open = (!open).then(|| name_of(p).to_string());
            }
            if open {
                details(ui, s, r, p);
            }
        }
        if count > 8 {
            ui.add_space(4.0);
            let text = if view.all_programs {
                "Show fewer"
            } else {
                "Show more"
            };
            if small(ui, text).clicked() {
                view.all_programs = !view.all_programs;
            }
        }
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new("Programs with the same name are counted together.")
                .size(12.0)
                .color(t.mute),
        );
    });
}

fn program_row(ui: &mut egui::Ui, name: &str, text: &str, part: f64, open: bool) -> egui::Response {
    let t = pal(ui);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let p = ui.painter_at(rect);
    if resp.hovered() || open || resp.has_focus() {
        p.rect_filled(rect, 6.0, t.raised);
    }
    let name_w = (width * 0.36).min(300.0);
    let value_w = 110.0;
    let mut job =
        egui::text::LayoutJob::simple_singleline(name.into(), FontId::proportional(13.0), t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(name_w - 20.0);
    let galley = p.layout_job(job);
    p.galley(
        pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0),
        galley,
        t.text,
    );
    let room = (width - name_w - value_w).max(20.0);
    let bar = Rect::from_min_size(
        pos2(rect.left() + name_w, rect.center().y - 6.0),
        vec2((room * part as f32).max(3.0), 12.0),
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
        pos2(bar.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.5),
        t.soft,
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", name, text))
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Everything about one program, below its row.
fn details(ui: &mut egui::Ui, s: &mut SharedState, r: &Report, p: &Program) {
    let t = pal(ui);
    app_subcard_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let own = p.sum.cpu / p.sum.secs.max(1.0);
        for (what, value) in [
            (
                "Processor",
                format!(
                    "{} on average while open, {} of all the work",
                    percent(own),
                    percent(r.share(p) * 100.0)
                ),
            ),
            ("Memory", format!("{} on average", size(p.sum.mem_mb()))),
            ("Read and written", size(p.sum.data)),
            ("Open for", duration(p.sum.secs)),
            ("Kept the PC awake", duration(p.sum.awake)),
        ] {
            ui.horizontal(|ui| {
                super::history::cell(ui, 150.0, what.to_string(), t.mute);
                ui.label(egui::RichText::new(value).size(13.0).color(t.text));
            });
        }
        if r.programs_per_slot {
            hint(ui, "Its part of the processor over time:");
            let values: Vec<f64> = p
                .slots
                .iter()
                .zip(&r.slots)
                .map(|(u, x)| x.average(u.cpu))
                .collect();
            columns(ui, 110.0, &r.slots, &values, percent);
        }
        if !p.process.is_empty() {
            ui.horizontal(|ui| {
                if probes::is_ignored_app(&p.process, &s.config.ignored_apps) {
                    hint(ui, "Ignored: it never keeps the PC awake.");
                } else {
                    if small(ui, "Ignore").clicked() {
                        s.ignore_app(&p.process);
                    }
                    hint(ui, "Then it never keeps the PC awake.");
                }
            });
        }
    });
    ui.add_space(4.0);
}

/// Weekdays and hours: the stronger the colour, the busier the processor.
fn week(ui: &mut egui::Ui, r: &Report) {
    let t = pal(ui);
    card(ui, |ui| {
        card_title(ui, "Your usual week");
        let most = r
            .week
            .iter()
            .flatten()
            .flatten()
            .copied()
            .fold(1.0f32, f32::max);
        hint(
            ui,
            format!(
                "Average use of the processor at each hour. The strongest colour is {}. Empty means off.",
                percent(most as f64)
            ),
        );
        let row = 22.0;
        let left = 40.0;
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), row * 7.0 + 18.0), Sense::hover());
        let cell_w = (rect.width() - left) / 24.0;
        let p = ui.painter();
        for (day, hours) in r.week.iter().enumerate() {
            let y = rect.top() + row * day as f32;
            p.text(
                pos2(rect.left(), y + row / 2.0),
                Align2::LEFT_CENTER,
                usage::weekday_name(day),
                FontId::proportional(11.5),
                t.mute,
            );
            for (hour, v) in hours.iter().enumerate() {
                let cell = Rect::from_min_size(
                    pos2(rect.left() + left + cell_w * hour as f32, y),
                    vec2(cell_w, row),
                )
                .shrink(1.0);
                match v {
                    Some(v) => {
                        let color = t
                            .raised
                            .lerp_to_gamma(t.mark, 0.12 + 0.88 * (v / most).clamp(0.0, 1.0));
                        p.rect_filled(cell, 3.0, color);
                    }
                    None => {
                        p.rect_stroke(
                            cell,
                            3.0,
                            Stroke::new(1.0, t.line.gamma_multiply(0.5)),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
        }
        for hour in (0..24).step_by(3) {
            p.text(
                pos2(
                    rect.left() + left + cell_w * (hour as f32 + 0.5),
                    rect.top() + row * 7.0 + 3.0,
                ),
                Align2::CENTER_TOP,
                format!("{:02}", hour),
                FontId::proportional(10.5),
                t.mute,
            );
        }
        if let Some(pos) = resp.hover_pos() {
            let (x, y) = (pos.x - rect.left() - left, pos.y - rect.top());
            let (hour, day) = ((x / cell_w) as usize, (y / row) as usize);
            if x >= 0.0 && hour < 24 && day < 7 {
                let text = match r.week[day][hour] {
                    Some(v) => format!("{} of the processor", percent(v as f64)),
                    None => "The PC was off".to_string(),
                };
                resp.on_hover_text_at_pointer(format!(
                    "{} {:02}:00\n{}",
                    usage::weekday_name(day),
                    hour,
                    text
                ));
            }
        }
    });
}

fn storage(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    card(ui, |ui| {
        s.config_dirty |= toggle_setting(
            ui,
            "Record what programs use",
            "Names and numbers only, stored on this PC for about a year.",
            &mut s.config.record_usage,
        );
        ui.horizontal(|ui| {
            if local.confirmed(
                ui,
                "usage",
                "Delete the insights",
                "Yes, delete all of them",
            ) {
                s.usage.clear();
                local.insights.ready = None;
                local.insights.back = 0;
                s.set_toast("The insights are empty.");
            }
        });
    });
}
