//! Drives the whole interface the way a person would, with a recorded browser
//! and a small pretend daemon.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2, pos2, vec2};
use serde_json::{Value, json};

use crate::app::App;
use crate::fake::Fake;
use crate::layout::View;
use crate::platform::{Method, Signal};
use crate::tree::{Node, Place};

struct Screen {
    ctx: egui::Context,
    app: App,
    fake: Fake,
    size: Vec2,
    now: f64,
    pointer: Pos2,
    texts: Vec<(String, Rect)>,
    games: Vec<Value>,
    backups: usize,
}

fn game(index: usize) -> Value {
    json!({ "id": format!("g{index}"), "displayName": format!("Game {index}"), "enabled": true, "syncEnabled": true,
        "availableSources": 1, "sourceCount": 1, "snapshotCount": 3, "storedSize": 4096,
        "lastBackup": "2026-12-25T09:00:00Z", "image": "https://cdn.steamstatic.com/a.jpg" })
}

impl Screen {
    fn new(address: &str, size: Vec2) -> Self {
        let ctx = egui::Context::default();
        let fake = Fake::default();
        let app = App::new(&ctx, address, &fake);
        let games = (0..9).map(game).collect();
        Self { ctx, app, fake, size, now: 1.0, pointer: Pos2::ZERO, texts: Vec::new(), games, backups: 3 }
    }

    fn desktop(address: &str) -> Self {
        let mut screen = Self::new(address, vec2(1400.0, 840.0));
        screen.rest();
        screen
    }

    fn response(&self, path: &str) -> (u16, Value) {
        let parts: Vec<&str> = path.split(['/', '?']).skip(1).collect();
        let body = match parts.as_slice() {
            ["api", "status"] => {
                json!({ "deviceId": "d", "r2Configured": true, "r2State": "verified", "localBackupDir": "/b", "retentionKeep": 50 })
            }
            ["api", "games"] => json!(self.games),
            ["api", "games", "ignored"] => {
                json!([{ "id": "old", "displayName": "Old Game", "store": "custom", "snapshotCount": 2 }])
            }
            ["api", "activity", ..] => json!({ "total": 60, "until": "t", "events": (0..50).map(|index| json!({
                "type": "snapshot.completed", "gameId": "g1", "timestamp": format!("2026-12-24T10:{index:02}:00Z") })).collect::<Vec<_>>() }),
            ["api", "games", _, "cover"] => return (404, json!({ "error": "no cover" })),
            ["api", "games", _, "snapshots", id] if !id.starts_with("view=") => {
                json!({ "id": id, "restorable": true, "files": [
                { "path": "profile/slot-1.sav", "location": "/s", "state": "changed", "hash": "ab", "size": 10 },
                { "path": "profile/slot-2.sav", "location": "/s", "state": "unchanged", "hash": "cd", "size": 10 },
                { "path": "options.json", "location": "/s", "state": "added", "hash": "ef", "size": 10 } ] })
            }
            ["api", "games", _, "snapshots", _] => json!(
                (0..self.backups)
                    .map(|index| json!({
                "id": format!("b{index}"), "createdAt": format!("2026-12-{:02}T10:00:00Z", 24 - index), "fileCount": 3,
                "originalSize": 30, "remoteState": "synced", "changed": 1 }))
                    .collect::<Vec<_>>()
            ),
            ["api", "games", id] => json!({ "game": self.games.iter().find(|game| game["id"] == **id),
                "paths": [{ "id": "p", "source": "custom", "resolved": "/s", "enabled": true, "hasFiles": true }] }),
            _ => json!({}),
        };
        (200, body)
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.now += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.now),
            predicted_dt: 1.0 / 60.0,
            events,
            ..RawInput::default()
        };
        let (app, fake) = (&mut self.app, &mut self.fake);
        let mut output = self.ctx.run_ui(input, |ui| app.ui(ui, fake));
        output.textures_delta.clear();
        self.texts.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, clipped.clip_rect, &mut self.texts);
        }
        for (id, request) in self.fake.open() {
            let (status, body) = self.response(&request.path);
            self.fake.answer(id, status, &body.to_string());
        }
    }

    /// Lets every animation and request finish.
    fn rest(&mut self) {
        for _ in 0..200 {
            self.frame(Vec::new());
        }
    }

    fn sees(&self, text: &str) -> bool {
        self.texts.iter().any(|(shown, _)| shown.contains(text))
    }

    fn place_of(&self, text: &str) -> Pos2 {
        let found = self.texts.iter().rev().find(|(shown, _)| shown == text);
        let shown = || self.texts.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join(" | ");
        found.unwrap_or_else(|| panic!("{text:?} is not on screen: {}", shown())).1.center()
    }

    fn point(&mut self, at: Pos2) {
        self.pointer = at;
        self.frame(vec![Event::PointerMoved(at)]);
    }

    fn click(&mut self, text: &str) {
        let at = self.place_of(text);
        self.point(at);
        for pressed in [true, false] {
            let event =
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            self.frame(vec![event]);
        }
        self.rest();
    }

    fn press(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    /// Turns the wheel, a few frames per notch. Positive goes deeper.
    fn wheel(&mut self, notches: i32) {
        for _ in 0..notches.abs() {
            self.frame(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, 100.0 * notches.signum() as f32),
                modifiers: Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            }]);
            for _ in 0..3 {
                self.frame(Vec::new());
            }
        }
    }

    fn changes(&self) -> Vec<String> {
        let changing = self.fake.sent.iter().filter(|(_, request)| request.method != Method::Get);
        changing.map(|(_, request)| format!("{:?} {}", request.method, request.path)).collect()
    }
}

