//! Everything the interface needs from its surroundings. The browser provides
//! it in production and a recorder provides it in tests.

use crate::format::Clock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedFile {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    None,
    Json(String),
    /// Sent as the "image" field of a form upload.
    Picture(PickedFile),
}

/// How large a picture has to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// A small square from its middle, for a body in orbit.
    Icon,
    Full,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub path: String,
    pub body: Body,
    /// Decode the response as a picture instead of returning its bytes.
    pub picture: Option<Picture>,
}

impl Request {
    pub fn get(path: impl Into<String>) -> Self {
        Self { method: Method::Get, path: path.into(), body: Body::None, picture: None }
    }

    pub fn json(method: Method, path: impl Into<String>, body: &serde_json::Value) -> Self {
        Self { method, path: path.into(), body: Body::Json(body.to_string()), picture: None }
    }

    /// A request whose address says it all.
    pub fn bare(method: Method, path: impl Into<String>) -> Self {
        Self::json(method, path, &serde_json::json!({}))
    }
}

#[derive(Clone, Debug)]
pub enum Payload {
    Bytes(Vec<u8>),
    Picture(egui::ColorImage),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failure {
    /// HTTP status, or 0 when SaveKnot could not be reached.
    pub status: u16,
    pub message: String,
}

pub struct Reply {
    pub id: u64,
    pub result: Result<Payload, Failure>,
}

/// News from the live event connection.
#[derive(Clone, Debug, PartialEq)]
pub enum Signal {
    Connected,
    Lost,
    Message(String),
}

pub trait Platform {
    fn send(&mut self, id: u64, request: Request);
    fn cancel(&mut self, id: u64);
    fn replies(&mut self) -> Vec<Reply>;
    fn signals(&mut self) -> Vec<Signal>;
    fn clock(&self) -> &dyn Clock;
    fn reduced_motion(&self) -> bool;
    /// An address the person navigated to since the last call.
    fn navigated(&mut self) -> Option<String>;
    fn show_address(&mut self, hash: &str, title: &str);
    fn recall(&self, key: &str) -> Option<String>;
    fn remember(&mut self, key: &str, value: &str);
    /// Tells assistive technology what just happened.
    fn announce(&mut self, text: &str);
    fn pick_picture(&mut self);
    fn picked(&mut self) -> Option<PickedFile>;
}
