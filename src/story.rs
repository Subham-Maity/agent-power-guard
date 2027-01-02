//! The story of the PC: when someone was there, what kept it awake, when the screen went off,
//! when it slept, and why. Stored only on this PC.
//!
//! A stretch of time in which the same thing happened is one line in `timeline.jsonl`. After a
//! month the details go and short stretches are put together, so that a year stays small.

use crate::usage::Sample;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

const DAY: u64 = 86_400;
const QUARTER: u64 = 900;
/// The wall clock jumped this far: the PC was asleep.
const GAP_SECS: u64 = 10;
/// Without a request from anyone, a short jump is more likely a busy PC.
const UNASKED_GAP_SECS: u64 = 30;
/// Something shorter does not get a stretch of its own.
const SHORT_SECS: u64 = 15;
/// Reading a page without touching anything is not "away".
const AWAY_SECS: u64 = 120;
const DETAILS_DAYS: u64 = 31;
const SAVE_EVERY_SECS: u64 = 300;
const MINUTES: usize = 30;

pub const QUIET: &str = "Nobody was there and nothing was running";
pub const SWITCHED_OFF: &str = "Power Guard was switched off";

/// A length of time in words.
pub fn long(secs: u64) -> String {
    match secs {
        0..60 => format!("{} s", secs),
        60..3600 => format!("{} min", secs / 60),
        3600..360_000 => format!("{} h {} min", secs / 3600, secs % 3600 / 60),
        _ => format!("{} h", secs / 3600),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Someone used the PC
    #[default]
    Here,
    /// Nobody there, something kept it awake
    Work,
    /// Nobody there and nothing running
    Wait,
    Sleep,
    /// The screen was off. Lies beside the others.
    Dark,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Here => "You were here",
            Kind::Work => "Awake for a job",
            Kind::Wait => "Awake for nothing",
            Kind::Sleep => "Asleep",
            Kind::Dark => "Screen off",
        }
    }
}

/// A program in a stretch: name, percent of the processor on average, MB read and written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ran(pub String, pub f32, pub f32);

/// The moment of a sleep.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Moment {
    /// Seconds since the last touch, and how many were needed
    pub idle: u64,
    pub limit: u64,
    pub cpu: f32,
    pub disk_kbps: f32,
    pub net_kbps: f32,
    /// Percent of the processor in each of the minutes before
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<u8>,
    /// What woke it up again
    pub woke: String,
    /// Why this time applied, if it was not the one of the profile
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rule: String,
    /// Percent of the battery while it was in use, 0 if unknown
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery: Option<u8>,
}

impl Moment {
    /// "Not touched for 3 min, set to 3 min (shorter on battery). On battery, 64%."
    fn about(&self) -> String {
        let mut text = String::new();
        if self.limit > 0 && self.idle > 0 {
            text = format!(
                "Not touched for {}, set to {}",
                long(self.idle),
                long(self.limit)
            );
            if !self.rule.is_empty() {
                text += &format!(" ({})", self.rule);
            }
            text += ".";
        }
        match self.battery {
            Some(0) => text += " The battery was in use.",
            Some(percent) => text += &format!(" The battery was in use, {}% left.", percent),
            None => {}
        }
        text.trim().to_string()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    #[serde(rename = "k")]
    pub kind: Kind,
    #[serde(rename = "a")]
    pub from: u64,
    #[serde(rename = "b")]
    pub to: u64,
    /// The reasons and how many seconds each of them was there
    #[serde(rename = "w", skip_serializing_if = "Vec::is_empty")]
    pub why: Vec<(String, u64)>,
    #[serde(rename = "p", skip_serializing_if = "Vec::is_empty")]
    pub programs: Vec<Ran>,
    #[serde(rename = "s", skip_serializing_if = "Option::is_none")]
    pub moment: Option<Box<Moment>>,
}

impl Part {
    pub fn secs(&self) -> u64 {
        self.to.saturating_sub(self.from)
    }

    pub fn reason(&self) -> &str {
        self.why
            .iter()
            .max_by_key(|w| w.1)
            .map_or("", |w| w.0.as_str())
    }

    fn add_why(&mut self, text: &str, secs: u64) {
        if let Some(w) = self.why.iter_mut().find(|w| w.0 == text) {
            w.1 += secs;
        } else if self.why.len() < 8 {
            self.why.push((text.to_string(), secs));
        }
    }

