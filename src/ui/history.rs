//! A timeline of the PC: who was there, what kept it awake, when it slept, and why.

use super::parts::*;
use super::theme::{bold, pal, Palette};
use super::Local;
use crate::egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke};
use crate::story::{aways, Away, Kind as What, Part};
use crate::usage::{date, day_number, day_text, month_name, weekday, weekday_name};
use crate::*;
use std::rc::Rc;

const HOUR: u64 = 3600;
const DAY: u64 = 86_400;
const NAMES: f32 = 168.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Span {
    Hour,
    #[default]
    Day,
    Week,
    Month,
    Year,
}

struct Shown {
    from: u64,
    to: u64,
    title: String,
    parts: Vec<Part>,
    aways: Vec<Away>,
}

/// What is chosen, and what was found for it.
#[derive(Default)]
pub struct View {
    span: Span,
    /// Some moment in the chosen time. 0 is now.
    at: u64,
    open: Option<u64>,
    /// Scroll to the opened entry once
    jump: bool,
    all: bool,
    ready: Option<((Span, u64, u64), Rc<Shown>)>,
}

fn local_day(epoch: u64, zone: i64) -> u64 {
    epoch.saturating_add_signed(zone) / DAY
}

/// Where the chosen time begins and ends, and what it is called.
fn range(span: Span, at: u64, now: u64, zone: i64) -> (u64, u64, String) {
    let day = local_day(at, zone);
    let today = local_day(now, zone);
    let begin = |day: u64| (day * DAY).saturating_add_signed(-zone);
    let (y, m, _) = date(day);
    let name = match today.saturating_sub(day) {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        _ => format!("{} {} {}", weekday_name(weekday(day)), day_text(day), y),
    };
    match span {
        Span::Hour => {
            let hour = at.saturating_add_signed(zone) % DAY / HOUR;
            let from = begin(day) + hour * HOUR;
            let title = format!("{}, {:02}:00 to {:02}:00", name, hour, hour + 1);
            (from, from + HOUR, title)
        }
        Span::Day => (begin(day), begin(day + 1), name),
        Span::Week => {
            let first = day.saturating_sub(6);
            let title = format!("{} to {}", day_text(first), day_text(day));
            (begin(first), begin(day + 1), title)
        }
        Span::Month => {
            let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
            (
                begin(day_number(y, m, 1)),
                begin(day_number(ny, nm, 1)),
                format!("{} {}", month_name(m), y),
            )
        }
        Span::Year => (
            begin(day_number(y, 1, 1)),
            begin(day_number(y + 1, 1, 1)),
            y.to_string(),
        ),
    }
}

fn time(epoch: u64, zone: i64) -> String {
    let secs = epoch.saturating_add_signed(zone) % DAY;
    format!("{:02}:{:02}", secs / HOUR, secs % HOUR / 60)
}

fn long(secs: u64) -> String {
    match secs {
        0 => "none".to_string(),
        _ => crate::story::long(secs),
    }
}

fn color(t: &Palette, kind: What) -> Color32 {
    match kind {
        What::Here => t.series[0],
        What::Work => t.series[1],
        What::Wait => t.series[2],
        What::Sleep => t.mute,
        What::Dark => t.soft,
    }
}

fn name(kind: What) -> &'static str {
    kind.name()
}

fn sum(parts: &[Part], kind: What) -> u64 {
    parts
        .iter()
        .filter(|p| p.kind == kind)
        .map(Part::secs)
        .sum()
}

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    title_row(
        ui,
        "History",
        "What your PC did, minute by minute, and why it went to sleep.",
        |ui| {
            let json = button(ui, "Copy as JSON", Kind::Normal)
                .on_hover_text("Everything that is shown below, for programs")
                .clicked();
            let table = button(ui, "Copy as table", Kind::Normal)
                .on_hover_text("Everything that is shown below, for a spreadsheet or a chat")
                .clicked();
            if !json && !table {
                return;
            }
            let shown = local.history.ready.as_ref().map(|(_, r)| Rc::clone(r));
            match shown.filter(|r| !r.parts.is_empty()) {
                Some(r) => {
                    let make = if json {
                        story::to_json
                    } else {
                        story::to_table
                    };
                    copy_text_reliable(ui.ctx(), &make(&r.parts, local_offset_secs()));
                    s.set_toast(format!("Copied {} entries: {}.", r.parts.len(), r.title));
                }
                None => s.set_toast("There is nothing to copy for this time."),
            }
        },
    );
    let mut view = std::mem::take(&mut local.history);
    timeline_page(ui, s, &mut view);
    local.history = view;
    storage(ui, s, local);
}

