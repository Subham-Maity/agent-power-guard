//! What the PC and its programs used, hour by hour. Stored only on this PC.
//!
//! Every second is added to the current hour. A finished hour becomes one line in
//! `usage.jsonl`, with only its biggest programs. After a week the programs of a day are put
//! together, so that a whole year stays small.

use crate::jobs::friendly_name;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

const HOUR: u64 = 3600;
const DAY: u64 = 86_400;
/// For this many days programs are kept per hour, afterwards per day.
const HOURLY_DAYS: u64 = 8;
const KEEP_DAYS: u64 = 400;
const SAVE_EVERY_SECS: u64 = 300;
/// All small programs of an hour together.
const OTHERS: &str = "";

/// What one program used. All values are sums over time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "[f64; 5]", into = "[f64; 5]")]
pub struct Use {
    /// Percent of the whole processor × seconds
    pub cpu: f64,
    /// MB × seconds
    pub mem: f64,
    /// MB read and written
    pub data: f64,
    /// Seconds it was open
    pub secs: f64,
    /// Seconds it kept the PC awake while nobody was there
    pub awake: f64,
}

impl From<[f64; 5]> for Use {
    fn from([cpu, mem, data, secs, awake]: [f64; 5]) -> Self {
        Use {
            cpu,
            mem,
            data,
            secs,
            awake,
        }
    }
}

impl From<Use> for [f64; 5] {
    fn from(u: Use) -> Self {
        let tenth = |v: f64| (v * 10.0).round() / 10.0;
        [
            tenth(u.cpu),
            u.mem.round(),
            tenth(u.data),
            u.secs.round(),
            u.awake.round(),
        ]
    }
}

impl Use {
    /// Another stretch of time of the same program.
    fn later(&mut self, o: &Use) {
        self.beside(o);
        self.secs += o.secs;
    }

    /// Another program in the same time.
    fn beside(&mut self, o: &Use) {
        self.cpu += o.cpu;
        self.mem += o.mem;
        self.data += o.data;
        self.awake += o.awake;
    }