    /// Takes over a stretch that follows directly.
    fn join(&mut self, next: &Part) {
        let (a, b) = (self.secs().max(1) as f32, next.secs().max(1) as f32);
        for (text, secs) in &next.why {
            self.add_why(text, *secs);
        }
        for r in &mut self.programs {
            r.1 = r.1 * a / (a + b);
        }
        for r in &next.programs {
            let share = r.1 * b / (a + b);
            match self.programs.iter_mut().find(|p| p.0 == r.0) {
                Some(p) => {
                    p.1 += share;
                    p.2 += r.2;
                }
                None => self.programs.push(Ran(r.0.clone(), share, r.2)),
            }
        }
        self.programs.sort_by(|x, y| y.1.total_cmp(&x.1));
        self.programs.truncate(8);
        self.to = next.to;
    }
}

// ------------------------------------------------- who asked for a sleep or a dark screen

static ASKED_SLEEP: Mutex<Option<(u64, String)>> = Mutex::new(None);
static ASKED_DARK: Mutex<Option<(u64, String)>> = Mutex::new(None);

pub fn will_sleep(why: &str) {
    if let Ok(mut a) = ASKED_SLEEP.lock() {
        *a = Some((crate::now_epoch(), why.to_string()));
    }
}

/// The system refused.
pub fn did_not_sleep() {
    if let Ok(mut a) = ASKED_SLEEP.lock() {
        *a = None;
    }
}

pub fn will_go_dark(why: &str) {
    if let Ok(mut a) = ASKED_DARK.lock() {
        *a = Some((crate::now_epoch(), why.to_string()));
    }
}

fn take(asked: &Mutex<Option<(u64, String)>>, now: u64) -> Option<String> {
    let (at, why) = asked.lock().ok()?.take()?;
    (now.abs_diff(at) <= 60).then_some(why)
}

// ----------------------------------------------------------------------------- recording

/// One step of the watchdog.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tick<'a> {
    pub now: u64,
    pub zone: i64,
    pub here: bool,
    pub idle: u64,
    /// Seconds of waiting before sleep
    pub limit: u64,
    pub reasons: &'a [String],
    pub screen_off: bool,
    pub cpu: f32,
    pub disk_kbps: f32,
    pub net_kbps: f32,
    pub woke: Option<&'a str>,
    pub rule: &'static str,
    pub battery: Option<u8>,
    /// Seconds until the app turns the screen off, if it does
    pub dark_after: Option<u64>,
}

pub struct Log {
    folder: Option<PathBuf>,
    parts: Vec<Part>,
    /// The latest stretches. They can still change and are not written down yet.
    open: Vec<Part>,
    dark: Option<Part>,
    ran: HashMap<String, (f64, f64)>,
    minutes: VecDeque<u8>,
    minute: (f64, u32),
    last: u64,
    seen: Moment,
    saved_at: u64,
    tidied_on: u64,
}

impl Log {
    /// `None` keeps everything in memory.
    pub fn open(folder: Option<PathBuf>) -> Self {
        let read = |name: &str| {
            folder
                .as_ref()
                .and_then(|f| std::fs::read_to_string(f.join(name)).ok())
                .unwrap_or_default()
        };
        let mut parts: Vec<Part> = read("timeline.jsonl")
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        parts.sort_by_key(|p| p.from);
        // What was still going on when the app ended
        let rest: Vec<Part> = serde_json::from_str(&read("timeline_now.json")).unwrap_or_default();
        let mut log = Log {
            folder,
            parts,
            open: Vec::new(),
            dark: None,
            ran: HashMap::new(),
            minutes: VecDeque::new(),
            minute: (0.0, 0),
            last: 0,
            seen: Moment::default(),
            saved_at: 0,
            tidied_on: 0,
        };
        for p in rest {
            let known = |q: &Part| q.kind == p.kind && q.from == p.from;
            if !log.parts.iter().rev().take(50).any(known) {
                log.keep(p);
            }
        }
        if let Some(f) = &log.folder {
            let _ = std::fs::remove_file(f.join("timeline_now.json"));
        }
        log.parts.sort_by_key(|p| p.from);
        log
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.open.is_empty()
    }

    /// What older versions wrote down. Only used once, for the first start with a timeline.
    pub fn bring_in(&mut self, mut old: Vec<Part>) {
        old.retain(|p| p.to > p.from);
        old.sort_by_key(|p| p.from);
        let mut until = 0;
        for mut p in old {
            if p.kind != Kind::Dark {
                p.from = p.from.max(until);
                if p.to <= p.from {
                    continue;
                }
                until = p.to;
            }
            self.parts.push(p);
        }
        self.rewrite();
    }

