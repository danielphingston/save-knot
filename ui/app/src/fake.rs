//! A stand-in for the browser that records what the interface does.

use std::collections::HashMap;

use crate::format::{Clock, FixedClock, parse_time};
use crate::platform::{Failure, Payload, PickedFile, Platform, Reply, Request, Signal};

pub struct Fake {
    pub sent: Vec<(u64, Request)>,
    pub cancelled: Vec<u64>,
    pub signals: Vec<Signal>,
    pub announced: Vec<String>,
    pub address: String,
    pub navigated: Option<String>,
    pub memory: HashMap<String, String>,
    pub instant: bool,
    replies: Vec<Reply>,
    answered: Vec<u64>,
    clock: FixedClock,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            sent: Vec::new(),
            cancelled: Vec::new(),
            signals: Vec::new(),
            announced: Vec::new(),
            address: String::new(),
            navigated: None,
            memory: HashMap::new(),
            instant: false,
            replies: Vec::new(),
            answered: Vec::new(),
            clock: FixedClock(parse_time("2026-12-25T12:00:00Z").unwrap_or_default()),
        }
    }
}

impl Fake {
    pub fn paths(&self) -> Vec<String> {
        self.sent.iter().map(|(_, request)| request.path.clone()).collect()
    }

    pub fn answer(&mut self, id: u64, status: u16, body: &str) {
        if self.answered.contains(&id) || self.cancelled.contains(&id) {
            return;
        }
        self.answered.push(id);
        let result = if status < 400 {
            Ok(Payload::Bytes(body.as_bytes().to_vec()))
        } else {
            let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
            Err(Failure { status, message: value["error"].as_str().unwrap_or_default().to_owned() })
        };
        self.replies.push(Reply { id, result });
    }

    pub fn answer_last(&mut self, status: u16, body: &str) {
        if let Some((id, _)) = self.sent.last() {
            self.answer(*id, status, body);
        }
    }

    /// Requests nobody has answered yet.
    pub fn open(&self) -> Vec<(u64, Request)> {
        let closed = |id: &u64| self.answered.contains(id) || self.cancelled.contains(id);
        self.sent.iter().filter(|(id, _)| !closed(id)).cloned().collect()
    }
}

impl Platform for Fake {
    fn send(&mut self, id: u64, request: Request) {
        self.sent.push((id, request));
    }
    fn cancel(&mut self, id: u64) {
        self.cancelled.push(id);
    }
    fn replies(&mut self) -> Vec<Reply> {
        std::mem::take(&mut self.replies)
    }
    fn signals(&mut self) -> Vec<Signal> {
        std::mem::take(&mut self.signals)
    }
    fn clock(&self) -> &dyn Clock {
        &self.clock
    }
    fn reduced_motion(&self) -> bool {
        self.instant
    }
    fn navigated(&mut self) -> Option<String> {
        self.navigated.take()
    }
    fn show_address(&mut self, hash: &str, _title: &str) {
        self.address = hash.to_owned();
    }
    fn recall(&self, key: &str) -> Option<String> {
        self.memory.get(key).cloned()
    }
    fn remember(&mut self, key: &str, value: &str) {
        self.memory.insert(key.to_owned(), value.to_owned());
    }
    fn announce(&mut self, text: &str) {
        self.announced.push(text.to_owned());
    }
    fn pick_picture(&mut self) {}
    fn picked(&mut self) -> Option<PickedFile> {
        None
    }
}
