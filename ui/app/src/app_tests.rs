//! Drives the whole interface the way a person would, with a recorded browser
//! and a small pretend daemon.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2, pos2, vec2};
use serde_json::{Value, json};

use crate::app::App;
use crate::fake::Fake;
use crate::platform::{Method, Signal};
use crate::tree::Node;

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

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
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
        self.click_at(self.place_of(text));
    }

    fn click_at(&mut self, at: Pos2) {
        self.point(at);
        for pressed in [true, false] {
            self.frame(vec![button(at, pressed)]);
        }
        self.rest();
    }

    /// Drags without a flick at the end.
    fn drag(&mut self, from: Pos2, by: Vec2) {
        self.point(from);
        self.frame(vec![button(from, true)]);
        for step in 1..=12 {
            self.point(from + by * (step as f32 / 12.0));
        }
        for _ in 0..3 {
            self.point(from + by);
        }
        self.frame(vec![button(from + by, false)]);
    }

    /// The middle of the body with this name under it.
    fn icon_of(&self, name: &str) -> Pos2 {
        let below = self.place_of(name);
        let hits = self.app.hits.iter().map(|hit| hit.center);
        hits.min_by(|a, b| a.distance(below).total_cmp(&b.distance(below))).unwrap()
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

/// The names of the games on screen, wherever they have turned to.
fn games_on_screen(screen: &Screen) -> Vec<String> {
    screen.texts.iter().filter(|(text, _)| text.starts_with("Game ")).map(|(text, _)| text.clone()).collect()
}

#[test]
fn games_and_settings_orbit_the_center() {
    let mut screen = Screen::desktop("");
    for name in
        ["Activity", "Cloudflare R2", "Schedule", "Storage", "Appearance", "Find games", "Ignored games", "9 games"]
    {
        assert!(screen.sees(name), "{name} is missing");
    }
    assert_eq!(games_on_screen(&screen).len(), 9);
    let before = ["Game 3", "Activity"].map(|name| screen.place_of(name));
    for _ in 0..120 {
        screen.frame(Vec::new());
    }
    for (name, before) in ["Game 3", "Activity"].into_iter().zip(before) {
        let moved = screen.place_of(name).distance(before);
        assert!((4.0..120.0).contains(&moved), "{name} moved {moved} in two seconds");
    }
}

#[test]
fn orbits_hold_still_under_the_pointer_and_when_stopped() {
    let mut screen = Screen::desktop("");
    screen.point(screen.icon_of("Game 3"));
    screen.rest();
    let held = screen.place_of("Game 5");
    screen.rest();
    assert!(screen.place_of("Game 5").distance(held) < 0.5);
    screen.point(pos2(5.0, 300.0));
    screen.rest();
    assert!(screen.place_of("Game 5").distance(held) > 2.0, "they go on once the pointer leaves");
    screen.press(Key::Space);
    screen.rest();
    let stopped = screen.place_of("Game 5");
    screen.rest();
    assert!(screen.place_of("Game 5").distance(stopped) < 0.5);
    assert_eq!(screen.fake.memory.get("saveknot.spin").map(String::as_str), Some("off"));
}

#[test]
fn unwatched_orbits_come_to_rest() {
    let mut screen = Screen::desktop("");
    screen.point(pos2(5.0, 300.0));
    for _ in 0..60 * 95 {
        screen.frame(Vec::new());
    }
    let before = screen.place_of("Game 1");
    screen.rest();
    assert!(screen.place_of("Game 1").distance(before) < 0.1);
}

#[test]
fn scrolling_reaches_every_level_and_reads_only_what_it_shows() {
    let mut screen = Screen::desktop("");
    let start = screen.fake.sent.len();
    screen.point(screen.icon_of("Game 4"));
    screen.rest();
    // One continuous scroll: orbits, game, backup, folder, file.
    let mut levels = vec![screen.app.camera.path().len()];
    for _ in 0..14 {
        screen.wheel(4);
        let moving = screen.fake.sent.len();
        for _ in 0..3 {
            screen.wheel(1);
        }
        assert!(screen.fake.sent.len() <= moving + 1, "requests were sent while the view was moving");
        screen.rest();
        levels.push(screen.app.camera.path().len());
        // Inside a page the wheel enlarges it, so aim for what orbits it.
        if let Some(hit) = screen
            .app
            .hits
            .iter()
            .find(|hit| matches!(hit.node, Node::Backup { .. } | Node::Folder { .. } | Node::File { .. }))
        {
            let at = hit.center;
            screen.point(at);
        }
    }
    assert!(levels.windows(2).all(|pair| pair[1] - pair[0] <= 1), "a level was skipped: {levels:?}");
    assert!(screen.app.camera.path().len() >= 4, "{:?}", screen.app.camera.path());
    let details: Vec<String> =
        screen.fake.paths()[start..].iter().filter(|path| !path.ends_with("/cover")).cloned().collect();
    assert_eq!(details.len(), 3, "one game, its backups and one file list: {details:?}");

    // Everything seen once is remembered on the way out.
    let before = screen.fake.sent.len();
    for _ in 0..12 {
        screen.wheel(-8);
        screen.rest();
    }
    assert_eq!(screen.app.camera.path(), [Node::Home]);
    assert!(
        screen.fake.paths()[before..].iter().all(|path| path.ends_with("/cover")),
        "{:?}",
        &screen.fake.paths()[before..]
    );
    assert!(screen.changes().is_empty(), "zooming changed something: {:?}", screen.changes());
}

#[test]
fn details_appear_one_after_another_while_zooming_in() {
    let mut screen = Screen::desktop("");
    screen.point(screen.icon_of("Game 4"));
    screen.rest();
    let count = |screen: &Screen| {
        screen.texts.iter().filter(|(_, rect)| rect.center().distance(screen.pointer) < 260.0).count()
    };
    let marks = ["Watching", "Last backup", "Back up now", "Customize"];
    let mut seen = Vec::new();
    for _ in 0..40 {
        screen.wheel(1);
        for mark in marks {
            if !seen.contains(&mark) && screen.sees(mark) {
                seen.push(mark);
            }
        }
    }
    assert_eq!(seen.last(), Some(&"Customize"), "{seen:?}");
    assert_eq!(seen.len(), marks.len(), "{seen:?}, {} texts", count(&screen));
}

#[test]
fn a_huge_library_shows_names_only_where_they_fit() {
    let mut screen = Screen::new("", vec2(1400.0, 840.0));
    screen.games = (0..900).map(game).collect();
    screen.rest();
    let names = games_on_screen(&screen);
    assert!((6..60).contains(&names.len()), "{} names", names.len());
    assert!(screen.app.hits.len() > 900, "every game can be pointed at");
    let smallest = screen.app.hits.iter().map(|hit| hit.radius).fold(f32::MAX, f32::min);
    assert!(smallest < 6.0);
    // Pointing at a speck tells what it is, and a click flies there.
    let speck = screen.app.hits.iter().find(|hit| hit.node == Node::Game("g890".to_owned())).unwrap().center;
    screen.point(speck);
    screen.rest();
    assert!(screen.sees("Game 890"));
    let covers = screen.fake.paths().iter().filter(|path| path.ends_with("/cover")).count();
    assert!(covers < 400, "{covers} pictures for icons too small to show them");
    screen.click_at(speck);
    assert_eq!(screen.app.camera.current(), &Node::Game("g890".to_owned()));
}

#[test]
fn searching_brings_matches_to_the_center() {
    let mut screen = Screen::new("", vec2(1400.0, 840.0));
    screen.games = (0..300).map(game).collect();
    screen.rest();
    assert!(!screen.sees("Game 277"));
    screen.press(Key::Slash);
    screen.frame(Vec::new());
    screen.frame(vec![Event::Text("game 277".to_owned())]);
    screen.rest();
    assert!(screen.sees("Game 277") && screen.sees("1 of 300  Clear"));
    screen.press(Key::Enter);
    screen.rest();
    assert_eq!(screen.app.camera.current(), &Node::Game("g277".to_owned()));
}

#[test]
fn a_health_chip_brings_those_games_to_the_center() {
    let mut screen = Screen::desktop("");
    screen.games[6]["availableSources"] = json!(0);
    screen.fake.signals.push(Signal::Message(r#"{"type":"game.discovered"}"#.to_owned()));
    screen.rest();
    screen.click("1 needs a save location");
    assert!(screen.sees("1 of 9  Clear"));
    let radius = |screen: &Screen, id: &str| {
        screen.app.hits.iter().find(|hit| hit.node == Node::Game(id.to_owned())).unwrap().radius
    };
    assert!(radius(&screen, "g6") > radius(&screen, "g5") * 4.0);
}

#[test]
fn resting_at_any_depth_sends_nothing() {
    let mut screen = Screen::desktop("#/games/g2/b1");
    screen.rest();
    let before = screen.fake.sent.len();
    for _ in 0..60 * 30 {
        screen.frame(Vec::new());
    }
    assert_eq!(screen.fake.sent.len(), before);
}

#[test]
fn clicks_fly_to_a_game_and_escape_goes_back() {
    let mut screen = Screen::desktop("");
    screen.click_at(screen.icon_of("Game 2"));
    assert_eq!(screen.app.camera.current(), &Node::Game("g2".to_owned()));
    assert_eq!(screen.fake.address, "#/games/g2");
    assert!(screen.sees("Back up now") && screen.sees("Save locations"));
    screen.click_at(screen.icon_of("Save locations"));
    assert!(screen.sees("Save files found"));
    assert_eq!(screen.fake.address, "#/games/g2/locations");
    screen.press(Key::Escape);
    screen.rest();
    screen.press(Key::Escape);
    screen.rest();
    assert_eq!(screen.app.camera.current(), &Node::Home);
    assert_eq!(screen.fake.address, "#/games");
}

#[test]
fn arrow_keys_and_enter_work_without_a_mouse() {
    let mut screen = Screen::desktop("#/games");
    // Games are closest to the center.
    screen.press(Key::ArrowRight);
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
    assert_eq!(screen.app.camera.path().len(), 3, "Escape closed the dialog, not the page behind it");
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
fn unknown_places_lead_back_to_the_orbits() {
    let mut screen = Screen::desktop("#/games/gone");
    assert_eq!(screen.app.camera.current(), &Node::Home);
    // A game that disappears while it is open closes too.
    screen.click_at(screen.icon_of("Game 5"));
    screen.games.remove(5);
    screen.fake.signals.push(Signal::Message(r#"{"type":"game.discovered"}"#.to_owned()));
    screen.rest();
    screen.rest();
    assert_eq!(screen.app.camera.current(), &Node::Home);
}

#[test]
fn every_place_draws_in_every_size() {
    let addresses = [
        "#/games",
        "#/library",
        "#/games/g1",
        "#/games/g1/locations",
        "#/games/g1/skipped",
        "#/games/g1/b1",
        "#/games/g1/b1/options.json",
        "#/activity",
        "#/settings/r2",
        "#/settings/schedule",
        "#/settings/storage",
        "#/settings/appearance",
        "#/settings/find",
        "#/ignored",
    ];
    for size in [vec2(1400.0, 840.0), vec2(390.0, 760.0), vec2(820.0, 420.0), vec2(120.0, 90.0)] {
        for address in addresses {
            let mut screen = Screen::new(address, size);
            screen.rest();
            screen.point((size / 2.0).to_pos2());
            screen.wheel(5);
            screen.wheel(-9);
            assert!(!screen.texts.is_empty(), "{address} at {size:?} is blank");
        }
    }
}

#[test]
fn page_keys_go_around_the_same_orbit() {
    let mut screen = Screen::desktop("#/games/g4");
    let mut seen = vec![screen.app.camera.current().clone()];
    for _ in 0..8 {
        screen.press(Key::PageDown);
        screen.rest();
        seen.push(screen.app.camera.current().clone());
    }
    assert!(seen.iter().all(|node| matches!(node, Node::Game(_))), "{seen:?}");
    assert_eq!(seen.iter().collect::<std::collections::HashSet<_>>().len(), 9);
}

#[test]
fn settings_are_saved_only_after_a_change() {
    let mut screen = Screen::desktop("#/settings/schedule");
    screen.click("Save schedule");
    assert!(screen.changes().is_empty());
    screen.click("Look for new games on a schedule");
    screen.click("Save schedule");
    assert_eq!(screen.changes(), ["Put /api/settings/automation"]);
}

#[test]
fn dragging_turns_the_orbits_and_moves_a_zoomed_view() {
    let mut screen = Screen::desktop("");
    let node = Node::Game("g4".to_owned());
    let at = |screen: &Screen| screen.app.hits.iter().find(|hit| hit.node == node).unwrap().center;
    let from = at(&screen);
    let middle = pos2(700.0, 428.0);
    let across = (from - middle).normalized().rot90() * 60.0;
    screen.drag(from, across);
    let turned = at(&screen) - from;
    assert!(turned.dot(across.normalized()) > 35.0, "{turned:?} after dragging {across:?}");
    assert_eq!(screen.app.camera.path().len(), 1, "a drag must not open anything");

    screen.rest();
    screen.point(at(&screen));
    screen.rest();
    screen.wheel(4);
    screen.rest();
    let before = at(&screen);
    screen.drag(pos2(300.0, 300.0), vec2(60.0, 0.0));
    let moved = at(&screen) - before;
    assert!((moved - vec2(60.0, 0.0)).length() < 14.0, "{moved:?}");
}

#[test]
#[ignore = "prints how long a frame takes; run it with --release --ignored --nocapture"]
fn frame_time() {
    for count in [30, 400, 2000, 10_000] {
        let mut screen = Screen::new("", vec2(1920.0, 1080.0));
        screen.games = (0..count).map(game).collect();
        screen.rest();
        let start = std::time::Instant::now();
        screen.rest();
        println!("{count} games: {:?} per frame", start.elapsed() / 200);
    }
}