fn collect(shape: &egui::Shape, clip: Rect, texts: &mut Vec<(String, Rect)>) {
    match shape {
        egui::Shape::Text(text) => {
            let rect = text.visual_bounding_rect();
            if rect.intersects(clip) && text.opacity_factor > 0.05 {
                texts.push((text.galley.job.text.clone(), rect));
            }
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, clip, texts)),
        _ => {}
    }
}

#[test]
fn scrolling_reaches_every_level_and_reads_only_what_it_shows() {
    let mut screen = Screen::desktop("#/games");
    let start = screen.fake.sent.len();
    screen.point(screen.place_of("Game 4"));
    screen.rest();
    let covers = |screen: &Screen| screen.fake.paths().iter().filter(|path| path.ends_with("/cover")).count();

    // One continuous scroll: library, game, backup, folder, file.
    let mut levels = vec![screen.app.camera.path().len()];
    for _ in 0..9 {
        screen.wheel(6);
        let moving = screen.fake.sent.len();
        for _ in 0..3 {
            screen.wheel(1);
        }
        assert!(screen.fake.sent.len() <= moving + 1, "requests were sent while the view was moving");
        screen.rest();
        levels.push(screen.app.camera.path().len());
    }
    assert!(levels.windows(2).all(|pair| pair[1] - pair[0] <= 1), "a level was skipped: {levels:?}");
    assert!(screen.app.camera.path().len() >= 5, "{:?}", screen.app.camera.path());

    let details: Vec<String> =
        screen.fake.paths()[start..].iter().filter(|path| !path.ends_with("/cover")).cloned().collect();
    assert_eq!(details.len(), 3, "one game, its backups and one file list: {details:?}");
    assert!(covers(&screen) <= 9);

    // Everything seen once is remembered on the way out and back in.
    let before = screen.fake.sent.len();
    screen.wheel(-60);
    screen.rest();
    assert_eq!(screen.app.camera.path(), [Node::Home]);
    let known = |path: &String| path.ends_with("/cover") || path.starts_with("/api/activity");
    assert!(screen.fake.paths()[before..].iter().all(known), "{:?}", &screen.fake.paths()[before..]);
    assert!(screen.changes().is_empty(), "zooming changed something: {:?}", screen.changes());
}

#[test]
fn resting_at_any_depth_sends_nothing() {
    let mut screen = Screen::desktop("#/games/g2/b1");
    let before = screen.fake.sent.len();
    for _ in 0..60 * 30 {
        screen.frame(Vec::new());
    }
    assert_eq!(screen.fake.sent.len(), before);
}

#[test]
fn clicks_open_cards_and_escape_goes_back() {
    let mut screen = Screen::desktop("");
    screen.click("Game 2");
    assert_eq!(screen.app.camera.current(), &Node::Game("g2".to_owned()));
    assert_eq!(screen.fake.address, "#/games/g2");
    assert!(screen.sees("Back up now") && screen.sees("Save files found"));
    screen.press(Key::Escape);
    screen.rest();
    assert_eq!(screen.app.camera.current(), &Node::Place(Place::Library));
    assert_eq!(screen.fake.address, "#/games");
}

#[test]
fn arrow_keys_and_enter_work_without_a_mouse() {
    let mut screen = Screen::desktop("#/games");
    screen.press(Key::ArrowRight);
    screen.press(Key::ArrowDown);
    screen.rest();
    screen.press(Key::Enter);
    screen.rest();
    assert!(matches!(screen.app.camera.current(), Node::Game(_)), "{:?}", screen.app.camera.current());
    assert!(screen.fake.announced.last().is_some_and(|text| text.starts_with("Game ")), "{:?}", screen.fake.announced);
}