fn timeline_page(ui: &mut egui::Ui, s: &mut SharedState, view: &mut View) {
    let now = now_epoch();
    let zone = local_offset_secs();
    ui.horizontal_wrapped(|ui| {
        for (span, name) in [
            (Span::Hour, "Hour"),
            (Span::Day, "Day"),
            (Span::Week, "7 days"),
            (Span::Month, "Month"),
            (Span::Year, "Year"),
        ] {
            if chip(ui, name, view.span == span).clicked() {
                view.span = span;
                view.all = false;
            }
        }
    });

    let at = if view.at == 0 { now } else { view.at.min(now) };
    let (from, to, _) = range(view.span, at, now, zone);
    // The running time moves on, finished time does not
    let age = if to > now { now / 10 } else { 0 };
    let key = (view.span, from, age);
    if view.ready.as_ref().is_none_or(|(k, _)| *k != key) {
        view.ready = Some((key, Rc::new(look_up(s, view.span, at, now, zone))));
    }
    let Some(shown) = view.ready.as_ref().map(|(_, r)| Rc::clone(r)) else {
        return;
    };

    ui.horizontal(|ui| {
        let earlier = s.story.first().is_some_and(|first| first < shown.from);
        if earlier && small(ui, "Earlier").clicked() {
            view.at = shown.from - 1;
            view.all = false;
        }
        ui.label(heavy(shown.title.as_str(), 14.0).color(pal(ui).text));
        if shown.to <= now {
            if small(ui, "Later").clicked() {
                let next = match view.span {
                    Span::Week => shown.to + 6 * DAY,
                    _ => shown.to,
                };
                view.at = if next >= now { 0 } else { next };
                view.all = false;
            }
            if small(ui, "Now").clicked() {
                view.at = 0;
                view.all = false;
            }
        }
    });
    ui.add_space(4.0);

    if shown.parts.is_empty() {
        card(ui, |ui| {
            card_title(ui, "Nothing recorded here");
            hint(
                ui,
                if s.config.block_history_enabled {
                    "The app was not running, or the PC was off."
                } else {
                    "Switch on \"Keep a history\" below."
                },
            );
        });
        return;
    }
    numbers(ui, &shown);
    match view.span {
        Span::Hour | Span::Day => lanes(ui, view, &shown, zone),
        Span::Week | Span::Month => days(ui, view, &shown, now, zone),
        Span::Year => months(ui, view, &shown, zone),
    }
    if !matches!(view.span, Span::Hour | Span::Day) {
        reasons(ui, &shown);
    }
    stories(ui, s, view, &shown, zone);
}

fn look_up(s: &SharedState, span: Span, at: u64, now: u64, zone: i64) -> Shown {
    let (from, to, title) = range(span, at, now, zone);
    // Somebody may have left before the chosen time began
    let around = s.story.between(from.saturating_sub(DAY), to + DAY);
    let mut found = aways(&around, now);
    found.retain(|a| a.to > from && a.from < to);
    Shown {
        from,
        to,
        title,
        parts: s.story.between(from, to),
        aways: found,
    }
}

fn numbers(ui: &mut egui::Ui, shown: &Shown) {
    let sleeps = shown.parts.iter().filter(|p| p.kind == What::Sleep).count();
    let times = match sleeps {
        0 => "no sleep".to_string(),
        1 => "once".to_string(),
        n => format!("{} times", n),
    };
    let dark = match sum(&shown.parts, What::Dark) {
        0 => "screen never off".to_string(),
        secs => format!("screen off {}", long(secs)),
    };
    let list = [
        (What::Here, "at the PC".to_string()),
        (What::Work, "while you were away".to_string()),
        (What::Wait, dark),
        (What::Sleep, times),
    ];
    let cells: Vec<Box<dyn FnOnce(&mut egui::Ui) + '_>> = list
        .iter()
        .map(|(kind, note)| {
            let secs = sum(&shown.parts, *kind);
            Box::new(move |ui: &mut egui::Ui| stat(ui, name(*kind), &long(secs), note))
                as Box<dyn FnOnce(&mut egui::Ui)>
        })
        .collect();
    grid(ui, 190.0, cells);
}

// ------------------------------------------------------------------------------ drawing

fn legend(ui: &mut egui::Ui) {
    let t = pal(ui);
    ui.horizontal_wrapped(|ui| {
        for kind in [What::Here, What::Work, What::Wait] {
            status_dot(ui, color(&t, kind), name(kind));
            ui.add_space(8.0);
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 10.0), Sense::hover());
        hollow(ui.painter(), rect, &t);
        ui.label(egui::RichText::new("Asleep").size(12.5).color(t.soft));
        ui.add_space(8.0);
        hint(ui, "Empty: off");
    });
}

