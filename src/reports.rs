//! What coding tools report about their work, and for how long each report counts.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Between two steps, or no more is known.
    Working,
    /// One command or tool is running. It says nothing until it is done.
    Tool,
    /// Asked the person something.
    Waiting,
    /// The answer is there, but something it started is still running.
    Background,
    /// Goes on by itself at a set time.
    Scheduled,
}

/// If "finished" never arrives, a report ends by itself after this time.
const WORKING_SECS: u64 = 20 * 60;
const TOOL_SECS: u64 = 2 * 3600;
const BACKGROUND_SECS: u64 = 2 * 3600;
const LONGEST_WAIT_SECS: u64 = 24 * 3600;
/// The tools report from separate programs, so two reports can change places on the way.
const SAME_MOMENT_SECS: u64 = 5;

#[derive(Debug, Clone)]
pub struct Report {
    pub name: String,
    pub stage: Stage,
    since: u64,
    until: u64,
    /// The tool itself. When it is gone, nothing is working any more.
    pid: Option<u32>,
    told: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Reports {
    by_session: HashMap<String, Report>,
    pub finished_epoch: u64,
}

impl Reports {
    /// `secs` is only used by "scheduled": the time until the agent goes on.
    pub fn receive(
        &mut self,
        now: u64,
        id: &str,
        name: &str,
        event: &str,
        secs: u64,
        pid: Option<u32>,
    ) {
        let (stage, until) = match event {
            "finished" => {
                self.by_session.remove(id);
                self.finished_epoch = now;
                return;
            }
            "tool" => (Stage::Tool, now + TOOL_SECS),
            "waiting" => (Stage::Waiting, now + LONGEST_WAIT_SECS),
            "background" => (Stage::Background, now + BACKGROUND_SECS),
            "scheduled" => (Stage::Scheduled, now + secs.min(3600) + 300),
            _ => (Stage::Working, now + WORKING_SECS),
        };
        let old = self.by_session.get(id);
        // "Nothing has happened for a minute" also comes while something runs in the background.
        if event == "idle" {
            if old.is_some_and(|o| matches!(o.stage, Stage::Working | Stage::Tool)) {
                self.by_session.remove(id);
                self.finished_epoch = now;
            }
            return;
        }
        if stage == Stage::Tool
            && old.is_some_and(|o| {
                o.stage == Stage::Waiting && now.saturating_sub(o.since) < SAME_MOMENT_SECS
            })
        {
            return;
        }
        // A misbehaving client must not grow this without limit.
        if old.is_none() && self.by_session.len() >= 64 {
            return;
        }
        // Asked twice is still one question.
        let same = old.filter(|o| o.stage == stage && stage == Stage::Waiting);
        let report = Report {
            name: name.to_string(),
            stage,
            since: same.map_or(now, |o| o.since),
            until,
            pid: pid.or_else(|| old.and_then(|o| o.pid)),
            told: same.is_some_and(|o| o.told),
        };
        self.by_session.insert(id.to_string(), report);
    }

    /// Drops what is over. `wait_mins` is how long to stay awake for an answer after the last
    /// touch, 0 means until it is there.
    pub fn refresh(
        &mut self,
        now: u64,
        wait_mins: u32,
        last_touch: u64,
        is_running: impl Fn(u32) -> bool,
    ) {
        let before = self.by_session.len();
        self.by_session.retain(|_, r| {
            let waited = r.stage == Stage::Waiting
                && wait_mins > 0
                && now.saturating_sub(r.since.max(last_touch)) >= wait_mins as u64 * 60;
            now < r.until && !waited && r.pid.is_none_or(&is_running)
        });
        if self.by_session.len() != before {
            self.finished_epoch = now;
        }
    }

    fn who(&self, wanted: impl Fn(&Report) -> bool) -> Option<String> {
        let mut found = self.by_session.values().filter(|r| wanted(r));
        let first = found.next()?.name.clone();
        match found.count() {
            0 => Some(first),
            n => Some(format!("{} agent sessions", n + 1)),
        }
    }

    pub fn working(&self) -> Option<String> {
        self.who(|r| r.stage != Stage::Waiting)
    }

    pub fn waiting(&self) -> Option<String> {
        self.who(|r| r.stage == Stage::Waiting)
    }

    /// An agent that waits for an answer, once per question.
    pub fn tell_waiting(&mut self) -> Option<String> {
        let r = self
            .by_session
            .values_mut()
            .find(|r| r.stage == Stage::Waiting && !r.told)?;
        r.told = true;
        Some(r.name.clone())
    }