    pub fn record(&mut self, t: &Tick, programs: Option<&HashMap<String, Sample>>) {
        let step = t.now.saturating_sub(self.last);
        if self.last == 0 || t.now < self.last {
            self.last = t.now;
            self.saved_at = t.now;
        } else if step > GAP_SECS {
            self.after_a_gap(t, step);
        }
        let secs = t.now.saturating_sub(self.last).min(GAP_SECS);

        if self.tidied_on != self.day(t.now, t.zone) {
            self.tidied_on = self.day(t.now, t.zone);
            if self.tidy(t.now) {
                self.rewrite();
            }
        }

        let kind = match (t.here, t.reasons.is_empty()) {
            (true, _) => Kind::Here,
            (false, false) => Kind::Work,
            (false, true) => Kind::Wait,
        };
        self.go_on(t, kind);
        self.screen(t);

        if let Some(p) = self.open.last_mut() {
            p.to = t.now;
            if kind == Kind::Work && p.kind == Kind::Work {
                for r in t.reasons {
                    p.add_why(r, secs);
                }
            }
        }
        for (name, s) in programs.into_iter().flatten() {
            if s.cpu > 0.05 || s.data_mb > 0.0 {
                if !self.ran.contains_key(name) {
                    self.ran.insert(name.clone(), (0.0, 0.0));
                }
                if let Some(sum) = self.ran.get_mut(name) {
                    sum.0 += s.cpu as f64 * secs as f64;
                    sum.1 += s.data_mb as f64;
                }
            }
        }
        self.minute.0 += t.cpu as f64;
        self.minute.1 += 1;
        if self.minute.1 >= 60 {
            let average = self.minute.0 / self.minute.1 as f64;
            self.minutes.push_back(average.clamp(0.0, 100.0) as u8);
            while self.minutes.len() > MINUTES {
                self.minutes.pop_front();
            }
            self.minute = (0.0, 0);
        }
        self.seen = Moment {
            idle: t.idle,
            limit: t.limit,
            cpu: t.cpu,
            disk_kbps: t.disk_kbps,
            net_kbps: t.net_kbps,
            rule: t.rule.to_string(),
            battery: t.battery,
            ..Default::default()
        };
        self.last = t.now;
        if t.now >= self.saved_at + SAVE_EVERY_SECS {
            self.save();
            self.saved_at = t.now;
        }
    }

    fn after_a_gap(&mut self, t: &Tick, step: u64) {
        let asked = take(&ASKED_SLEEP, self.last);
        if asked.is_none() && step < UNASKED_GAP_SECS {
            return;
        }
        self.finish_programs();
        self.settle(0);
        self.end_dark(self.last);
        let mut moment = std::mem::take(&mut self.seen);
        moment.before = self.minutes.drain(..).collect();
        moment.woke = t.woke.unwrap_or_default().to_string();
        self.minute = (0.0, 0);
        self.keep(Part {
            kind: Kind::Sleep,
            from: self.last,
            to: t.now,
            why: vec![(
                asked
                    .unwrap_or_else(|| "The system or another program put it to sleep".to_string()),
                0,
            )],
            moment: Some(Box::new(moment)),
            ..Default::default()
        });
        // The time asleep does not count for what comes now
        self.last = t.now;
    }

    /// Goes on with the current stretch or begins a new one.
    fn go_on(&mut self, t: &Tick, kind: Kind) {
        let fresh = |kind: Kind, from: u64| Part {
            kind,
            from,
            to: t.now,
            ..Default::default()
        };
        let Some(current) = self.open.last() else {
            self.open.push(fresh(kind, t.now));
            return;
        };
        let same = current.kind == kind
            && (kind != Kind::Work
                || current.why.is_empty()
                || t.reasons
                    .iter()
                    .any(|r| current.why.iter().any(|w| w.0 == *r)));
        if same {
            let quarter = |at: u64| at / QUARTER;
            if quarter(current.from) != quarter(t.now) && current.secs() >= QUARTER / 3 {
                self.finish_programs();
                self.settle(1);
                self.open.push(fresh(kind, t.now));
            }
            return;
        }

        if kind == Kind::Here {
            let away = |p: &&Part| p.kind != Kind::Here;
            let since = self.open.iter().rev().take_while(away).last();
            let since = since.map_or(t.now, |p| p.from);
            let i = self.open.iter().rposition(|p| p.kind == Kind::Here);
            if let (true, true, Some(i)) = (t.now - since < AWAY_SECS, self.dark.is_none(), i) {
                // Just reading
                self.open.truncate(i + 1);
                return;
            }
            self.finish_programs();
            self.settle(0);
            self.open.push(fresh(kind, t.now));
            return;
        }
        if current.kind == Kind::Here {
            // The person left at the last touch, not when it was noticed
            let left = t.now.saturating_sub(t.idle).clamp(current.from, t.now);
            self.finish_programs();
            if let Some(p) = self.open.last_mut() {
                p.to = left;
            }
            self.settle(1);
            self.open.push(fresh(kind, left));
            return;
        }
        if current.secs() < SHORT_SECS {
            let n = self.open.len();
            if n >= 2 && self.open[n - 2].kind == kind {
                let short = self.open.pop().unwrap_or_default();
                self.open[n - 2].join(&short);
            } else if let Some(p) = self.open.last_mut() {
                p.kind = kind;
                if kind == Kind::Wait {
                    p.why.clear();
                }
            }
            return;
        }
        self.finish_programs();
        self.settle(3);
        self.open.push(fresh(kind, t.now));
    }