#[test]
fn restoring_asks_first_and_then_runs_once() {
    let mut screen = Screen::desktop("#/games/g1/b0");
    screen.click("Restore this version");
    assert!(screen.sees("Restore this version?"));
    screen.click("Cancel");
    assert!(screen.changes().is_empty());
    screen.click("Restore this version");
    screen.press(Key::Escape);
    screen.rest();
    assert!(!screen.sees("Restore this version?") && screen.changes().is_empty());
    assert_eq!(screen.app.camera.path().len(), 4, "Escape closed the dialog, not the page behind it");
    screen.click("Restore this version");
    screen.click("Restore version");
    assert_eq!(screen.changes(), ["Post /api/games/g1/restore/b0"]);
}

#[test]
fn deleting_the_open_backup_returns_to_its_game() {
    let mut screen = Screen::desktop("#/games/g1/b2");
    screen.click("Delete backup");
    screen.backups = 2;
    let action = screen.texts.iter().filter(|(text, _)| text == "Delete backup").count();
    assert_eq!(action, 2, "the page and the dialog both name the action");
    screen.click("Delete backup");
    assert_eq!(screen.changes(), ["Delete /api/games/g1/snapshots/b2?remote=true"]);
    screen.rest();
    assert_eq!(screen.app.camera.current(), &Node::Game("g1".to_owned()));
}

#[test]
fn linked_files_are_reached_through_their_folders() {
    let screen = Screen::desktop("#/games/g3/b0/profile%2Fslot-2.sav");
    let path = screen.app.camera.path();
    assert!(
        matches!(path, [.., Node::Folder { path: folder, .. }, Node::File { path: file, .. }]
        if folder == "profile" && file == "profile/slot-2.sav"),
        "{path:?}"
    );
}

#[test]
fn unknown_places_lead_back_to_the_library() {
    let mut screen = Screen::desktop("#/games/gone");
    assert_eq!(screen.app.camera.current(), &Node::Place(Place::Library));
    // A game that disappears while it is open closes too.
    screen.click("Game 5");
    screen.games.remove(5);
    screen.fake.signals.push(Signal::Message(r#"{"type":"game.discovered"}"#.to_owned()));
    screen.rest();
    screen.rest();
    assert_eq!(screen.app.camera.current(), &Node::Place(Place::Library));
}

#[test]
fn search_opens_the_first_match() {
    let mut screen = Screen::desktop("#/activity");
    screen.press(Key::Slash);
    screen.frame(Vec::new());
    screen.frame(vec![Event::Text("game 7".to_owned())]);
    screen.press(Key::Enter);
    screen.rest();
    assert_eq!(screen.app.camera.current(), &Node::Game("g7".to_owned()));
}

#[test]
fn every_place_draws_in_every_arrangement_and_size() {
    for size in [vec2(1400.0, 840.0), vec2(390.0, 760.0), vec2(820.0, 420.0), vec2(120.0, 90.0)] {
        for address in [
            "#/home",
            "#/games",
            "#/games/g1",
            "#/games/g1/b1",
            "#/activity",
            "#/settings",
            "#/settings/r2",
            "#/settings/find",
            "#/ignored",
        ] {
            let mut screen = Screen::new(address, size);
            for _ in 0..70 {
                screen.frame(Vec::new());
            }
            for _ in View::ALL {
                screen.press(Key::V);
                screen.point((size / 2.0).to_pos2());
                screen.wheel(5);
                screen.wheel(-5);
            }
            assert!(!screen.texts.is_empty(), "{address} at {size:?} is blank");
        }
    }
}

#[test]
fn settings_are_saved_only_after_a_change() {
    let mut screen = Screen::desktop("#/settings");
    screen.click("Save schedule");
    assert!(screen.changes().is_empty());
    screen.click("Look for new games on a schedule");
    screen.click("Save schedule");
    assert_eq!(screen.changes(), ["Put /api/settings/automation"]);
}

#[test]
fn dragging_moves_the_view_while_zoomed_in() {
    let mut screen = Screen::desktop("#/games");
    screen.point(screen.place_of("Game 4"));
    screen.wheel(4);
    screen.rest();
    let before = screen.place_of("Game 4");
    let from = pos2(700.0, 300.0);
    screen.point(from);
    let button = |pressed, pos| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    screen.frame(vec![button(true, from)]);
    for step in 1..=10 {
        screen.point(from + vec2(6.0 * step as f32, 0.0));
    }
    screen.frame(vec![button(false, from + vec2(60.0, 0.0))]);
    screen.rest();
    let after = screen.place_of("Game 4");
    assert!((after.x - before.x - 60.0).abs() < 12.0, "{before:?} to {after:?}");
    assert_eq!(screen.app.camera.path().len(), 2, "a drag must not open a card");
}
