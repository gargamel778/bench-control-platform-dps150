//! The multimeter console's entries: each line it sent or refused with its reply, the late replies
//! dropped after it and its error, the newest last, and the rows the drawer shows of them. No
//! drawing.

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