    /// Gives the programs of the last minutes to the current stretch.
    fn finish_programs(&mut self) {
        let ran = std::mem::take(&mut self.ran);
        let Some(p) = self.open.last_mut() else {
            return;
        };
        let secs = p.secs().max(1) as f64;
        let mut list: Vec<Ran> = ran
            .into_iter()
            .map(|(name, (cpu, mb))| Ran(name, (cpu / secs) as f32, mb as f32))
            .filter(|r| r.1 >= 0.3 || r.2 >= 20.0)
            .collect();
        list.sort_by(|a, b| (b.1 + b.2 / 1000.0).total_cmp(&(a.1 + a.2 / 1000.0)));
        list.truncate(6);
        for r in &mut list {
            r.1 = (r.1.min(100.0) * 10.0).round() / 10.0;
            r.2 = r.2.round();
        }
        for r in list {
            match p.programs.iter_mut().find(|q| q.0 == r.0) {
                Some(q) => {
                    q.1 = q.1.max(r.1);
                    q.2 += r.2;
                }
                None => p.programs.push(r),
            }
        }
        p.programs.truncate(8);
    }

    /// Writes all but the newest `rest` stretches down.
    fn settle(&mut self, rest: usize) {
        let count = self.open.len().saturating_sub(rest);
        for p in self.open.drain(..count).collect::<Vec<_>>() {
            self.keep(p);
        }
    }

    fn screen(&mut self, t: &Tick) {
        match (t.screen_off, self.dark.is_some()) {
            (true, false) => {
                let why = take(&ASKED_DARK, t.now).unwrap_or_else(|| {
                    if t.dark_after.is_some_and(|s| t.idle + 5 >= s) {
                        format!("Nobody touched the PC for {}", long(t.idle))
                    } else if t.idle >= 30 {
                        format!(
                            "The system turned it off by its own settings, {} after the last touch",
                            long(t.idle)
                        )
                    } else {
                        "Switched off by the system or by someone".to_string()
                    }
                });
                self.dark = Some(Part {
                    kind: Kind::Dark,
                    from: t.now,
                    to: t.now,
                    why: vec![(why, 0)],
                    ..Default::default()
                });
            }
            (false, true) => self.end_dark(t.now),
            _ => {}
        }
        if let Some(d) = &mut self.dark {
            d.to = t.now;
        }
    }

    fn end_dark(&mut self, at: u64) {
        if let Some(mut d) = self.dark.take() {
            d.to = at.max(d.from);
            if d.secs() >= 5 {
                self.keep(d);
            }
        }
    }

    fn keep(&mut self, p: Part) {
        if p.secs() == 0 {
            return;
        }
        if let (Some(folder), Ok(line)) = (&self.folder, serde_json::to_string(&p)) {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(folder.join("timeline.jsonl"))
            {
                let _ = writeln!(f, "{}", line);
            }
        }
        self.parts.push(p);
    }

    /// What is still going on, so that a restart does not lose it.
    pub fn save(&self) {
        let Some(folder) = &self.folder else { return };
        let now: Vec<&Part> = self.open.iter().chain(&self.dark).collect();
        if now.is_empty() {
            return;
        }
        if let Ok(text) = serde_json::to_string(&now) {
            let _ = std::fs::write(folder.join("timeline_now.json"), text);
        }
    }

    fn rewrite(&self) {
        let Some(folder) = &self.folder else { return };
        let mut text = String::new();
        for p in &self.parts {
            if let Ok(line) = serde_json::to_string(p) {
                text.push_str(&line);
                text.push('\n');
            }
        }
        let new = folder.join("timeline.jsonl.new");
        if std::fs::write(&new, text).is_ok() {
            let _ = std::fs::rename(&new, folder.join("timeline.jsonl"));
        }
    }

    fn day(&self, epoch: u64, zone: i64) -> u64 {
        epoch.saturating_add_signed(zone) / DAY
    }

    /// Takes the details off old entries and joins short ones.
    fn tidy(&mut self, now: u64) -> bool {
        let old = now.saturating_sub(DETAILS_DAYS * DAY);
        if !self
            .parts
            .iter()
            .any(|p| p.to < old && (!p.programs.is_empty() || p.has_minutes()))
        {
            return false;
        }
        let mut out: Vec<Part> = Vec::with_capacity(self.parts.len());
        for mut p in std::mem::take(&mut self.parts) {
            if p.to < old {
                p.programs = Vec::new();
                if let Some(m) = &mut p.moment {
                    m.before = Vec::new();
                }
                let before = out.iter_mut().rev().find(|q| q.kind != Kind::Dark);
                if let (Some(q), true) = (before, !matches!(p.kind, Kind::Dark | Kind::Sleep)) {
                    let close = p.from.saturating_sub(q.to) <= 5 && q.to < old;
                    let alike = q.kind == p.kind && q.reason() == p.reason();
                    let tiny = p.secs() < 60 && q.kind != Kind::Sleep;
                    if close && (alike || tiny) {
                        q.join(&p);
                        continue;
                    }
                }
            }
            out.push(p);
        }
        self.parts = out;
        true
    }

    /// Forgets everything that ended before this moment.
    pub fn forget_before(&mut self, epoch: u64) {
        let count = self.parts.len();
        self.parts.retain(|p| p.to >= epoch);
        if self.parts.len() != count {
            self.rewrite();
        }
    }