    pub fn mem_mb(&self) -> f64 {
        self.mem / self.secs.max(1.0)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hour {
    /// When it began
    pub at: u64,
    /// Seconds with someone at the PC
    pub here: f64,
    /// Seconds with nobody there and something running
    pub work: f64,
    /// Seconds with nobody there and nothing running
    pub idle: f64,
    /// Seconds with the screen off
    pub dark: f64,
    /// Percent × seconds
    pub cpu: f64,
    pub mem: f64,
    pub gpu: f64,
    /// MB
    pub disk: f64,
    pub net: f64,
    #[serde(rename = "p")]
    pub programs: BTreeMap<String, Use>,
}

impl Hour {
    fn on(&self) -> f64 {
        self.here + self.work + self.idle
    }

    fn rounded(&self) -> Hour {
        Hour {
            at: self.at,
            here: self.here.round(),
            work: self.work.round(),
            idle: self.idle.round(),
            dark: self.dark.round(),
            cpu: self.cpu.round(),
            mem: self.mem.round(),
            gpu: self.gpu.round(),
            disk: self.disk.round(),
            net: self.net.round(),
            programs: self.programs.clone(),
        }
    }

    /// Keeps the programs that matter for one of the lists and puts the rest together.
    fn trim(&mut self) {
        let mut keep: HashSet<String> = HashSet::new();
        let lists: [(usize, fn(&Use) -> f64); 3] =
            [(12, |u| u.cpu), (8, |u| u.mem), (6, |u| u.data)];
        for (count, by) in lists {
            let mut names: Vec<(&String, f64)> = self
                .programs
                .iter()
                .filter(|(name, _)| *name != OTHERS)
                .map(|(name, u)| (name, by(u)))
                .collect();
            names.sort_by(|a, b| b.1.total_cmp(&a.1));
            keep.extend(names.into_iter().take(count).map(|(name, _)| name.clone()));
        }
        let mut rest = self.programs.remove(OTHERS).unwrap_or_default();
        self.programs.retain(|name, u| {
            let stays = u.awake > 0.0 || keep.contains(name);
            if !stays {
                rest.beside(u);
                rest.secs = rest.secs.max(u.secs);
            }
            stays
        });
        if rest != Use::default() {
            self.programs.insert(OTHERS.to_string(), rest);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    Here,
    Working,
    Nothing,
}

/// The whole PC in one step of the watchdog.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    pub now: u64,
    pub secs: f64,
    pub doing: Doing,
    pub screen_off: bool,
    pub cpu: f32,
    pub mem: f32,
    pub gpu: f32,
    pub disk_mb: f32,
    pub net_mb: f32,
}

/// All processes of one program in one step of the watchdog.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sample {
    pub cpu: f32,
    pub mem_mb: f32,
    pub data_mb: f32,
}

/// Adds up the processes of every program.
pub fn read_programs(sys: &sysinfo::System) -> HashMap<String, Sample> {
    let cores = sys.cpus().len().max(1) as f32;
    let mut all: HashMap<String, Sample> = HashMap::with_capacity(256);
    for (pid, p) in sys.processes() {
        if pid.as_u32() == 0 {
            continue; // On Windows this is the time in which nothing runs
        }
        let mut name = crate::jobs::program_stem(&p.name().to_string_lossy());
        if name.starts_with("kworker") {
            name = "kworker".to_string();
        }
        let data = p.disk_usage();
        let sum = all.entry(name).or_default();
        sum.cpu += p.cpu_usage() / cores;
        sum.mem_mb += p.memory() as f32 / 1_048_576.0;
        sum.data_mb += data.read_bytes.saturating_add(data.written_bytes) as f32 / 1_048_576.0;
    }
    all
}

fn hour_start(now: u64, zone: i64) -> u64 {
    (now.saturating_add_signed(zone) / HOUR * HOUR).saturating_add_signed(-zone)
}

fn day_of(epoch: u64, zone: i64) -> u64 {
    epoch.saturating_add_signed(zone) / DAY
}

pub struct Log {
    folder: Option<PathBuf>,
    pub hours: Vec<Hour>,
    pub current: Hour,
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
        let mut hours: Vec<Hour> = read("usage.jsonl")
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        hours.sort_by_key(|h| h.at);
        let mut current: Hour = serde_json::from_str(&read("usage_now.json")).unwrap_or_default();
        // It was already written down when the app ended
        if hours.iter().any(|h| h.at == current.at) {
            current = Hour::default();
        }
        Log {
            folder,
            hours,
            current,
            saved_at: 0,
            tidied_on: 0,
        }
    }

    pub fn record(
        &mut self,
        m: &Moment,
        zone: i64,
        programs: &HashMap<String, Sample>,
        awake: &[String],
    ) {
        let at = hour_start(m.now, zone);
        if self.current.at != at {
            self.finish_hour();
            self.current = Hour {
                at,
                ..Default::default()
            };
            self.save();
            self.saved_at = m.now;
        }
        if self.tidied_on != day_of(m.now, zone) {
            self.tidied_on = day_of(m.now, zone);
            if self.tidy(m.now, zone) {
                self.rewrite();
            }
        }

        let h = &mut self.current;
        *match m.doing {
            Doing::Here => &mut h.here,
            Doing::Working => &mut h.work,
            Doing::Nothing => &mut h.idle,
        } += m.secs;
        if m.screen_off {
            h.dark += m.secs;
        }
        h.cpu += m.cpu as f64 * m.secs;
        h.mem += m.mem as f64 * m.secs;
        h.gpu += m.gpu as f64 * m.secs;
        h.disk += m.disk_mb as f64;
        h.net += m.net_mb as f64;
        for (name, p) in programs {
            let now = Use {
                cpu: p.cpu as f64 * m.secs,
                mem: p.mem_mb as f64 * m.secs,
                data: p.data_mb as f64,
                secs: m.secs,
                awake: 0.0,
            };
            match h.programs.get_mut(name) {
                Some(u) => u.later(&now),
                None => {
                    h.programs.insert(name.clone(), now);
                }
            }
        }
        for name in awake {
            h.programs.entry(name.clone()).or_default().awake += m.secs;
        }

        if m.now >= self.saved_at + SAVE_EVERY_SECS {
            self.saved_at = m.now;
            self.save();
        }
    }

    fn finish_hour(&mut self) {
        let mut done = std::mem::take(&mut self.current);
        if done.on() < 1.0 {
            return;
        }
        done.trim();
        if let (Some(folder), Ok(line)) = (&self.folder, serde_json::to_string(&done.rounded())) {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(folder.join("usage.jsonl"))
            {
                let _ = writeln!(f, "{}", line);
            }
        }
        self.hours.push(done);
    }

    /// The hour that is not over yet, so that a restart does not lose it.
    pub fn save(&self) {
        let Some(folder) = &self.folder else { return };
        let mut now = self.current.rounded();
        now.trim();
        if let Ok(text) = serde_json::to_string(&now) {
            let _ = std::fs::write(folder.join("usage_now.json"), text);
        }
    }

    fn rewrite(&self) {
        let Some(folder) = &self.folder else { return };
        let mut text = String::new();
        for h in &self.hours {
            if let Ok(line) = serde_json::to_string(&h.rounded()) {
                text.push_str(&line);
                text.push('\n');
            }
        }
        let new = folder.join("usage.jsonl.new");
        if std::fs::write(&new, text).is_ok() {
            let _ = std::fs::rename(&new, folder.join("usage.jsonl"));
        }
    }

    /// Forgets what is too old and puts the programs of older days together.
    fn tidy(&mut self, now: u64, zone: i64) -> bool {
        let today = day_of(now, zone);
        let before = self.hours.len();
        self.hours.sort_by_key(|h| h.at);
        self.hours
            .retain(|h| day_of(h.at, zone) + KEEP_DAYS >= today);
        let mut changed = self.hours.len() != before;
        let mut first = 0;
        for i in 0..self.hours.len() {
            let day = day_of(self.hours[i].at, zone);
            if day != day_of(self.hours[first].at, zone) {
                first = i;
            }
            if i == first || day + HOURLY_DAYS > today || self.hours[i].programs.is_empty() {
                continue;
            }
            let programs = std::mem::take(&mut self.hours[i].programs);
            let whole_day = &mut self.hours[first];
            for (name, u) in programs {
                whole_day.programs.entry(name).or_default().later(&u);
            }
            whole_day.trim();
            changed = true;
        }
        changed
    }

    pub fn clear(&mut self) {
        self.hours.clear();
        self.current = Hour {
            at: self.current.at,
            ..Default::default()
        };
        if let Some(folder) = &self.folder {
            let _ = std::fs::remove_file(folder.join("usage.jsonl"));
            let _ = std::fs::remove_file(folder.join("usage_now.json"));
        }
    }
}

// --------------------------------------------------------------------- the report

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Span {
    #[default]
    Day,
    Week,
    Month,
    Year,
}

/// One bar of a chart.
#[derive(Debug, Clone, Default)]
pub struct Slot {
    /// Below the bar
    pub label: String,
    /// When pointing at it
    pub title: String,
    pub sum: Hour,
}

impl Slot {
    /// The average over the time the PC was on.
    pub fn average(&self, sum: f64) -> f64 {
        sum / self.sum.on().max(1.0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Program {
    /// The process name, for "Ignore"
    pub process: String,
    pub name: String,
    pub sum: Use,
    pub slots: Vec<Use>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    None,
    Ignore(String),
    Times,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tip {
    pub title: String,
    pub about: String,
    pub action: Action,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub title: String,
    pub slots: Vec<Slot>,
    pub sum: Hour,
    pub programs: Vec<Program>,
    /// Older days only know their programs for the whole day.
    pub programs_per_slot: bool,
    /// Average processor use per weekday (Monday first) and hour, `None` when the PC was off
    pub week: [[Option<f32>; 24]; 7],
    /// Is there something before this period?
    pub earlier: bool,
}

impl Report {
    pub fn on_secs(&self) -> f64 {
        self.sum.on()
    }

    pub fn average(&self, sum: f64) -> f64 {
        sum / self.sum.on().max(1.0)
    }

    /// Part of the work of all programs, 0 to 1.
    pub fn share(&self, p: &Program) -> f64 {
        let all: f64 = self.programs.iter().map(|p| p.sum.cpu).sum();
        p.sum.cpu / all.max(1e-6)
    }
}

/// Year, month and day of a day number since 1970.
pub fn date(day: u64) -> (i64, u32, u32) {
    let z = day as i64 + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Monday is 0.
pub fn weekday(day: u64) -> usize {
    ((day + 3) % 7) as usize
}

pub fn weekday_name(i: usize) -> &'static str {
    WEEKDAYS[i % 7]
}

/// The day number since 1970 of a date.
pub fn day_number(year: i64, month: u32, day: u32) -> u64 {
    let y = year - i64::from(month <= 2);
    let era = y / 400;
    let yoe = y - era * 400;
    let m = i64::from(month) + if month > 2 { -3 } else { 9 };
    let doy = (153 * m + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468).max(0) as u64
}

pub fn month_name(month: u32) -> &'static str {
    MONTHS[(month.max(1) as usize - 1) % 12]
}

pub fn day_text(day: u64) -> String {
    let (_, m, d) = date(day);
    format!("{} {}", d, MONTHS[m as usize - 1])
}

impl Log {
    /// Adds up one period. `back` is how many periods ago it was.
    pub fn report(&self, span: Span, back: u64, now: u64, zone: i64) -> Report {
        let today = day_of(now, zone);
        let days = match span {
            Span::Day => 1,
            Span::Week => 7,
            Span::Month => 30,
            Span::Year => 0,
        };
        let last = today.saturating_sub(back * days);
        let first = (last + 1).saturating_sub(days.max(1));
        let month_number = |day: u64| {
            let (y, m, _) = date(day);
            y * 12 + m as i64 - 1
        };
        let last_month = month_number(today) - back as i64 * 12;

        let empty = |label: String, title: String| Slot {
            label,
            title,
            sum: Hour::default(),
        };
        let slots: Vec<Slot> = match span {
            Span::Day => (0..24)
                .map(|h| {
                    empty(
                        format!("{:02}", h),
                        format!("{:02}:00 to {:02}:00", h, h + 1),
                    )
                })
                .collect(),
            Span::Week => (first..=last)
                .map(|d| {
                    let name = WEEKDAYS[weekday(d)];
                    empty(name.to_string(), format!("{} {}", name, day_text(d)))
                })
                .collect(),
            Span::Month => (first..=last)
                .map(|d| {
                    let (_, m, day) = date(d);
                    empty(
                        format!("{}.{}.", day, m),
                        format!("{} {}", WEEKDAYS[weekday(d)], day_text(d)),
                    )
                })
                .collect(),
            Span::Year => (last_month - 11..=last_month)
                .map(|n| {
                    let name = MONTHS[n.rem_euclid(12) as usize];
                    empty(name.to_string(), format!("{} {}", name, n.div_euclid(12)))
                })
                .collect(),
        };
        let title = match span {
            Span::Day if back == 0 => "Today".to_string(),
            Span::Day if back == 1 => "Yesterday".to_string(),
            Span::Day => format!("{} {}", WEEKDAYS[weekday(last)], day_text(last)),
            Span::Week | Span::Month => format!("{} to {}", day_text(first), day_text(last)),
            Span::Year => format!("{} to {}", slots[0].title, slots[11].title),
        };

        let mut report = Report {
            title,
            slots,
            programs_per_slot: span != Span::Day || last + HOURLY_DAYS > today,
            ..Default::default()
        };
        let mut programs: HashMap<String, Program> = HashMap::new();
        let mut week = [[(0.0f64, 0.0f64); 24]; 7];
        let count = report.slots.len();
        for h in self.hours.iter().chain([&self.current]) {
            if h.on() < 1.0 {
                continue;
            }
            let day = day_of(h.at, zone);
            let hour = (h.at.saturating_add_signed(zone) % DAY / HOUR) as usize;
            let slot = match span {
                Span::Year => month_number(day) - (last_month - 11),
                Span::Day if day == first => hour as i64,
                Span::Day => day as i64 - first as i64 + if day > first { 24 } else { 0 },
                _ => day as i64 - first as i64,
            };
            report.earlier |= slot < 0;
            if slot < 0 || slot as usize >= count {
                continue;
            }
            for sum in [&mut report.slots[slot as usize].sum, &mut report.sum] {
                sum.here += h.here;
                sum.work += h.work;
                sum.idle += h.idle;
                sum.dark += h.dark;
                sum.cpu += h.cpu;
                sum.mem += h.mem;
                sum.gpu += h.gpu;
                sum.disk += h.disk;
                sum.net += h.net;
            }
            let cell = &mut week[weekday(day)][hour];
            cell.0 += h.cpu;
            cell.1 += h.on();

            // Several processes can be one program, for example claude.exe and "Claude Code"
            let mut in_this_hour: HashMap<String, Use> = HashMap::new();
            for (process, u) in &h.programs {
                let name = if process == OTHERS {
                    OTHERS.to_string()
                } else {
                    friendly_name(process)
                };
                let p = programs.entry(name.clone()).or_insert_with(|| Program {
                    name: name.clone(),
                    slots: vec![Use::default(); count],
                    ..Default::default()
                });
                // Only a process that was really seen can be ignored
                if p.process.is_empty() && u.secs > 0.0 {
                    p.process = process.clone();
                }
                let sum = in_this_hour.entry(name).or_default();
                sum.beside(u);
                sum.secs = sum.secs.max(u.secs);
            }
            for (name, u) in in_this_hour {
                if let Some(p) = programs.get_mut(&name) {
                    p.sum.later(&u);
                    p.slots[slot as usize].later(&u);
                }
            }
        }
        for (cells, sums) in report.week.iter_mut().zip(week) {
            for (cell, (cpu, on)) in cells.iter_mut().zip(sums) {
                *cell = (on >= 60.0).then_some((cpu / on).min(100.0) as f32);
            }
        }
        report.programs = programs.into_values().collect();
        report
            .programs
            .sort_by(|a, b| b.sum.cpu.total_cmp(&a.sum.cpu).then(a.name.cmp(&b.name)));
        report
    }
}

fn hours_text(secs: f64) -> String {
    crate::format_human_duration(secs.max(0.0) as u64)
}

/// The most useful sentences about a period, at most four.
pub fn tips(r: &Report, total_mem_mb: f64, is_ignored: impl Fn(&str) -> bool) -> Vec<Tip> {
    let mut tips = Vec::new();
    if r.on_secs() < 600.0 {
        return tips;
    }
    let known = || r.programs.iter().filter(|p| p.name != OTHERS);

    if r.sum.idle >= 1800.0 && r.sum.idle >= 0.05 * r.on_secs() {
        tips.push(Tip {
            title: format!("The PC was on for {} for nothing", hours_text(r.sum.idle)),
            about: "Nobody was there and nothing was running. Shorter times save this.".to_string(),
            action: Action::Times,
        });
    }
    if let Some(p) = known()
        .filter(|p| p.sum.awake >= 900.0 && !is_ignored(&p.process))
        .max_by(|a, b| a.sum.awake.total_cmp(&b.sum.awake))
    {
        tips.push(Tip {
            title: format!(
                "{} kept the PC awake for {}",
                p.name,
                hours_text(p.sum.awake)
            ),
            about: "While you were away. If that work is not important to you, ignore it."
                .to_string(),
            action: if p.process.is_empty() {
                Action::None
            } else {
                Action::Ignore(p.process.clone())
            },
        });
    }
    if let Some(p) = known().next().filter(|p| r.share(p) >= 0.2) {
        tips.push(Tip {
            title: format!("{} did {:.0}% of all the work", p.name, r.share(p) * 100.0),
            about: format!(
                "It used {:.1}% of the processor on average, for {}.",
                p.sum.cpu / p.sum.secs.max(1.0),
                hours_text(p.sum.secs)
            ),
            action: Action::None,
        });
    }
    if let Some(p) = known()
        .filter(|p| p.sum.secs >= 600.0 && p.sum.mem_mb() >= (0.12 * total_mem_mb).max(1024.0))
        .max_by(|a, b| a.sum.mem_mb().total_cmp(&b.sum.mem_mb()))
    {
        tips.push(Tip {
            title: format!("{} holds the most memory", p.name),
            about: format!(
                "{:.1} GB on average. Closing it frees that at once.",
                p.sum.mem_mb() / 1024.0
            ),
            action: Action::None,
        });
    }
    let busiest = r
        .slots
        .iter()
        .filter(|s| s.sum.on() >= 600.0)
        .max_by(|a, b| a.average(a.sum.cpu).total_cmp(&b.average(b.sum.cpu)));
    let average = r.average(r.sum.cpu);
    if let Some(s) =
        busiest.filter(|s| s.average(s.sum.cpu) >= 1.5 * average && s.average(s.sum.cpu) >= 10.0)
    {
        tips.push(Tip {
            title: format!("Busiest: {}", s.title),
            about: format!(
                "The processor was at {:.0}% on average, otherwise {:.0}%.",
                s.average(s.sum.cpu),
                average
            ),
            action: Action::None,
        });
    }
    tips.truncate(4);
    tips
}

#[cfg(test)]
mod tests {
    use super::*;

    /// India: half an hour off the full hour
    const ZONE: i64 = 19_800;
    /// Thursday, 31 December 2026, 00:00 there
    const MIDNIGHT: u64 = 1_798_655_400;

    fn moment(now: u64, doing: Doing) -> Moment {
        Moment {
            now,
            secs: 60.0,
            doing,
            screen_off: doing != Doing::Here,
            cpu: 20.0,
            mem: 50.0,
            gpu: 0.0,
            disk_mb: 1.0,
            net_mb: 1.0,
        }
    }

    fn programs(list: &[(&str, f32, f32)]) -> HashMap<String, Sample> {
        list.iter()
            .map(|(name, cpu, mem_mb)| {
                (
                    name.to_string(),
                    Sample {
                        cpu: *cpu,
                        mem_mb: *mem_mb,
                        data_mb: 0.5,
                    },
                )
            })
            .collect()
    }

    /// One step per minute.
    fn run(log: &mut Log, from: u64, minutes: u64, doing: Doing, awake: &[String]) {
        let p = programs(&[("chrome", 10.0, 3000.0), ("ffmpeg", 5.0, 200.0)]);
        for i in 0..minutes {
            log.record(&moment(from + i * 60, doing), ZONE, &p, awake);
        }
    }

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), (1970, 1, 1));
        let day = day_of(MIDNIGHT, ZONE);
        assert_eq!(MIDNIGHT.saturating_add_signed(ZONE) % DAY, 0);
        assert_eq!(date(day), (2026, 12, 31));
        assert_eq!(weekday_name(weekday(day)), "Thu");
        assert_eq!(date(day - 1036), (2024, 2, 29));
    }

