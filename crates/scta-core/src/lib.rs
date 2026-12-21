//! Shared telemetry, bounded diagnostics and persistent settings.
pub mod config;
pub mod registry;

use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub const STALE_AFTER: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Float(f64),
    Signed(i64),
    Unsigned(u64),
    Bool(bool),
    Text(String),
    Enum(String),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Float(v) => v.fmt(f),
            Self::Signed(v) => v.fmt(f),
            Self::Unsigned(v) => v.fmt(f),
            Self::Bool(v) => v.fmt(f),
            Self::Text(v) | Self::Enum(v) => v.fmt(f),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Property {
    pub kind: &'static str,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Connecting,
    Streaming,
    Disconnected(String),
}

#[derive(Debug)]
pub struct Snapshot {
    pub state: State,
    pub received: Option<Instant>,
    pub hz: Option<f64>,
    pub fields: BTreeMap<String, Property>,
}

impl Snapshot {
    pub fn status(state: State) -> Self {
        Self {
            state,
            received: None,
            hz: None,
            fields: BTreeMap::new(),
        }
    }

    pub fn fresh(&self) -> bool {
        self.state == State::Streaming && self.received.is_some_and(|at| at.elapsed() < STALE_AFTER)
    }
}

pub type Publisher = watch::Sender<Arc<Snapshot>>;
pub type Receiver = watch::Receiver<Arc<Snapshot>>;

pub fn store() -> (Publisher, Receiver) {
    watch::channel(Arc::new(Snapshot::status(State::Connecting)))
}

#[derive(Clone, Default)]
pub struct Monitor(Arc<Mutex<History>>);

#[derive(Default)]
struct History {
    events: VecDeque<String>,
    received: VecDeque<String>,
}

fn retain(queue: &mut VecDeque<String>, message: String) {
    if queue.len() == 128 {
        queue.pop_front();
    }
    queue.push_back(message);
}

impl Monitor {
    pub fn push(&self, message: impl AsRef<str>) {
        self.record(message.as_ref(), false);
    }

    pub fn push_received(&self, message: impl AsRef<str>) {
        self.record(message.as_ref(), true);
    }

    fn record(&self, message: &str, received: bool) {
        let message: String = message.chars().take(512).collect();
        tracing::debug!(event = %message);
        let mut history = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if received {
            retain(&mut history.received, message.clone());
        }
        retain(&mut history.events, message);
    }
    pub fn clear(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = History::default();
    }

    pub fn recent(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .events
            .iter()
            .rev()
            .cloned()
            .collect()
    }
    pub fn received(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .received
            .iter()
            .rev()
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_bounded_in_size_and_order() {
        let m = Monitor::default();
        m.push_received("READY");
        for i in 0..150 {
            m.push(i.to_string());
        }
        assert_eq!(m.received(), ["READY"]);
        let entries = m.recent();
        assert_eq!(
            (entries.len(), entries[0].as_str(), entries[127].as_str()),
            (128, "149", "22")
        );
    }
}