    pub fn clear(&mut self) {
        self.parts.clear();
        self.open.clear();
        self.dark = None;
        if let Some(folder) = &self.folder {
            let _ = std::fs::remove_file(folder.join("timeline.jsonl"));
            let _ = std::fs::remove_file(folder.join("timeline_now.json"));
        }
    }

    /// Everything between two moments, cut off at the edges.
    pub fn between(&self, from: u64, to: u64) -> Vec<Part> {
        let mut list: Vec<Part> = self
            .parts
            .iter()
            .chain(&self.open)
            .chain(&self.dark)
            .filter(|p| p.to > from && p.from < to)
            .cloned()
            .collect();
        for p in &mut list {
            p.from = p.from.max(from);
            p.to = p.to.min(to);
        }
        list.sort_by_key(|p| (p.from, p.kind == Kind::Dark));
        list
    }

    pub fn first(&self) -> Option<u64> {
        self.parts.iter().chain(&self.open).map(|p| p.from).min()
    }
}

impl Part {
    fn has_minutes(&self) -> bool {
        self.moment.as_ref().is_some_and(|m| !m.before.is_empty())
    }
}

// ----------------------------------------------------------------------------- telling it

/// From leaving the PC until coming back.
#[derive(Debug, Clone, Default)]
pub struct Away {
    pub from: u64,
    pub to: u64,
    /// Neighbours of the same kind and reason are one part here.
    pub parts: Vec<Part>,
    pub dark: Vec<Part>,
    pub came_back: bool,
    /// It has not ended yet
    pub still: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub at: u64,
    /// `None` for something that only is a moment
    pub kind: Option<Kind>,
    pub title: String,
    pub about: String,
}

pub fn aways(parts: &[Part], now: u64) -> Vec<Away> {
    let mut list: Vec<Away> = Vec::new();
    let mut current: Option<Away> = None;
    let mut done = |a: Option<Away>, came_back: bool| {
        if let Some(mut a) = a {
            a.came_back = came_back;
            list.push(a);
        }
    };
    for p in parts.iter().filter(|p| p.kind != Kind::Dark) {
        if p.kind == Kind::Here {
            let close = current
                .as_ref()
                .is_some_and(|a| p.from.saturating_sub(a.to) < AWAY_SECS);
            done(current.take(), close);
            continue;
        }
        if current
            .as_ref()
            .is_some_and(|a| p.from.saturating_sub(a.to) >= AWAY_SECS)
        {
            done(current.take(), false);
        }
        let a = current.get_or_insert_with(|| Away {
            from: p.from,
            ..Default::default()
        });
        a.to = p.to;
        match a.parts.last_mut() {
            Some(q) if q.kind == p.kind && p.kind != Kind::Sleep && q.reason() == p.reason() => {
                q.join(p)
            }
            _ => a.parts.push(p.clone()),
        }
    }
    done(current.take(), false);
    for a in &mut list {
        a.dark = parts
            .iter()
            .filter(|p| p.kind == Kind::Dark && p.to > a.from && p.from < a.to)
            .cloned()
            .collect();
        a.still = !a.came_back && a.to + 20 >= now;
    }
    list.retain(|a| a.to - a.from >= AWAY_SECS || !a.dark.is_empty() || a.slept() > 0);
    list
}

impl Away {
    fn sum(&self, kind: Kind) -> u64 {
        self.parts
            .iter()
            .filter(|p| p.kind == kind)
            .map(Part::secs)
            .sum()
    }

    pub fn slept(&self) -> u64 {
        self.sum(Kind::Sleep)
    }

    /// The answer in one sentence.
    pub fn headline(&self) -> String {
        if let Some(sleep) = self.parts.iter().find(|p| p.kind == Kind::Sleep) {
            let times = self.parts.iter().filter(|p| p.kind == Kind::Sleep).count();
            let more = if times > 1 {
                format!(" ({} times)", times)
            } else {
                String::new()
            };
            let time = format!("{}{}", long(self.slept()), more);
            // The longest job before the first sleep says more than "nothing was running"
            let job = self
                .parts
                .iter()
                .take_while(|p| p.kind != Kind::Sleep)
                .filter(|p| p.kind == Kind::Work && p.reason() != SWITCHED_OFF)
                .max_by_key(|p| p.secs());
            return match job {
                _ if sleep.reason() != QUIET => format!("Slept for {}. {}", time, sleep.reason()),
                Some(job) => format!(
                    "{} ({}), then slept for {}",
                    job.reason(),
                    long(job.secs()),
                    time
                ),
                None => format!("Nothing was running, slept for {}", time),
            };
        }
        let work = self
            .parts
            .iter()
            .filter(|p| p.kind == Kind::Work)
            .max_by_key(|p| p.secs());
        match work {
            Some(w) => format!("Stayed awake. {}", w.reason()),
            None if self.came_back => "You came back before it slept".to_string(),
            None if self.still => "Nobody is here and nothing is running".to_string(),
            None => "Nothing was running".to_string(),
        }
    }