    #[test]
    fn hours_follow_the_local_clock() {
        let mut log = Log::open(None);
        run(&mut log, MIDNIGHT + 9 * HOUR, 90, Doing::Here, &[]);
        let r = log.report(Span::Day, 0, MIDNIGHT + 12 * HOUR, ZONE);
        assert_eq!(r.title, "Today");
        assert_eq!(r.slots[9].sum.here, 3600.0);
        assert_eq!(r.slots[10].sum.here, 1800.0);
        assert_eq!(r.slots.iter().filter(|s| s.sum.on() > 0.0).count(), 2);
        assert!((r.average(r.sum.cpu) - 20.0).abs() < 0.01);
        assert!(!r.earlier);
        let chrome = &r.programs[0];
        assert_eq!(chrome.name, "Chrome");
        assert!((r.share(chrome) - 2.0 / 3.0).abs() < 0.01);
        assert!((chrome.sum.mem_mb() - 3000.0).abs() < 1.0);
        assert_eq!(chrome.sum.secs, 5400.0);
        assert!((r.week[3][9].unwrap() - 20.0).abs() < 0.01);
        assert_eq!(r.week[2][9], None);
    }

    #[test]
    fn periods_do_not_overlap() {
        let mut log = Log::open(None);
        for day in (0..70).rev() {
            run(
                &mut log,
                MIDNIGHT - day * DAY + 10 * HOUR,
                60,
                Doing::Here,
                &[],
            );
        }
        let now = MIDNIGHT + 20 * HOUR;
        let on = |span, back| log.report(span, back, now, ZONE).on_secs() / 3600.0;
        assert_eq!(on(Span::Day, 0), 1.0);
        assert_eq!(on(Span::Day, 1), 1.0);
        assert_eq!(on(Span::Week, 0), 7.0);
        assert_eq!(on(Span::Week, 1), 7.0);
        assert_eq!(on(Span::Month, 0), 30.0);
        assert_eq!(on(Span::Year, 0), 70.0);
        let year = log.report(Span::Year, 0, now, ZONE);
        assert_eq!(year.title, "Jan 2026 to Dec 2026");
        assert_eq!(year.slots[11].sum.on(), 31.0 * 3600.0);
        assert_eq!(year.slots[10].sum.on(), 30.0 * 3600.0);
        assert!(!year.earlier);
        assert!(log.report(Span::Month, 0, now, ZONE).earlier);
    }