/// Asleep is a frame and not a colour, so that nobody has to tell four colours apart.
fn hollow(p: &egui::Painter, rect: Rect, t: &Palette) {
    p.rect(
        rect,
        3.0,
        t.raised,
        Stroke::new(1.0, t.mute),
        egui::StrokeKind::Inside,
    );
}

struct Scale {
    plot: Rect,
    from: u64,
    to: u64,
}

impl Scale {
    fn x(&self, at: u64) -> f32 {
        let part = at.saturating_sub(self.from) as f64 / (self.to - self.from).max(1) as f64;
        self.plot.left() + self.plot.width() * part.min(1.0) as f32
    }

    fn at(&self, x: f32) -> u64 {
        let part = ((x - self.plot.left()) / self.plot.width().max(1.0)).clamp(0.0, 1.0);
        self.from + ((self.to - self.from) as f64 * part as f64) as u64
    }

    /// A stretch of time, never too narrow to see.
    fn bar(&self, from: u64, to: u64) -> Rect {
        let left = self.x(from);
        let right = self.x(to).max(left + 1.5);
        Rect::from_min_max(
            pos2(left, self.plot.top()),
            pos2(right.min(self.plot.right() + 1.5), self.plot.bottom()),
        )
    }
}

/// The colours of what happened, from left to right.
fn paint(ui: &egui::Ui, scale: &Scale, parts: &[Part]) {
    let t = pal(ui);
    let p = ui.painter();
    p.rect_filled(scale.plot, 3.0, t.ink);
    let mut run: Option<(What, u64, u64)> = None;
    let mut runs = Vec::new();
    for q in parts.iter().filter(|p| p.kind != What::Dark) {
        if q.to <= scale.from || q.from >= scale.to {
            continue;
        }
        let (from, to) = (q.from.max(scale.from), q.to.min(scale.to));
        match &mut run {
            Some(r) if r.0 == q.kind && from.saturating_sub(r.2) <= 5 => r.2 = to,
            _ => runs.extend(run.replace((q.kind, from, to))),
        }
    }
    runs.extend(run);
    for (kind, from, to) in runs {
        let bar = scale.bar(from, to);
        if kind == What::Sleep {
            hollow(p, bar, &t);
            if bar.width() > 52.0 && bar.height() > 18.0 {
                p.text(
                    bar.center(),
                    Align2::CENTER_CENTER,
                    "Asleep",
                    FontId::proportional(11.5),
                    t.soft,
                );
            }
        } else {
            p.rect_filled(bar, 0.0, color(&t, kind));
        }
        if bar.width() > 5.0 {
            // A gap in the colour of the card keeps the parts apart
            p.vline(bar.right(), bar.y_range(), Stroke::new(1.0, t.panel));
        }
    }
}

/// One line of the timeline: its name on the left, time on the right.
fn row(
    ui: &mut egui::Ui,
    title: &str,
    height: f32,
    from: u64,
    to: u64,
    ticks: u64,
) -> (Scale, egui::Response) {
    let t = pal(ui);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.to_string(),
        FontId::proportional(12.5),
        t.soft,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(NAMES - 12.0);
    let text = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(rect.left(), rect.center().y - text.size().y / 2.0),
        text,
        t.soft,
    );
    let scale = Scale {
        plot: Rect::from_min_max(pos2(rect.left() + NAMES, rect.top()), rect.max),
        from,
        to,
    };
    let mut at = from;
    while at < to {
        ui.painter().vline(
            scale.x(at),
            scale.plot.y_range().expand(3.0),
            Stroke::new(1.0, t.line.gamma_multiply(0.6)),
        );
        at += ticks;
    }
    (scale, resp)
}

fn axis(ui: &mut egui::Ui, from: u64, to: u64, ticks: u64, zone: i64) {
    let t = pal(ui);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
    let scale = Scale {
        plot: Rect::from_min_max(pos2(rect.left() + NAMES, rect.top()), rect.max),
        from,
        to,
    };
    let mut at = from;
    while at < to {
        ui.painter().text(
            pos2(scale.x(at), rect.top()),
            Align2::LEFT_TOP,
            time(at, zone),
            FontId::proportional(10.5),
            t.mute,
        );
        at += ticks;
    }
}

fn describe(p: &Part, zone: i64) -> String {
    let mut text = format!(
        "{} to {}, {}\n{}",
        time(p.from, zone),
        time(p.to, zone),
        long(p.secs()),
        name(p.kind)
    );
    for (why, secs) in p.why.iter().take(4) {
        text += &format!("\n{}", why);
        if *secs > 0 && p.why.len() > 1 {
            text += &format!(" ({})", long(*secs));
        }
    }
    for r in p.programs.iter().take(4) {
        text += &format!("\n{}: {:.0}% of the processor", friendly(&r.0), r.1);
    }
    text
}