    /// Everything that happened, in order.
    pub fn steps(&self) -> Vec<Step> {
        let mut steps = vec![Step {
            at: self.from,
            kind: None,
            title: "You left".to_string(),
            about: "The last touch of keyboard, mouse or controller.".to_string(),
        }];
        for (i, p) in self.parts.iter().enumerate() {
            let last = i + 1 == self.parts.len();
            let next = self.parts.get(i + 1);
            match p.kind {
                Kind::Work => {
                    let first = p.reason().to_string();
                    let effect = if first == SWITCHED_OFF {
                        "The system's own settings applied."
                    } else {
                        "That kept the PC awake."
                    };
                    let mut about = format!("For {}. {}", long(p.secs()), effect);
                    let others: Vec<String> = p
                        .why
                        .iter()
                        .filter(|w| w.0 != first)
                        .map(|w| format!("{} ({})", w.0, long(w.1)))
                        .collect();
                    if !others.is_empty() {
                        about += &format!(" Also: {}.", others.join(", "));
                    }
                    steps.push(Step {
                        at: p.from,
                        kind: Some(p.kind),
                        title: first,
                        about,
                    });
                }
                Kind::Wait => {
                    let ends = match next.map(|n| n.kind) {
                        Some(Kind::Sleep) => "Then the waiting time was over.",
                        Some(_) => "Then something started again.",
                        None if self.came_back => "Then you came back.",
                        None => "",
                    };
                    steps.push(Step {
                        at: p.from,
                        kind: Some(p.kind),
                        title: "Nothing was running".to_string(),
                        about: format!("The PC waited for {}. {}", long(p.secs()), ends)
                            .trim()
                            .to_string(),
                    });
                }
                Kind::Sleep => {
                    let mut about = format!("Why: {}.", p.reason());
                    if let Some(m) = &p.moment {
                        about = format!("{} {}", about, m.about()).trim().to_string();
                    }
                    steps.push(Step {
                        at: p.from,
                        kind: Some(p.kind),
                        title: "The PC went to sleep".to_string(),
                        about,
                    });
                    let woke = p.moment.as_ref().map_or("", |m| m.woke.as_str());
                    steps.push(Step {
                        at: p.to,
                        kind: None,
                        title: format!("The PC woke up after {}", long(p.secs())),
                        about: if woke.is_empty() {
                            String::new()
                        } else {
                            format!("Woken by: {}.", woke)
                        },
                    });
                }
                Kind::Here | Kind::Dark => {}
            }
            if last && self.came_back {
                steps.push(Step {
                    at: p.to,
                    kind: None,
                    title: "You came back".to_string(),
                    about: format!("Away for {}.", long(self.to - self.from)),
                });
            }
        }
        for d in &self.dark {
            steps.push(Step {
                at: d.from,
                kind: Some(Kind::Dark),
                title: "The screen went off".to_string(),
                about: format!("{}. Dark for {}.", d.reason(), long(d.secs())),
            });
        }
        steps.sort_by_key(|s| s.at);
        steps
    }
}

// ----------------------------------------------------------------------------- copying it

fn stamp(epoch: u64, zone: i64) -> String {
    let local = epoch.saturating_add_signed(zone);
    let (y, m, d) = crate::usage::date(local / DAY);
    let s = local % DAY;
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        y,
        m,
        d,
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
}

/// Everything about a stretch in words.
fn in_words(p: &Part) -> String {
    let mut text: Vec<String> = p.why.iter().map(|w| w.0.clone()).collect();
    if let Some(m) = &p.moment {
        text.push(m.about());
        if !m.woke.is_empty() {
            text.push(format!("Woken by: {}", m.woke));
        }
    }
    text.retain(|t| !t.is_empty());
    text.join("; ")
}

/// For a spreadsheet or a chat: one line per stretch.
pub fn to_table(parts: &[Part], zone: i64) -> String {
    let mut out = "From\tTo\tHow long\tWhat\tWhy\tBusiest programs\n".to_string();
    for p in parts {
        let programs: Vec<String> = p
            .programs
            .iter()
            .take(5)
            .map(|r| format!("{} {:.1}%", r.0, r.1))
            .collect();
        let cells = [
            stamp(p.from, zone),
            stamp(p.to, zone),
            long(p.secs()),
            p.kind.name().to_string(),
            in_words(p),
            programs.join(", "),
        ];
        out += &cells.map(|c| c.replace(['\t', '\n', '\r'], " ")).join("\t");
        out.push('\n');
    }
    out
}

pub fn to_json(parts: &[Part], zone: i64) -> String {
    let list: Vec<serde_json::Value> = parts
        .iter()
        .map(|p| {
            serde_json::json!({
                "from": stamp(p.from, zone),
                "to": stamp(p.to, zone),
                "seconds": p.secs(),
                "what": p.kind.name(),
                "why": p.why.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(),
                "programs": p.programs.iter().map(|r| serde_json::json!({
                    "name": r.0, "processor_percent": r.1, "mb_read_and_written": r.2,
                })).collect::<Vec<_>>(),
                "before_sleep": p.moment,
            })
        })
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_default()
}