    #[test]
    fn older_days_get_smaller_but_keep_their_sums() {
        let mut log = Log::open(None);
        for day in (0..20).rev() {
            run(
                &mut log,
                MIDNIGHT - day * DAY + 10 * HOUR,
                180,
                Doing::Here,
                &[],
            );
        }
        let now = MIDNIGHT + 20 * HOUR;
        let old = &log.report(Span::Day, 15, now, ZONE);
        assert!(!old.programs_per_slot);
        assert_eq!(old.programs[0].sum.secs, 3.0 * 3600.0);
        assert_eq!(old.slots[11].sum.on(), 3600.0);
        let with_programs = log.hours.iter().filter(|h| !h.programs.is_empty()).count();
        assert!(with_programs < 40, "{}", with_programs);
        let month = log.report(Span::Month, 0, now, ZONE);
        assert_eq!(month.programs[0].sum.secs, 60.0 * 3600.0);
    }

    #[test]
    fn only_the_biggest_programs_are_kept() {
        let mut h = Hour {
            here: 3600.0,
            ..Default::default()
        };
        for i in 0..300 {
            h.programs.insert(
                format!("p{}", i),
                Use {
                    cpu: i as f64,
                    mem: 10.0,
                    secs: 3600.0,
                    awake: if i == 0 { 5.0 } else { 0.0 },
                    ..Default::default()
                },
            );
        }
        let all: f64 = h.programs.values().map(|u| u.cpu).sum();
        h.trim();
        assert!(h.programs.len() <= 28, "{}", h.programs.len());
        assert!(h.programs.contains_key("p299") && h.programs.contains_key("p0"));
        assert_eq!(h.programs.values().map(|u| u.cpu).sum::<f64>(), all);
        let line = serde_json::to_string(&h.rounded()).unwrap();
        assert!(line.len() < 1500, "{}", line.len());
        assert_eq!(serde_json::from_str::<Hour>(&line).unwrap(), h.rounded());
    }