fn friendly(process: &str) -> String {
    jobs::friendly_name(process)
}

/// An hour or a day: every part, what kept it awake and what was busy, below each other.
fn lanes(ui: &mut egui::Ui, view: &mut View, shown: &Shown, zone: i64) {
    let t = pal(ui);
    let (from, to) = (shown.from, shown.to);
    let ticks = if view.span == Span::Hour {
        600
    } else {
        3 * HOUR
    };
    card(ui, |ui| {
        card_title(ui, "Timeline");
        legend(ui);
        ui.add_space(6.0);
        let (scale, resp) = row(ui, "The PC", 34.0, from, to, ticks);
        paint(ui, &scale, &shown.parts);
        let pointed = resp
            .hover_pos()
            .filter(|p| p.x >= scale.plot.left())
            .map(|p| scale.at(p.x));
        if let Some(at) = pointed {
            let part = shown
                .parts
                .iter()
                .find(|p| p.kind != What::Dark && p.from <= at && p.to > at);
            if resp.clicked() {
                view.at = at;
                view.open = shown
                    .aways
                    .iter()
                    .find(|a| a.from <= at && a.to >= at)
                    .map(|a| a.from);
                view.jump = view.open.is_some();
            }
            let text = match part {
                Some(p) => describe(p, zone),
                None => format!("{}\nThe PC or the app was off", time(at, zone)),
            };
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text_at_pointer(text);
        }

        let (scale, resp) = row(ui, "Screen off", 12.0, from, to, ticks);
        ui.painter().rect_filled(scale.plot, 3.0, t.ink);
        for d in shown.parts.iter().filter(|p| p.kind == What::Dark) {
            ui.painter()
                .rect_filled(scale.bar(d.from, d.to), 2.0, t.soft);
        }
        if let Some(at) = resp.hover_pos().map(|p| scale.at(p.x)) {
            let dark = shown
                .parts
                .iter()
                .find(|p| p.kind == What::Dark && p.from <= at && p.to > at);
            if let Some(d) = dark {
                resp.on_hover_text_at_pointer(describe(d, zone));
            }
        }

        let kept = tracks(shown, |p| {
            if p.kind == What::Work {
                p.why.iter().map(|w| (w.0.clone(), w.1 as f64)).collect()
            } else {
                Vec::new()
            }
        });
        track_rows(ui, "What kept it awake", &kept, shown, ticks, |p, v| {
            let part = (v / p.secs().max(1) as f64).clamp(0.0, 1.0);
            (part as f32, format!("for {}", long(v as u64)))
        });
        let busy = tracks(shown, |p| {
            p.programs
                .iter()
                .map(|r| (friendly(&r.0), r.1 as f64))
                .collect()
        });
        track_rows(ui, "Busiest programs", &busy, shown, ticks, |_, v| {
            ((v / 25.0) as f32, format!("{:.1}% of the processor", v))
        });
        axis(ui, from, to, ticks, zone);
        ui.add_space(4.0);
        hint(
            ui,
            if view.span == Span::Day {
                "Click a part of the first line to see why. Choose Hour afterwards to zoom in there."
            } else {
                "Click a part of the first line to see why."
            },
        );
    });
}

struct Track {
    name: String,
    weight: f64,
    /// Which part, and how much
    marks: Vec<(usize, f64)>,
}

/// The six biggest lines, for example one per program.
fn tracks(shown: &Shown, of: impl Fn(&Part) -> Vec<(String, f64)>) -> Vec<Track> {
    let mut list: Vec<Track> = Vec::new();
    for (i, p) in shown.parts.iter().enumerate() {
        for (name, value) in of(p) {
            let weight = value * p.secs() as f64;
            match list.iter_mut().find(|t| t.name == name) {
                Some(t) => {
                    t.weight += weight;
                    match t.marks.last_mut() {
                        // Two processes with the same name
                        Some(last) if last.0 == i => last.1 += value,
                        _ => t.marks.push((i, value)),
                    }
                }
                None => list.push(Track {
                    name,
                    weight,
                    marks: vec![(i, value)],
                }),
            }
        }
    }
    list.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    list.truncate(6);
    list
}