/// Entries of older versions: why the PC stayed awake, and when it slept.
pub fn from_older_versions(
    blocks: &[crate::BlockRecord],
    energy: &[crate::EnergyRecord],
) -> Vec<Part> {
    let mut list: Vec<Part> = blocks
        .iter()
        .map(|b| Part {
            kind: Kind::Work,
            from: b.start_epoch_secs,
            to: b.end_epoch_secs,
            why: b
                .all_blockers
                .iter()
                .filter(|r| !r.starts_with("Wakeup:"))
                .map(|r| (r.clone(), b.duration_secs))
                .take(4)
                .collect(),
            ..Default::default()
        })
        .filter(|p| !p.why.is_empty())
        .collect();
    for e in energy {
        let (kind, why) = match e.event_type.as_str() {
            "sleep" => (Kind::Sleep, QUIET),
            "monitor_off" => (Kind::Dark, "Nobody touched the PC"),
            _ => continue,
        };
        list.push(Part {
            kind,
            from: e.timestamp.saturating_sub(e.duration_secs),
            to: e.timestamp,
            why: vec![(why.to_string(), 0)],
            ..Default::default()
        });
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_800_000_000 / QUARTER * QUARTER;

    struct Pc {
        log: Log,
        now: u64,
        idle: u64,
        off: bool,
    }

    impl Pc {
        fn new() -> Self {
            Pc {
                log: Log::open(None),
                now: START,
                idle: 0,
                off: false,
            }
        }

        fn run(&mut self, secs: u64, touched: bool, reasons: &[&str]) {
            let reasons: Vec<String> = reasons.iter().map(|r| r.to_string()).collect();
            let programs = HashMap::from([(
                "ffmpeg".to_string(),
                Sample {
                    cpu: 40.0,
                    mem_mb: 100.0,
                    data_mb: 1.0,
                },
            )]);
            for _ in 0..secs {
                self.now += 1;
                self.idle = if touched { 0 } else { self.idle + 1 };
                let t = Tick {
                    now: self.now,
                    here: self.idle < 60,
                    idle: self.idle,
                    limit: 180,
                    reasons: &reasons,
                    screen_off: self.off,
                    cpu: 40.0,
                    ..Default::default()
                };
                self.log.record(&t, Some(&programs));
            }
        }

        fn kinds(&self) -> Vec<Kind> {
            let mut list: Vec<Kind> = self
                .log
                .between(0, u64::MAX)
                .iter()
                .filter(|p| p.kind != Kind::Dark)
                .map(|p| p.kind)
                .collect();
            list.dedup();
            list
        }
    }

    #[test]
    fn tells_why_the_pc_slept() {
        let mut pc = Pc::new();
        pc.run(300, true, &[]);
        let left = pc.now;
        pc.run(600, false, &["FFmpeg was working"]);
        pc.off = true;
        pc.run(200, false, &[]);
        let asleep = pc.now;
        pc.now += 3600; // the clock jumps
        pc.off = false;
        pc.run(200, true, &[]);
        assert_eq!(
            pc.kinds(),
            [Kind::Here, Kind::Work, Kind::Wait, Kind::Sleep, Kind::Here]
        );
        let parts = pc.log.between(0, u64::MAX);
        let sleep = parts.iter().find(|p| p.kind == Kind::Sleep).unwrap();
        assert_eq!(sleep.from, asleep);
        let m = sleep.moment.as_ref().unwrap();
        assert_eq!(m.idle, 800);
        assert!(m.before.len() >= 10 && m.before.iter().all(|c| *c == 40));

        let list = aways(&parts, pc.now);
        assert_eq!(list.len(), 1);
        let a = &list[0];
        assert!(a.from.abs_diff(left) <= 1, "{} {}", a.from, left);
        assert!(a.came_back);
        assert!(
            a.headline().starts_with("Slept for 1 h 0 min. The system"),
            "{}",
            a.headline()
        );
        // The app itself decided it: then the job before it is the news
        let mut own = a.clone();
        for p in own.parts.iter_mut().filter(|p| p.kind == Kind::Sleep) {
            p.why = vec![(QUIET.to_string(), 0)];
        }
        let words = own.headline();
        assert!(words.starts_with("FFmpeg was working ("), "{}", words);
        assert!(words.ends_with("then slept for 1 h 0 min"), "{}", words);
        let titles: Vec<String> = a.steps().into_iter().map(|s| s.title).collect();
        assert_eq!(titles[0], "You left");
        assert_eq!(titles[1], "FFmpeg was working");
        assert!(titles.contains(&"The screen went off".to_string()));
        assert!(titles.contains(&"The PC went to sleep".to_string()));
        assert_eq!(titles.last().unwrap(), "You came back");
        // What ran is known as well
        let work = parts.iter().find(|p| p.kind == Kind::Work).unwrap();
        assert_eq!(work.programs[0].0, "ffmpeg");
        assert!((work.programs[0].1 - 40.0).abs() < 8.0, "{:?}", work);
    }

    #[test]
    fn copies_what_is_shown() {
        let part = Part {
            kind: Kind::Sleep,
            from: 1_798_868_207,
            to: 1_798_868_492,
            why: vec![(QUIET.to_string(), 0)],
            moment: Some(Box::new(Moment {
                idle: 118,
                limit: 60,
                woke: "keyboard".to_string(),
                rule: "shorter on battery".to_string(),
                battery: Some(64),
                ..Default::default()
            })),
            ..Default::default()
        };
        let table = to_table(std::slice::from_ref(&part), 19_800);
        let line = table.lines().nth(1).unwrap();
        assert!(line.starts_with("2027-01-02 11:06:47\t"), "{}", line);
        assert_eq!(line.split('\t').count(), 6);
        for words in [
            "Asleep",
            "set to 1 min (shorter on battery)",
            "64% left",
            "keyboard",
        ] {
            assert!(line.contains(words), "{}: {}", words, line);
        }
        let json: serde_json::Value = serde_json::from_str(&to_json(&[part], 19_800)).unwrap();
        assert_eq!(json[0]["seconds"], 285);
        assert_eq!(json[0]["before_sleep"]["battery"], 64);
    }

    #[test]
    fn reading_is_not_leaving() {
        let mut pc = Pc::new();
        for _ in 0..5 {
            pc.run(60, true, &[]);
            pc.run(100, false, &[]);
        }
        pc.run(5, true, &[]);
        assert_eq!(pc.kinds(), [Kind::Here]);
        assert!(aways(&pc.log.between(0, u64::MAX), pc.now).is_empty());
    }

    #[test]
    fn short_pauses_do_not_cut_a_job() {
        let mut pc = Pc::new();
        pc.run(100, true, &[]);
        for _ in 0..10 {
            pc.run(50, false, &["Claude Code was working"]);
            pc.run(5, false, &[]);
        }
        pc.run(100, false, &[]);
        assert_eq!(pc.kinds(), [Kind::Here, Kind::Work, Kind::Wait]);
    }

    #[test]
    fn reasons_keep_their_own_time() {
        let mut pc = Pc::new();
        pc.run(100, true, &[]);
        pc.run(400, false, &["A was working", "B was playing"]);
        pc.run(300, false, &["A was working"]);
        let list = aways(&pc.log.between(0, u64::MAX), pc.now);
        assert_eq!(list[0].parts.len(), 1);
        let part = &list[0].parts[0];
        assert_eq!(part.reason(), "A was working");
        let b = part.why.iter().find(|w| w.0.starts_with('B')).unwrap().1;
        assert!((330..=400).contains(&b), "{}", b);
        assert!(list[0].headline().contains("Stayed awake"));
    }

    #[test]
    fn a_busy_second_is_not_a_sleep() {
        let mut pc = Pc::new();
        pc.run(100, true, &[]);
        pc.now += 15;
        pc.run(100, true, &[]);
        assert_eq!(pc.kinds(), [Kind::Here]);
    }

    #[test]
    fn a_restart_loses_nothing_and_a_year_stays_small() {
        let folder = std::env::temp_dir().join(format!("apg-story-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut pc = Pc::new();
        pc.log = Log::open(Some(folder.clone()));
        pc.run(4000, true, &[]);
        pc.run(1000, false, &["FFmpeg was working"]);
        pc.log.save();
        let before: u64 = pc.log.between(0, u64::MAX).iter().map(Part::secs).sum();
        let mut again = Log::open(Some(folder.clone()));
        let after: u64 = again.between(0, u64::MAX).iter().map(Part::secs).sum();
        assert_eq!(before, after);
        // Not twice either
        let third = Log::open(Some(folder.clone()));
        assert_eq!(third.parts.len(), again.parts.len());

        assert!(again.tidy(pc.now + 40 * DAY));
        let kinds: Vec<Kind> = again.parts.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, [Kind::Here, Kind::Work]);
        assert!(again.parts.iter().all(|p| p.programs.is_empty()));
        again.forget_before(pc.now + DAY);
        assert!(again.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn older_entries_are_used_once() {
        let part = |kind, from, to| Part {
            kind,
            from,
            to,
            why: vec![("x".to_string(), 1)],
            ..Default::default()
        };
        let mut log = Log::open(None);
        log.bring_in(vec![
            part(Kind::Sleep, 150, 300),
            part(Kind::Work, 100, 200),
            part(Kind::Dark, 120, 300),
            part(Kind::Work, 210, 250),
        ]);
        let list = log.between(0, 1000);
        let work: Vec<&Part> = list.iter().filter(|p| p.kind != Kind::Dark).collect();
        assert_eq!(work.len(), 2);
        assert_eq!((work[1].from, work[1].to), (200, 300));
        assert_eq!(log.first(), Some(100));
        // Cut off at the edges
        assert_eq!(log.between(110, 120)[0].secs(), 10);
    }
}