    #[test]
    fn a_restart_loses_nothing_and_counts_nothing_twice() {
        let folder = std::env::temp_dir().join(format!("apg-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let start = MIDNIGHT + 9 * HOUR;
        let mut log = Log::open(Some(folder.clone()));
        run(&mut log, start, 80, Doing::Here, &[]);
        log.save();
        let old_now = std::fs::read_to_string(folder.join("usage_now.json")).unwrap();

        let mut log = Log::open(Some(folder.clone()));
        run(&mut log, start + 80 * 60, 60, Doing::Here, &[]);
        log.save();
        let log = Log::open(Some(folder.clone()));
        let r = log.report(Span::Day, 0, start + 3 * HOUR, ZONE);
        assert_eq!(r.on_secs(), 140.0 * 60.0);

        // The app ended between writing the finished hour and starting the next one
        std::fs::write(folder.join("usage_now.json"), old_now).unwrap();
        let r = Log::open(Some(folder.clone())).report(Span::Day, 0, start + 3 * HOUR, ZONE);
        assert_eq!(r.on_secs(), 120.0 * 60.0);

        let mut log = Log::open(Some(folder.clone()));
        log.clear();
        let r = Log::open(Some(folder.clone())).report(Span::Year, 0, start, ZONE);
        assert_eq!(r.on_secs(), 0.0);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn tips_name_what_can_be_changed() {
        let mut log = Log::open(None);
        let from = MIDNIGHT + 9 * HOUR;
        run(&mut log, from, 120, Doing::Here, &[]);
        let awake = ["ffmpeg".to_string()];
        run(&mut log, from + 2 * HOUR, 60, Doing::Working, &awake);
        run(&mut log, from + 3 * HOUR, 40, Doing::Nothing, &[]);
        let r = log.report(Span::Day, 0, from + 5 * HOUR, ZONE);
        let list = tips(&r, 16_000.0, |_| false);
        assert_eq!(list[0].action, Action::Times);
        assert!(list[0].title.contains("40m"), "{}", list[0].title);
        assert_eq!(list[1].action, Action::Ignore("ffmpeg".to_string()));
        assert!(
            list[2].title.starts_with("Chrome did 67%"),
            "{}",
            list[2].title
        );
        assert!(list[3].title.contains("memory"), "{}", list[3].title);
        // What is already ignored needs no advice
        let list = tips(&r, 16_000.0, |p| p == "ffmpeg");
        assert!(list.iter().all(|t| !matches!(t.action, Action::Ignore(_))));
        assert!(tips(&Report::default(), 16_000.0, |_| false).is_empty());
    }

    #[test]
    fn an_agent_and_its_process_are_one_program() {
        let mut log = Log::open(None);
        let p = programs(&[("claude", 8.0, 500.0)]);
        let name = friendly_name("claude");
        for i in 0..30 {
            let m = moment(MIDNIGHT + i * 60, Doing::Working);
            log.record(&m, ZONE, &p, std::slice::from_ref(&name));
        }
        let r = log.report(Span::Day, 0, MIDNIGHT + HOUR, ZONE);
        assert_eq!(r.programs.len(), 1);
        assert_eq!(r.programs[0].process, "claude");
        assert_eq!(r.programs[0].sum.awake, 1800.0);
    }
}