fn track_rows(
    ui: &mut egui::Ui,
    title: &str,
    list: &[Track],
    shown: &Shown,
    ticks: u64,
    show: impl Fn(&Part, f64) -> (f32, String),
) {
    if list.is_empty() {
        return;
    }
    let t = pal(ui);
    let zone = local_offset_secs();
    ui.add_space(8.0);
    ui.label(heavy(title, 12.5).color(t.text));
    for track in list {
        let (scale, resp) = row(ui, &track.name, 16.0, shown.from, shown.to, ticks);
        let at = resp.hover_pos().map(|p| scale.at(p.x));
        let mut text = None;
        for (i, value) in &track.marks {
            let Some(p) = shown.parts.get(*i) else {
                continue;
            };
            let (strength, words) = show(p, *value);
            // Weak marks still have to be seen
            let shade = t.mark.gamma_multiply(0.3 + 0.7 * strength.clamp(0.0, 1.0));
            ui.painter()
                .rect_filled(scale.bar(p.from, p.to), 0.0, shade);
            if at.is_some_and(|at| p.from <= at && p.to > at) {
                text = Some(format!(
                    "{}\n{} to {}, {}",
                    track.name,
                    time(p.from, zone),
                    time(p.to, zone),
                    words
                ));
            }
        }
        resp.on_hover_text_at_pointer(text.unwrap_or_else(|| track.name.clone()));
    }
}

/// A week or a month: one line per day.
fn days(ui: &mut egui::Ui, view: &mut View, shown: &Shown, now: u64, zone: i64) {
    let count = (shown.to - shown.from) / DAY;
    let height = if count > 7 { 13.0 } else { 26.0 };
    card(ui, |ui| {
        card_title(ui, "Every day");
        legend(ui);
        ui.add_space(6.0);
        for i in 0..count {
            let from = shown.from + i * DAY;
            if from > now {
                break;
            }
            let day = local_day(from, zone);
            let title = format!("{} {}", weekday_name(weekday(day)), day_text(day));
            let parts: Vec<Part> = shown
                .parts
                .iter()
                .filter(|p| p.to > from && p.from < from + DAY)
                .cloned()
                .collect();
            let (scale, resp) = row(ui, &title, height, from, from + DAY, 3 * HOUR);
            paint(ui, &scale, &parts);
            if resp.clicked() {
                let x = resp.interact_pointer_pos().map_or(0.0, |p| p.x);
                view.at = if x > scale.plot.left() {
                    scale.at(x).min(now)
                } else {
                    from
                };
                view.span = Span::Day;
                view.all = false;
            }
            let cut = |kind| {
                parts
                    .iter()
                    .filter(|p| p.kind == kind)
                    .map(|p| p.to.min(from + DAY) - p.from.max(from))
                    .sum::<u64>()
            };
            let mut text = title.clone();
            for kind in [What::Here, What::Work, What::Wait, What::Sleep] {
                text += &format!("\n{}: {}", name(kind), long(cut(kind)));
            }
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text_at_pointer(text);
        }
        axis(ui, shown.from, shown.from + DAY, 3 * HOUR, zone);
        ui.add_space(4.0);
        hint(ui, "Click a day to open it.");
    });
}

/// A year: how the hours of every month were used.
fn months(ui: &mut egui::Ui, view: &mut View, shown: &Shown, zone: i64) {
    let t = pal(ui);
    const KINDS: [What; 4] = [What::Here, What::Work, What::Wait, What::Sleep];
    let (year, _, _) = date(local_day(shown.from, zone));
    let mut sums = [[0u64; 4]; 12];
    for p in &shown.parts {
        if let Some(k) = KINDS.iter().position(|k| *k == p.kind) {
            let (_, m, _) = date(local_day(p.from, zone));
            sums[(m as usize - 1).min(11)][k] += p.secs();
        }
    }
    card(ui, |ui| {
        card_title(ui, "Every month");
        legend(ui);
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::click());
        let plot = Rect::from_min_max(
            rect.min + vec2(0.0, 20.0),
            pos2(rect.right(), rect.bottom() - 20.0),
        );
        let most = sums
            .iter()
            .map(|m| m.iter().sum::<u64>())
            .max()
            .unwrap_or(0);
        let top = (most as f64 / 36_000.0).ceil().max(1.0) * 36_000.0;
        let slot = plot.width() / 12.0;
        let pointed = resp
            .hover_pos()
            .map(|p| (((p.x - plot.left()) / slot).max(0.0) as usize).min(11));
        let p = ui.painter();
        p.hline(
            plot.x_range(),
            plot.top(),
            Stroke::new(1.0, t.line.gamma_multiply(0.55)),
        );
        p.text(
            plot.left_top() - vec2(0.0, 3.0),
            Align2::LEFT_BOTTOM,
            format!("{:.0} h", top / 3600.0),
            FontId::proportional(10.5),
            t.mute,
        );
        for (i, month) in sums.iter().enumerate() {
            let middle = plot.left() + slot * (i as f32 + 0.5);
            let half = (slot * 0.32).min(18.0);
            let mut bottom = plot.bottom();
            for (kind, secs) in KINDS.iter().zip(month) {
                let height = (plot.height() as f64 * *secs as f64 / top) as f32;
                if height < 0.5 {
                    continue;
                }
                let bar = Rect::from_min_max(
                    pos2(middle - half, bottom - height),
                    pos2(middle + half, bottom),
                );
                if *kind == What::Sleep {
                    hollow(p, bar, &t);
                } else {
                    p.rect_filled(bar, CornerRadius::ZERO, color(&t, *kind));
                }
                bottom -= height;
                p.hline(bar.x_range(), bottom, Stroke::new(2.0, t.panel));
            }
            p.text(
                pos2(middle, plot.bottom() + 5.0),
                Align2::CENTER_TOP,
                month_name(i as u32 + 1),
                FontId::proportional(10.5),
                if pointed == Some(i) { t.text } else { t.mute },
            );
        }
        p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, t.line));
        if let Some(i) = pointed {
            if resp.clicked() && sums[i].iter().any(|s| *s > 0) {
                // The middle of the day, so that the time zone does not matter
                view.at = day_number(year, i as u32 + 1, 1) * DAY + DAY / 2;
                view.span = Span::Month;
                view.all = false;
            }
            let mut text = format!("{} {}", month_name(i as u32 + 1), year);
            for (kind, secs) in KINDS.iter().zip(sums[i]) {
                text += &format!("\n{}: {}", name(*kind), long(secs));
            }
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text_at_pointer(text);
        }
        hint(ui, "Click a month to open it.");
    });
}

