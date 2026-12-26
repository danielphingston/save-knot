//! Connects the interface to the browser: requests, live events, the address
//! bar, storage and pictures.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{Clamped, JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, Blob, CanvasRenderingContext2d, Event, EventSource, FormData, HtmlCanvasElement, HtmlInputElement,
    ImageBitmap, MediaQueryList, MessageEvent, RequestCache, RequestInit, Response, Window,
};

use crate::format::{Clock, LocalTime};
use crate::platform::{Body, Failure, Method, Payload, PickedFile, Picture, Platform, Reply, Request, Signal};

/// Pictures are decoded no larger than they are drawn.
const ICON_SIDE: f64 = 144.0;
const PICTURE_SIDE: f64 = 640.0;

#[derive(Default)]
struct Inbox {
    replies: Vec<Reply>,
    signals: Vec<Signal>,
    navigated: bool,
    picked: Option<PickedFile>,
}

type SharedInbox = Rc<RefCell<Inbox>>;

pub struct Browser {
    ctx: egui::Context,
    window: Window,
    inbox: SharedInbox,
    running: HashMap<u64, AbortController>,
    clock: BrowserClock,
    motion: Option<MediaQueryList>,
    address: String,
    live: Rc<Live>,
}

fn text_of(value: &JsValue) -> String {
    value
        .dyn_ref::<js_sys::Error>()
        .map(|error| String::from(error.message()))
        .or_else(|| value.as_string())
        .unwrap_or_else(|| "Unexpected browser error".to_owned())
}

/// Runs `handler` for every event, for as long as the page is open.
fn listen(target: &web_sys::EventTarget, name: &str, handler: impl FnMut(Event) + 'static) {
    let closure = Closure::<dyn FnMut(Event)>::new(handler);
    if target.add_event_listener_with_callback(name, closure.as_ref().unchecked_ref()).is_ok() {
        closure.forget();
    }
}

impl Browser {
    pub fn new(ctx: egui::Context) -> Option<Self> {
        let window = web_sys::window()?;
        let document = window.document()?;
        let inbox = SharedInbox::default();
        {
            let (inbox, ctx) = (inbox.clone(), ctx.clone());
            listen(&window, "hashchange", move |_| {
                inbox.borrow_mut().navigated = true;
                ctx.request_repaint();
            });
        }
        let live = Rc::new(Live { inbox: inbox.clone(), ctx: ctx.clone(), source: RefCell::new(None) });
        live.follow(document.hidden());
        for (target, name) in [
            (document.clone().unchecked_into::<web_sys::EventTarget>(), "visibilitychange"),
            (window.clone().unchecked_into(), "pageshow"),
        ] {
            let (live, document) = (live.clone(), document.clone());
            listen(&target, name, move |_| live.follow(document.hidden()));
        }
        {
            let live = live.clone();
            listen(&window, "pagehide", move |_| live.follow(true));
        }
        let address = window.location().hash().unwrap_or_default();
        Some(Self {
            motion: window.match_media("(prefers-reduced-motion: reduce)").ok().flatten(),
            ctx,
            window,
            inbox,
            running: HashMap::new(),
            clock: BrowserClock::new(),
            address,
            live,
        })
    }

    pub fn address(&self) -> &str {
        &self.address
    }
}

/// The one connection for live events. It closes while the page is hidden, so
/// a forgotten tab costs nothing.
struct Live {
    inbox: SharedInbox,
    ctx: egui::Context,
    source: RefCell<Option<Connection>>,
}

struct Connection {
    source: EventSource,
    _open: Closure<dyn FnMut()>,
    _error: Closure<dyn FnMut()>,
    _message: Closure<dyn FnMut(MessageEvent)>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.source.set_onopen(None);
        self.source.set_onerror(None);
        self.source.set_onmessage(None);
        self.source.close();
    }
}

impl Live {
    fn follow(&self, hidden: bool) {
        let mut slot = self.source.borrow_mut();
        if hidden {
            if slot.take().is_some() {
                self.inbox.borrow_mut().signals.push(Signal::Lost);
            }
        } else if slot.is_none() {
            *slot = self.connect();
        }
    }

    fn connect(&self) -> Option<Connection> {
        let source = EventSource::new("/api/events?live=true").ok()?;
        let push = |signal: Signal| {
            let (inbox, ctx) = (self.inbox.clone(), self.ctx.clone());
            move || {
                inbox.borrow_mut().signals.push(signal.clone());
                ctx.request_repaint();
            }
        };
        let open = Closure::<dyn FnMut()>::new(push(Signal::Connected));
        let error = Closure::<dyn FnMut()>::new(push(Signal::Lost));
        let (inbox, ctx) = (self.inbox.clone(), self.ctx.clone());
        let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            if let Some(text) = event.data().as_string() {
                inbox.borrow_mut().signals.push(Signal::Message(text));
                ctx.request_repaint();
            }
        });
        source.set_onopen(Some(open.as_ref().unchecked_ref()));
        source.set_onerror(Some(error.as_ref().unchecked_ref()));
        source.set_onmessage(Some(message.as_ref().unchecked_ref()));
        Some(Connection { source, _open: open, _error: error, _message: message })
    }
}