    /// One line for each session.
    pub fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .by_session
            .values()
            .map(|r| match r.stage {
                Stage::Working | Stage::Tool => r.name.clone(),
                Stage::Waiting => format!("{} waits for your answer", r.name),
                Stage::Background => format!("{}, a background task", r.name),
                Stage::Scheduled => format!("{} goes on soon", r.name),
            })
            .collect();
        lines.sort();
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_000_000;
    fn with(event: &str, pid: Option<u32>) -> Reports {
        let mut r = Reports::default();
        r.receive(T, "s", "Claude Code", event, 600, pid);
        r
    }

    #[test]
    fn one_long_command_is_still_work() {
        let mut r = with("tool", None);
        r.refresh(T + 90 * 60, 15, T, |_| true);
        assert!(r.working().is_some());
        r.refresh(T + 3 * 3600, 15, T, |_| true);
        assert!(r.working().is_none(), "must not last forever");
    }

    #[test]
    fn a_question_keeps_the_pc_awake_for_the_chosen_time() {
        let mut r = with("waiting", None);
        r.refresh(T + 14 * 60, 15, T, |_| true);
        assert!(r.waiting().is_some() && r.working().is_none());
        r.refresh(T + 15 * 60, 15, T, |_| true);
        assert!(r.waiting().is_none());

        // "Until I answer"
        let mut r = with("waiting", None);
        r.refresh(T + 8 * 3600, 0, T, |_| true);
        assert!(r.waiting().is_some());
    }

    #[test]
    fn asking_again_neither_restarts_the_time_nor_the_message() {
        let mut r = with("waiting", None);
        assert_eq!(r.tell_waiting().as_deref(), Some("Claude Code"));
        r.receive(T + 600, "s", "Claude Code", "waiting", 0, None);
        assert_eq!(r.tell_waiting(), None);
        r.refresh(T + 15 * 60, 15, T, |_| true);
        assert!(r.waiting().is_none());
    }

    #[test]
    fn the_answer_puts_it_back_to_work() {
        let mut r = with("waiting", None);
        // The tool that needs permission was announced at the same moment.
        r.receive(T + 1, "s", "Claude Code", "tool", 0, None);
        assert!(r.waiting().is_some());
        r.receive(T + 30, "s", "Claude Code", "started", 0, None);
        assert!(r.waiting().is_none() && r.working().is_some());
    }

    #[test]
    fn background_work_and_a_planned_start_count() {
        let mut r = with("background", None);
        r.refresh(T + 3600, 15, T, |_| true);
        assert!(r.working().is_some());
        let mut r = with("scheduled", None);
        r.refresh(T + 700, 15, T, |_| true);
        assert!(r.working().is_some());
        r.refresh(T + 1000, 15, T, |_| true);
        assert!(r.working().is_none());
    }

    #[test]
    fn finished_and_closed_end_at_once() {
        let mut r = with("tool", Some(42));
        r.receive(T + 5, "s", "Claude Code", "finished", 0, None);
        assert!(r.working().is_none());
        assert_eq!(r.finished_epoch, T + 5);

        let mut r = with("tool", Some(42));
        // Later reports without the program keep it.
        r.receive(T + 5, "s", "Claude Code", "started", 0, None);
        r.refresh(T + 9, 15, T, |pid| pid == 42);
        assert!(r.working().is_some());
        r.refresh(T + 10, 15, T, |_| false);
        assert!(r.working().is_none());
        assert_eq!(r.finished_epoch, T + 10);
    }

    #[test]
    fn a_minute_of_silence_ends_work_but_not_a_background_task() {
        let mut r = with("started", None);
        r.receive(T + 60, "s", "Claude Code", "idle", 0, None);
        assert!(r.working().is_none());
        let mut r = with("background", None);
        r.receive(T + 60, "s", "Claude Code", "idle", 0, None);
        assert!(r.working().is_some());
    }

    #[test]
    fn someone_at_the_pc_has_the_full_time_again() {
        let mut r = with("waiting", None);
        r.refresh(T + 20 * 60, 15, T + 10 * 60, |_| true);
        assert!(r.waiting().is_some());
    }

    #[test]
    fn several_sessions_are_counted() {
        let mut r = with("started", None);
        r.receive(T, "t", "Codex", "tool", 0, None);
        assert_eq!(r.working().as_deref(), Some("2 agent sessions"));
        for i in 0..200 {
            r.receive(T, &i.to_string(), "x", "started", 0, None);
        }
        assert!(r.lines().len() <= 64);
    }
}