fn reasons(ui: &mut egui::Ui, shown: &Shown) {
    let mut list: Vec<(String, u64)> = Vec::new();
    for (why, secs) in shown
        .parts
        .iter()
        .filter(|p| p.kind == What::Work)
        .flat_map(|p| &p.why)
    {
        match list.iter_mut().find(|r| r.0 == *why) {
            Some(r) => r.1 += secs,
            None => list.push((why.clone(), *secs)),
        }
    }
    if list.is_empty() {
        return;
    }
    list.sort_by(|a, b| b.1.cmp(&a.1));
    let rows: Vec<(String, f64, String)> = list
        .into_iter()
        .take(8)
        .map(|(why, secs)| (why, secs as f64, long(secs)))
        .collect();
    card(ui, |ui| {
        card_title(ui, "What kept it awake");
        bars(ui, &rows);
    });
}

// ------------------------------------------------------------------------------ stories

/// Every time nobody was there: what happened, step by step.
fn stories(ui: &mut egui::Ui, s: &mut SharedState, view: &mut View, shown: &Shown, zone: i64) {
    const FEW: usize = 12;
    card(ui, |ui| {
        card_title(ui, "Every time you were away, and why");
        if shown.aways.is_empty() {
            hint(ui, "You were not away for longer than two minutes.");
            return;
        }
        hint(ui, "Click a line to see what happened, step by step.");
        ui.add_space(4.0);
        let several_days = !matches!(view.span, Span::Hour | Span::Day);
        let opened = |a: &Away| view.open == Some(a.from);
        let place = shown.aways.iter().rev().position(opened);
        let count = if view.all {
            300
        } else {
            FEW.max(place.map_or(0, |i| i + 1))
        };
        for a in shown.aways.iter().rev().take(count) {
            let open = view.open == Some(a.from);
            let resp = story_line(ui, a, open, several_days, zone);
            if open && std::mem::take(&mut view.jump) {
                resp.scroll_to_me(Some(egui::Align::Min));
            }
            if resp.clicked() {
                view.open = (!open).then_some(a.from);
            }
            if open {
                details(ui, s, view, a, shown, zone);
            }
        }
        if shown.aways.len() > count {
            ui.add_space(4.0);
            if small(ui, "Show more").clicked() {
                view.all = true;
            }
        }
    });
}