fn prepare(request: &Request, controller: Option<&AbortController>) -> Result<web_sys::Request, JsValue> {
    let init = RequestInit::new();
    init.set_method(match request.method {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DELETE",
    });
    // Pictures may come from the browser's cache after a quick check.
    init.set_cache(if request.picture.is_some() { RequestCache::NoCache } else { RequestCache::NoStore });
    if let Some(controller) = controller {
        init.set_signal(Some(&controller.signal()));
    }
    match &request.body {
        Body::None => {}
        Body::Json(text) => init.set_body(&JsValue::from_str(text)),
        Body::Picture(file) => {
            let options = web_sys::BlobPropertyBag::new();
            options.set_type(&file.mime);
            let parts = Array::of1(&Uint8Array::from(file.bytes.as_slice()));
            let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
            let form = FormData::new()?;
            form.set_with_blob_and_filename("image", &blob, &file.name)?;
            init.set_body(&form);
        }
    }
    let prepared = web_sys::Request::new_with_str_and_init(&request.path, &init)?;
    if matches!(request.body, Body::Json(_)) {
        prepared.headers().set("Content-Type", "application/json")?;
    }
    Ok(prepared)
}

async fn fetch(window: Window, request: Request, controller: Option<AbortController>) -> Result<Payload, Failure> {
    let unreachable = |_| Failure { status: 0, message: "SaveKnot is not responding. Is it still running?".to_owned() };
    let prepared =
        prepare(&request, controller.as_ref()).map_err(|error| Failure { status: 0, message: text_of(&error) })?;
    let response = JsFuture::from(window.fetch_with_request(&prepared)).await.map_err(unreachable)?;
    let response: Response = response.unchecked_into();
    let status = response.status();
    if let Some(picture) = request.picture.filter(|_| response.ok()) {
        let broken = |_| Failure { status: 415, message: "The picture could not be read.".to_owned() };
        return decode(&window, &response, picture).await.map(Payload::Picture).map_err(broken);
    }
    let body = response.array_buffer().map_err(unreachable)?;
    let bytes = Uint8Array::new(&JsFuture::from(body).await.map_err(unreachable)?).to_vec();
    if response.ok() {
        return Ok(Payload::Bytes(bytes));
    }
    let message = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|value| value["error"].as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("The request failed ({status})."));
    Err(Failure { status, message })
}

async fn decode(window: &Window, response: &Response, picture: Picture) -> Result<egui::ColorImage, JsValue> {
    let blob: Blob = JsFuture::from(response.blob()?).await?.unchecked_into();
    let bitmap: ImageBitmap = JsFuture::from(window.create_image_bitmap_with_blob(&blob)?).await?.unchecked_into();
    let (width, height) = (f64::from(bitmap.width()), f64::from(bitmap.height()));
    // An icon covers its square, and what sticks out is cut off.
    let (scale, size) = match picture {
        Picture::Icon => (ICON_SIDE / width.min(height).max(1.0), [ICON_SIDE as usize; 2]),
        Picture::Full => {
            let scale = (PICTURE_SIDE / width.max(height)).min(1.0);
            (scale, [(width * scale).max(1.0) as usize, (height * scale).max(1.0) as usize])
        }
    };
    let (drawn_width, drawn_height) = (width * scale, height * scale);
    let document = window.document().ok_or("no document")?;
    let canvas: HtmlCanvasElement = document.create_element("canvas")?.unchecked_into();
    canvas.set_width(size[0] as u32);
    canvas.set_height(size[1] as u32);
    let context: CanvasRenderingContext2d = canvas.get_context("2d")?.ok_or("no 2d canvas")?.unchecked_into();
    let (width, height) = (size[0] as f64, size[1] as f64);
    let (left, top) = match picture {
        Picture::Icon => ((width - drawn_width) / 2.0, (height - drawn_height) / 2.0),
        Picture::Full => (0.0, 0.0),
    };
    context.draw_image_with_image_bitmap_and_dw_and_dh(&bitmap, left, top, drawn_width, drawn_height)?;
    bitmap.close();
    let Clamped(pixels) = context.get_image_data(0.0, 0.0, width, height)?.data();
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, &pixels))
}

async fn read_file(input: &HtmlInputElement) -> Option<PickedFile> {
    let file = input.files()?.get(0)?;
    let buffer = JsFuture::from(file.array_buffer()).await.ok()?;
    Some(PickedFile { name: file.name(), mime: file.type_(), bytes: Uint8Array::new(&buffer).to_vec() })
}

