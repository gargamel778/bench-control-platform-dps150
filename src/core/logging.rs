use std::collections::VecDeque;

use time::{OffsetDateTime, format_description::well_known::Rfc3339, macros::format_description};

const MAX_LOG_ENTRIES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: String,
    pub source: String,
    pub level: LogLevel,
    pub message: String,
}

impl LogEntry {
    pub fn new(source: impl Into<String>, level: LogLevel, message: impl Into<String>) -> Self {
        Self {
            timestamp: now_string(),
            source: source.into(),
            level,
            message: message.into(),
        }
    }
}

#[derive(Debug, Default)]
pub struct LogStore {
    entries: VecDeque<LogEntry>,
}

impl LogStore {
    pub fn push(&mut self, entry: LogEntry) {
        if self.entries.len() >= MAX_LOG_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn entries(&self) -> &VecDeque<LogEntry> {
        &self.entries
    }

    pub fn to_plain_text(&self) -> String {
        self.entries
            .iter()
            .map(|entry| {
                format!(
                    "[{}] {:<5} {:<10} {}",
                    entry.timestamp,
                    entry.level.label(),
                    entry.source,
                    entry.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn now_string() -> String {
    let local = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    local
        .format(&format_description!("[hour]:[minute]:[second]"))
        .unwrap_or_else(|_| {
            local
                .format(&Rfc3339)
                .unwrap_or_else(|_| "unknown-time".to_string())
        })
}
