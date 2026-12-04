//! The multimeter console's entries: each line it sent or refused with its reply, the late replies
//! dropped after it and its error, the newest last, and the rows the drawer shows of them; the
//! text of its field and the history of the lines it sent, for the arrow keys. No drawing.

use std::collections::VecDeque;

use time::OffsetDateTime;
use time::macros::format_description;

/// The entries the log keeps; a new one beyond drops the oldest.
pub(crate) const MAX_ENTRIES: usize = 80;

/// A line of the console and what came of it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    /// When its result came, `hh:mm:ss`.
    pub time: String,
    pub line: String,
    /// The reply of a query.
    pub reply: Option<String>,
    /// The replies that came late, before the proof's identity, dropped.
    pub late: Vec<String>,
    /// Why it was not sent, or what went wrong.
    pub error: Option<String>,
}

/// The console of the multimeter's page.
#[derive(Debug, Default)]
pub(crate) struct Console {
    /// Oldest first, at most `MAX_ENTRIES`.
    pub entries: VecDeque<Entry>,
    /// The text of the field.
    pub input: String,
    /// The lines sent, the newest last, none twice in a row.
    history: Vec<String>,
    /// The line of `history` the field shows while Up and Down step through it.
    index: Option<usize>,
    /// The field's text before the first Up, back after the last Down.
    draft: String,
}

/// What a row of the log shows, which decides its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowKind {
    Line,
    Reply,
    Late,
    Error,
}

impl Console {
    /// Adds `entry` as the newest; at `MAX_ENTRIES` the oldest goes.
    pub(crate) fn push(&mut self, entry: Entry) {
        if self.entries.len() == MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    /// Keeps `line`, just sent, as the newest of the history unless it is the newest already, and
    /// ends a step through the history.
    pub(crate) fn remember(&mut self, line: &str) {
        if self.history.last().is_none_or(|last| last != line) {
            self.history.push(line.to_string());
        }
        self.index = None;
        self.draft.clear();
    }

    /// Up: the field shows the line sent before the one it shows, the newest first; the first Up
    /// keeps the field's text as the draft. Nothing without a history; at the oldest it stays.
    pub(crate) fn up(&mut self) {
        let Some(newest) = self.history.len().checked_sub(1) else {
            return;
        };
        let index = match self.index {
            None => {
                self.draft = self.input.clone();
                newest
            }
            Some(index) => index.saturating_sub(1),
        };
        self.index = Some(index);
        self.input = self.history[index].clone();
    }

    /// Down: the field shows the line sent after the one it shows; after the newest the draft.
    /// Nothing while the field shows no line of the history.
    pub(crate) fn down(&mut self) {
        let Some(index) = self.index else {
            return;
        };
        if index + 1 < self.history.len() {
            self.index = Some(index + 1);
            self.input = self.history[index + 1].clone();
        } else {
            self.index = None;
            self.input = std::mem::take(&mut self.draft);
        }
    }

    /// The rows of the log, oldest entry first: per entry its line with the time, then its reply,
    /// each late reply as `late: <text>` and its error, these without a time.
    pub(crate) fn rows(&self) -> Vec<(String, String, RowKind)> {
        let mut rows = Vec::new();
        for entry in &self.entries {
            rows.push((entry.time.clone(), entry.line.clone(), RowKind::Line));
            if let Some(reply) = &entry.reply {
                rows.push((String::new(), reply.clone(), RowKind::Reply));
            }
            for text in &entry.late {
                rows.push((String::new(), format!("late: {text}"), RowKind::Late));
            }
            if let Some(error) = &entry.error {
                rows.push((String::new(), error.clone(), RowKind::Error));
            }
        }
        rows
    }
}

/// The local time of day, `hh:mm:ss`, as the scope's console writes it.
pub(crate) fn clock() -> String {
    OffsetDateTime::now_local()
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .format(&format_description!("[hour]:[minute]:[second]"))
        .unwrap_or_else(|_| "time".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(line: &str) -> Entry {
        Entry {
            time: "12:00:00".to_string(),
            line: line.to_string(),
            reply: None,
            late: Vec::new(),
            error: None,
        }
    }

    #[test]
    fn the_rows_list_the_oldest_entry_first() {
        let mut console = Console::default();
        console.push(Entry {
            reply: Some("\"VOLT\"".to_string()),
            ..entry("FUNCtion?")
        });
        console.push(Entry {
            time: "12:00:05".to_string(),
            late: vec!["1".to_string(), "2".to_string()],
            error: Some("no reply within 1000 ms".to_string()),
            ..entry("VOLT:DC:RANG?")
        });
        console.push(entry("VOLTage:DC:NPLC 0.4"));
        let row = |time: &str, text: &str, kind| (time.to_string(), text.to_string(), kind);
        assert_eq!(
            console.rows(),
            [
                row("12:00:00", "FUNCtion?", RowKind::Line),
                row("", "\"VOLT\"", RowKind::Reply),
                row("12:00:05", "VOLT:DC:RANG?", RowKind::Line),
                row("", "late: 1", RowKind::Late),
                row("", "late: 2", RowKind::Late),
                row("", "no reply within 1000 ms", RowKind::Error),
                row("12:00:00", "VOLTage:DC:NPLC 0.4", RowKind::Line),
            ]
        );
        assert_eq!(Console::default().rows(), []);
    }

    #[test]
    fn up_and_down_step_through_the_sent_lines_and_keep_the_draft() {
        // No history: nothing moves.
        let mut console = Console {
            input: "VOLT".to_string(),
            ..Console::default()
        };
        console.up();
        console.down();
        assert_eq!(console.input, "VOLT");

        for line in ["*IDN?", "FUNCtion?", "FUNCtion?", "CONFigure?"] {
            console.remember(line);
        }
        // The same line twice in a row is kept once.
        console.input = "VOLT:DC".to_string();
        let mut shown = Vec::new();
        for _ in 0..4 {
            console.up();
            shown.push(console.input.clone());
        }
        assert_eq!(shown, ["CONFigure?", "FUNCtion?", "*IDN?", "*IDN?"]);
        let mut shown = Vec::new();
        for _ in 0..4 {
            console.down();
            shown.push(console.input.clone());
        }
        // After the newest the draft, then nothing moves.
        assert_eq!(shown, ["FUNCtion?", "CONFigure?", "VOLT:DC", "VOLT:DC"]);

        // A line sent ends the step: the next Up starts at the newest again.
        console.up();
        console.up();
        console.remember("FUNCtion?");
        console.input.clear();
        console.up();
        assert_eq!(console.input, "FUNCtion?");
        console.down();
        assert_eq!(console.input, "");
    }

    #[test]
    fn the_log_keeps_the_newest_eighty() {
        let mut console = Console::default();
        for index in 0..MAX_ENTRIES + 3 {
            console.push(entry(&format!("*IDN? {index}")));
        }
        assert_eq!(console.entries.len(), 80);
        let first = console.entries.front().map(|entry| entry.line.as_str());
        assert_eq!(first, Some("*IDN? 3"));
        let last = console.entries.back().map(|entry| entry.line.as_str());
        assert_eq!(last, Some("*IDN? 82"));
        // `clock` writes hh:mm:ss.
        let now = clock();
        assert_eq!(now.len(), 8, "{now}");
        assert_eq!(now.matches(':').count(), 2, "{now}");
    }
}