fn story_line(
    ui: &mut egui::Ui,
    a: &Away,
    open: bool,
    several_days: bool,
    zone: i64,
) -> egui::Response {
    let t = pal(ui);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let p = ui.painter_at(rect);
    if open || resp.hovered() || resp.has_focus() {
        p.rect_filled(rect, 8.0, t.raised);
    }
    let y = rect.center().y;
    let dot = pos2(rect.left() + 14.0, y);
    if a.slept() > 0 {
        p.circle(dot, 4.5, t.raised, Stroke::new(1.5, t.soft));
    } else {
        let worked = a.parts.iter().any(|p| p.kind == What::Work);
        let kind = if worked { What::Work } else { What::Wait };
        p.circle_filled(dot, 4.5, color(&t, kind));
    }
    let mut when = format!("{} to {}", time(a.from, zone), time(a.to, zone));
    let mut left = 28.0;
    let mut room = 104.0;
    if a.still {
        when = format!("since {}", time(a.from, zone));
    }
    if several_days {
        when = format!("{}, {}", day_text(local_day(a.from, zone)), when);
        room += 50.0;
    }
    p.text(
        pos2(rect.left() + left, y),
        Align2::LEFT_CENTER,
        when,
        FontId::proportional(12.5),
        t.mute,
    );
    left += room;
    let mut job =
        egui::text::LayoutJob::simple_singleline(a.headline(), FontId::new(13.5, bold()), t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width((width - left - 100.0).max(60.0));
    let text = p.layout_job(job);
    p.galley(
        pos2(rect.left() + left, y - text.size().y / 2.0),
        text,
        t.text,
    );
    p.text(
        pos2(rect.right() - 12.0, y),
        Align2::RIGHT_CENTER,
        long(a.to - a.from),
        FontId::proportional(12.5),
        t.soft,
    );
    let words = a.headline();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, words.clone()));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn details(
    ui: &mut egui::Ui,
    s: &mut SharedState,
    view: &mut View,
    a: &Away,
    shown: &Shown,
    zone: i64,
) {
    let t = pal(ui);
    app_subcard_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let steps = a.steps();
        for (i, step) in steps.iter().enumerate() {
            let row = ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                cell(ui, 40.0, time(step.at, zone), t.mute);
                let (dot, _) = ui.allocate_exact_size(vec2(14.0, 20.0), Sense::hover());
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(heavy(step.title.as_str(), 13.5).color(t.text));
                    if !step.about.is_empty() {
                        hint(ui, step.about.as_str());
                    }
                });
                dot.center()
            });
            let dot = row.inner;
            if i + 1 < steps.len() {
                ui.painter().vline(
                    dot.x,
                    dot.y + 7.0..=row.response.rect.bottom() + 12.0,
                    Stroke::new(1.0, t.line),
                );
            }
            match step.kind {
                Some(What::Sleep) => {
                    ui.painter()
                        .circle(dot, 5.0, t.raised, Stroke::new(1.5, t.soft))
                }
                Some(kind) => ui.painter().circle_filled(dot, 5.0, color(&t, kind)),
                None => ui.painter().circle_filled(dot, 3.5, t.mute),
            };
            ui.add_space(4.0);
        }
        for sleep in a.parts.iter().filter(|p| p.kind == What::Sleep).take(3) {
            before_sleep(ui, sleep, shown, zone);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if view.span != Span::Hour && small(ui, "Zoom in").clicked() {
                view.span = Span::Hour;
                view.at = a
                    .parts
                    .iter()
                    .find(|p| p.kind == What::Sleep)
                    .map_or(a.from, |p| p.from);
                view.all = false;
            }
            if small(ui, "Change when it sleeps").clicked() {
                s.page = Page::Timing;
            }
            if small(ui, "Change what keeps it awake").clicked() {
                s.page = Page::Rules;
            }
        });
    });
    ui.add_space(6.0);
}