impl Platform for Browser {
    fn send(&mut self, id: u64, request: Request) {
        let controller = AbortController::new().ok();
        if let Some(controller) = &controller {
            self.running.insert(id, controller.clone());
        }
        let (window, inbox, ctx) = (self.window.clone(), self.inbox.clone(), self.ctx.clone());
        spawn_local(async move {
            let result = fetch(window, request, controller).await;
            inbox.borrow_mut().replies.push(Reply { id, result });
            ctx.request_repaint();
        });
    }

    fn cancel(&mut self, id: u64) {
        if let Some(controller) = self.running.remove(&id) {
            controller.abort();
        }
    }

    fn replies(&mut self) -> Vec<Reply> {
        let replies = std::mem::take(&mut self.inbox.borrow_mut().replies);
        for reply in &replies {
            self.running.remove(&reply.id);
        }
        replies
    }

    fn signals(&mut self) -> Vec<Signal> {
        std::mem::take(&mut self.inbox.borrow_mut().signals)
    }

    fn clock(&self) -> &dyn Clock {
        &self.clock
    }

    fn reduced_motion(&self) -> bool {
        self.motion.as_ref().is_some_and(MediaQueryList::matches)
    }

    fn navigated(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.inbox.borrow_mut().navigated) {
            return None;
        }
        self.address = self.window.location().hash().unwrap_or_default();
        Some(self.address.clone())
    }

    fn show_address(&mut self, hash: &str, title: &str) {
        if let Some(document) = self.window.document() {
            document.set_title(&if title == "SaveKnot" { title.to_owned() } else { format!("{title} · SaveKnot") });
        }
        if hash == self.address {
            return;
        }
        if let Ok(history) = self.window.history() {
            // The first address only completes what was typed.
            let result = if self.address.is_empty() {
                history.replace_state_with_url(&JsValue::NULL, "", Some(hash))
            } else {
                history.push_state_with_url(&JsValue::NULL, "", Some(hash))
            };
            if result.is_ok() {
                self.address = hash.to_owned();
            }
        }
    }

    fn recall(&self, key: &str) -> Option<String> {
        self.window.local_storage().ok()??.get_item(key).ok()?
    }

    fn remember(&mut self, key: &str, value: &str) {
        // Blocked or full storage only means the choice lasts until a reload.
        if let Ok(Some(storage)) = self.window.local_storage() {
            let _ = storage.set_item(key, value);
        }
    }

    fn announce(&mut self, text: &str) {
        let element = self.window.document().and_then(|document| document.get_element_by_id("announcer"));
        if let Some(element) = element {
            element.set_text_content(Some(text));
        }
    }

    fn pick_picture(&mut self) {
        let Some(document) = self.window.document() else { return };
        let Ok(element) = document.create_element("input") else { return };
        let input: HtmlInputElement = element.unchecked_into();
        input.set_type("file");
        input.set_accept("image/png,image/jpeg,image/gif,image/webp");
        let (inbox, ctx, source) = (self.inbox.clone(), self.ctx.clone(), input.clone());
        listen(&input, "change", move |_| {
            let (inbox, ctx, source) = (inbox.clone(), ctx.clone(), source.clone());
            spawn_local(async move {
                inbox.borrow_mut().picked = read_file(&source).await;
                ctx.request_repaint();
            });
        });
        input.click();
    }

    fn picked(&mut self) -> Option<PickedFile> {
        self.inbox.borrow_mut().picked.take()
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.live.follow(true);
    }
}

/// The viewer's time zone and clock style.
struct BrowserClock {
    twelve_hour: bool,
}

impl BrowserClock {
    fn new() -> Self {
        let options = Object::new();
        let _ = Reflect::set(&options, &"hour".into(), &"numeric".into());
        let format = js_sys::Intl::DateTimeFormat::new(&Array::new(), &options);
        let resolved = format.resolved_options();
        let twelve_hour = Reflect::get(&resolved, &"hour12".into()).ok().and_then(|value| value.as_bool());
        Self { twelve_hour: twelve_hour.unwrap_or(false) }
    }
}

impl Clock for BrowserClock {
    fn now_ms(&self) -> i64 {
        js_sys::Date::now() as i64
    }

    fn local(&self, ms: i64) -> LocalTime {
        let date = js_sys::Date::new(&JsValue::from_f64(ms as f64));
        LocalTime {
            year: date.get_full_year() as i32,
            month: date.get_month() + 1,
            day: date.get_date(),
            hour: date.get_hours(),
            minute: date.get_minutes(),
        }
    }

    fn twelve_hour(&self) -> bool {
        self.twelve_hour
    }
}