/// What was measured in the moment of a sleep and in the half hour before.
fn before_sleep(ui: &mut egui::Ui, sleep: &Part, shown: &Shown, zone: i64) {
    let Some(m) = &sleep.moment else { return };
    let t = pal(ui);
    line(ui);
    ui.label(
        heavy(
            format!("Just before it slept at {}", time(sleep.from, zone)),
            13.0,
        )
        .color(t.text),
    );
    let rate = |kbps: f32| {
        if kbps >= 1000.0 {
            format!("{:.1} MB/s", kbps / 1024.0)
        } else {
            format!("{:.0} KB/s", kbps)
        }
    };
    hint(
        ui,
        format!(
            "Processor {:.0}%, disk {}, network {}.",
            m.cpu,
            rate(m.disk_kbps),
            rate(m.net_kbps)
        ),
    );
    if m.before.len() > 1 {
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width().min(560.0), 58.0), Sense::hover());
        let plot = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - 16.0));
        let slot = plot.width() / m.before.len() as f32;
        let most = m.before.iter().copied().max().unwrap_or(0).max(10) as f32;
        for (i, cpu) in m.before.iter().enumerate() {
            let left = plot.left() + slot * i as f32;
            let tall = plot.height() * *cpu as f32 / most;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(left, plot.bottom() - tall.max(1.0)),
                    pos2(left + (slot - 2.0).max(1.0), plot.bottom()),
                ),
                1.0,
                t.mark,
            );
        }
        ui.painter().text(
            pos2(plot.left(), plot.bottom() + 3.0),
            Align2::LEFT_TOP,
            format!("Processor, the {} minutes before", m.before.len()),
            FontId::proportional(10.5),
            t.mute,
        );
        let i = resp
            .hover_pos()
            .map(|p| ((p.x - plot.left()) / slot).max(0.0) as usize);
        if let Some((i, cpu)) = i.and_then(|i| Some((i, m.before.get(i)?))) {
            resp.on_hover_text_at_pointer(format!(
                "{} minutes before: {}%",
                m.before.len() - i,
                cpu
            ));
        }
    }
    let mut ran: Vec<(String, f64)> = Vec::new();
    let since = sleep.from.saturating_sub(1800);
    for p in shown
        .parts
        .iter()
        .filter(|p| p.to > since && p.from < sleep.from)
    {
        let secs = p.to.min(sleep.from) - p.from.max(since);
        for r in &p.programs {
            let value = r.1 as f64 * secs as f64 / 1800.0;
            let name = friendly(&r.0);
            match ran.iter_mut().find(|q| q.0 == name) {
                Some(q) => q.1 += value,
                None => ran.push((name, value)),
            }
        }
    }
    ran.sort_by(|a, b| b.1.total_cmp(&a.1));
    ran.truncate(5);
    if !ran.is_empty() {
        ui.add_space(4.0);
        hint(ui, "The busiest programs of the half hour before:");
        let rows: Vec<(String, f64, String)> = ran
            .into_iter()
            .map(|(name, v)| (name, v, format!("{:.1}%", v)))
            .collect();
        bars(ui, &rows);
    }
}

fn storage(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    card(ui, |ui| {
        s.config_dirty |= toggle_setting(
            ui,
            "Keep a history",
            "Stored only on this PC. Names and times, nothing you type or see.",
            &mut s.config.block_history_enabled,
        );
        setting(ui, "Delete entries after", "", |ui| {
            s.config_dirty |= ui
                .add(
                    egui::DragValue::new(&mut s.config.timeline_days)
                        .range(7..=400)
                        .suffix(" days"),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            if local.confirmed(
                ui,
                "history",
                "Clear the history",
                "Yes, delete all entries",
            ) {
                s.clear_block_history();
                local.history = View::default();
                s.set_toast("The history is empty.");
            }
            if button(ui, "Open folder", Kind::Normal).clicked() {
                if let Some(dir) = get_block_history_path().parent() {
                    super::open_folder(dir);
                }
            }
        });
    });
}

pub fn cell(ui: &mut egui::Ui, width: f32, text: String, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 20.0), egui::Sense::hover());
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(12.5),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    // Thursday, 31 December 2026, 17:22 in India
    const NOW: u64 = 1_798_717_976;
    const ZONE: i64 = 19_800;

    #[test]
    fn times_begin_where_they_should() {
        let r = |span, at| range(span, at, NOW, ZONE);
        let (from, to, title) = r(Span::Hour, NOW);
        assert_eq!(title, "Today, 17:00 to 18:00");
        assert_eq!((time(from, ZONE), to - from), ("17:00".to_string(), HOUR));
        let (from, to, title) = r(Span::Day, NOW - DAY);
        assert_eq!(title, "Yesterday");
        assert_eq!((time(from, ZONE), to - from), ("00:00".to_string(), DAY));
        let (from, to, title) = r(Span::Week, NOW);
        assert_eq!(title, "25 Dec to 31 Dec");
        assert_eq!(to - from, 7 * DAY);
        let (from, to, title) = r(Span::Month, NOW);
        assert_eq!(title, "Dec 2026");
        assert_eq!(to - from, 31 * DAY);
        // One step back is the month before
        assert_eq!(r(Span::Month, from - 1).2, "Nov 2026");
        let (from, to, title) = r(Span::Year, NOW);
        assert_eq!(title, "2026");
        assert_eq!(to - from, 365 * DAY);
        assert_eq!(r(Span::Year, to).2, "2027");
        assert_eq!(r(Span::Day, NOW - 3 * DAY).2, "Mon 28 Dec 2026");
    }

    #[test]
    fn a_place_on_the_line_is_a_time() {
        let scale = Scale {
            plot: Rect::from_min_max(pos2(100.0, 0.0), pos2(300.0, 10.0)),
            from: 1000,
            to: 2000,
        };
        assert_eq!(scale.x(1500), 200.0);
        assert_eq!(scale.at(200.0), 1500);
        assert_eq!(scale.at(0.0), 1000);
        assert!(scale.bar(1500, 1500).width() > 1.0);
    }
}
