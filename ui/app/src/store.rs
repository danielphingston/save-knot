//! Keeps a local copy of the daemon's data and decides when to ask for more.
//!
//! The views say what they show on every frame. Nothing is requested while the
//! view is moving, each item is requested once, and live events say when a copy
//! is out of date. Reads only ever reach the local daemon: no amount of zooming
//! contacts Cloudflare R2.

use std::collections::{HashMap, HashSet, VecDeque};

use egui::TextureHandle;
use serde::de::DeserializeOwned;

use crate::command::{Command, Step};
use crate::format::progress;
use crate::library::FileTree;
use crate::model::{ActivityPage, BackupDetail, BackupSummary, Event, Game, GameDetail, Status};
use crate::platform::{Failure, Payload, Picture, Platform, Request, Signal};
use crate::tree::encode;

const PARALLEL: usize = 5;
const PARALLEL_COVERS: usize = 4;
/// Groups the burst of events one backup produces into a single refresh.
const EVENT_DELAY: f64 = 0.75;
/// Shared lists are not refreshed more often than this.
const SHARED_INTERVAL: f64 = 2.0;
/// A request the view no longer needs is dropped after this long.
const ABANDON_AFTER: f64 = 0.4;
const KEEP_DETAILS: usize = 24;
const KEEP_COVERS: usize = 480;
const KEEP_ART: usize = 4;
/// Games whose news is remembered for the wave around their icon.
const KEEP_NEWS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Status,
    Games,
    Ignored,
    Activity,
    Game(String),
    Backups(String),
    Backup {
        game: String,
        id: String,
    },
    /// A game's picture as an icon, and at full size.
    Cover(String),
    Art(String),
    Catalog(String),
}

impl Key {
    fn shared(&self) -> bool {
        matches!(self, Self::Status | Self::Games | Self::Ignored)
    }

    fn belongs_to(&self, id: &str) -> bool {
        match self {
            Self::Game(game) | Self::Backups(game) => game == id,
            _ => false,
        }
    }
}

#[derive(Default)]
struct Slot {
    loaded: bool,
    loaded_at: f64,
    /// Changed since it was requested. Read again no earlier than this time.
    stale: Option<f64>,
    loading: Option<u64>,
    failures: u32,
    failure: Option<Failure>,
    retry_at: f64,
    wanted_at: f64,
}

struct Job {
    command: Command,
    steps: VecDeque<Step>,
    current: &'static str,
    failures: Vec<String>,
    response: Vec<u8>,
}

/// How a command ended, with the last response or the reason it failed.
pub struct Outcome {
    pub command: Command,
    pub result: Result<Vec<u8>, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Connecting,
    Live,
    Lost,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncProgress {
    pub active: bool,
    pub phase: String,
    pub values: Option<(f64, f64)>,
}

pub struct FileList {
    pub detail: BackupDetail,
    pub tree: FileTree,
}

#[derive(Default)]
pub struct Store {
    pub status: Status,
    pub games: Vec<Game>,
    pub ignored: Vec<Game>,
    pub activity: ActivityPage,
    pub details: HashMap<String, GameDetail>,
    pub backups: HashMap<String, Vec<BackupSummary>>,
    pub files: HashMap<(String, String), FileList>,
    pub covers: HashMap<String, TextureHandle>,
    pub art: HashMap<String, TextureHandle>,
    /// The light each cover gives off.
    lights: HashMap<String, egui::Color32>,
    /// Games something just happened to, and when.
    pub news: Vec<(String, f64)>,
    pub catalog: HashMap<String, Vec<crate::model::CatalogChoice>>,
    pub progress: SyncProgress,
    pub link: Link,
    /// Something happened since the activity list was read.
    pub activity_changed: bool,
    /// Grows whenever data changes, so views know to arrange cards again.
    pub revision: u64,
    /// Whether a game is ignored, and where it is in its list.
    shelf: HashMap<String, (bool, usize)>,
    slots: HashMap<Key, Slot>,
    requests: HashMap<u64, Key>,
    jobs: HashMap<u64, Job>,
    wanted: Vec<(Key, bool)>,
    next_id: u64,
}

fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(bytes).map_err(|_| Failure {
        status: 0,
        message: "SaveKnot sent a response this page cannot read. Reload the page.".to_owned(),
    })
}

/// A list the daemon may send as null when it is empty.
fn read_list<T: DeserializeOwned>(bytes: &[u8]) -> Result<Vec<T>, Failure> {
    read::<Option<Vec<T>>>(bytes).map(Option::unwrap_or_default)
}

impl Store {
    /// Notes that a view is showing `key`. `urgent` skips the wait for the view
    /// to come to rest, for places the person asked to go to.
    pub fn want(&mut self, key: Key, urgent: bool) {
        match self.wanted.iter_mut().find(|(wanted, _)| *wanted == key) {
            Some((_, was)) => *was |= urgent,
            None => self.wanted.push((key, urgent)),
        }
    }

    pub fn loaded(&self, key: &Key) -> bool {
        self.slots.get(key).is_some_and(|slot| slot.loaded)
    }

    pub fn failure(&self, key: &Key) -> Option<&Failure> {
        self.slots.get(key).and_then(|slot| slot.failure.as_ref())
    }

    pub fn game(&self, id: &str) -> Option<&Game> {
        // Every body on screen asks for its game in every frame.
        if let Some((ignored, index)) = self.shelf.get(id)
            && let Some(game) = if *ignored { &self.ignored } else { &self.games }.get(*index)
            && game.id == id
        {
            return Some(game);
        }
        self.games.iter().chain(&self.ignored).find(|game| game.id == id)
    }

    pub fn game_name(&self, id: &str) -> String {
        match self.game(id) {
            Some(game) => game.display_name.clone(),
            None if id.is_empty() => String::new(),
            None => {
                let start = id.char_indices().rev().nth(7).map_or(0, |(index, _)| index);
                format!("Game {}", &id[start..])
            }
        }
    }

    /// The color a game is known by: from its cover, or its own.
    pub fn light(&self, id: &str) -> egui::Color32 {
        self.lights.get(id).copied().unwrap_or_else(|| crate::theme::game_colors(id).0)
    }

    pub fn backup(&self, game: &str, id: &str) -> Option<&BackupSummary> {
        self.backups.get(game)?.iter().find(|backup| backup.id == id)
    }

    pub fn file_list(&self, game: &str, id: &str) -> Option<&FileList> {
        self.files.get(&(game.to_owned(), id.to_owned()))
    }

    pub fn busy(&self, command: &Command) -> bool {
        self.jobs.values().any(|job| job.command == *command)
    }

    pub fn any_job(&self, matches: impl Fn(&Command) -> bool) -> bool {
        self.jobs.values().any(|job| matches(&job.command))
    }

    pub fn syncing(&self) -> bool {
        self.progress.active || self.status.sync_in_progress || self.any_job(|command| *command == Command::SyncAll)
    }

    pub fn run(&mut self, command: Command, platform: &mut dyn Platform) {
        if self.busy(&command) {
            return;
        }
        let steps = command.steps().into();
        let job = Job { command, steps, current: "", failures: Vec::new(), response: Vec::new() };
        self.next_step(job, platform);
    }

    fn next_step(&mut self, mut job: Job, platform: &mut dyn Platform) -> Option<Job> {
        let Some(step) = job.steps.pop_front() else {
            return Some(job);
        };
        job.current = step.label;
        self.next_id += 1;
        platform.send(self.next_id, step.request);
        self.jobs.insert(self.next_id, job);
        None
    }

    /// Reads replies and events, then sends what the views asked for.
    pub fn update(
        &mut self,
        now: f64,
        settled: bool,
        ctx: &egui::Context,
        platform: &mut dyn Platform,
    ) -> Vec<Outcome> {
        for signal in platform.signals() {
            self.signal(&signal, now);
        }
        let mut outcomes = Vec::new();
        for reply in platform.replies() {
            if let Some(key) = self.requests.remove(&reply.id) {
                let result = reply.result.and_then(|payload| self.accept(&key, payload, ctx));
                self.finish(key, result, now);
            } else if let Some(job) = self.jobs.remove(&reply.id)
                && let Some(done) = self.advance_job(job, reply.result, platform)
            {
                outcomes.push(self.complete(done, now));
            }
        }
        self.dispatch(now, settled, platform);
        self.evict();
        outcomes
    }

    fn advance_job(
        &mut self,
        mut job: Job,
        result: Result<Payload, Failure>,
        platform: &mut dyn Platform,
    ) -> Option<Job> {
        match result {
            Ok(Payload::Bytes(bytes)) => job.response = bytes,
            Ok(Payload::Picture(_)) => {}
            Err(failure) => {
                job.failures.push(if job.current.is_empty() {
                    failure.message
                } else {
                    format!("{}: {}", job.current, failure.message)
                });
                if !job.command.independent_steps() {
                    return Some(job);
                }
            }
        }
        self.next_step(job, platform)
    }

    fn complete(&mut self, job: Job, now: f64) -> Outcome {
        let mut result = if job.failures.is_empty() { Ok(job.response) } else { Err(job.failures.join("; ")) };
        match &job.command {
            Command::PickFolder(_) => {}
            Command::OlderActivity { offset, .. } => {
                if let Ok(bytes) = &result {
                    match read::<ActivityPage>(bytes) {
                        // A list read again meanwhile no longer continues here.
                        Ok(page) if *offset == self.activity.events.len() => {
                            self.activity.events.extend(page.events);
                            self.activity.total = page.total;
                            self.revision += 1;
                        }
                        Ok(_) => {}
                        Err(failure) => result = Err(failure.message),
                    }
                }
            }
            command => {
                for key in [Key::Status, Key::Games, Key::Ignored] {
                    self.outdate(&key, now);
                }
                if let Some(game) = command.game() {
                    self.outdate_game(game, now);
                    if matches!(command, Command::EditGame(_) | Command::RemovePicture { .. }) {
                        self.outdate(&Key::Cover(game.to_owned()), now);
                        self.outdate(&Key::Art(game.to_owned()), now);
                    }
                }
                if matches!(command, Command::RefreshR2 | Command::SyncAll) {
                    self.outdate_all_games(now);
                }
            }
        }
        Outcome { command: job.command, result }
    }

    /// Reads the activity list again from the newest event.
    pub fn refresh_activity(&mut self, now: f64) {
        self.activity_changed = false;
        self.outdate(&Key::Activity, now);
    }

    /// Reads everything on screen again, for example after an error.
    pub fn retry(&mut self, now: f64) {
        for slot in self.slots.values_mut() {
            slot.retry_at = now;
            slot.failure = None;
            if slot.loaded {
                slot.stale = Some(now);
            }
        }
    }

    fn outdate(&mut self, key: &Key, from: f64) {
        if let Some(slot) = self.slots.get_mut(key) {
            slot.stale = Some(slot.stale.map_or(from, |earlier| earlier.min(from)));
            // Something missing or refused may be fine now. An unreachable
            // daemon keeps its growing delay.
            if slot.retry_at.is_infinite() {
                slot.retry_at = 0.0;
            }
        }
    }

    fn outdate_game(&mut self, id: &str, from: f64) {
        let keys: Vec<Key> = self.slots.keys().filter(|key| key.belongs_to(id)).cloned().collect();
        for key in keys {
            self.outdate(&key, from);
        }
    }

    fn outdate_all_games(&mut self, from: f64) {
        let keys: Vec<Key> =
            self.slots.keys().filter(|key| matches!(key, Key::Game(_) | Key::Backups(_))).cloned().collect();
        for key in keys {
            self.outdate(&key, from);
        }
    }

    fn signal(&mut self, signal: &Signal, now: f64) {
        match signal {
            Signal::Lost => self.link = Link::Lost,
            Signal::Connected => {
                // Events may have been missed while the connection was down.
                self.progress = SyncProgress::default();
                for key in [Key::Status, Key::Games, Key::Ignored] {
                    if self.loaded(&key) {
                        self.outdate(&key, now);
                    }
                }
                if self.link == Link::Lost {
                    self.outdate_all_games(now);
                    self.activity_changed = true;
                }
                self.link = Link::Live;
            }
            Signal::Message(text) => {
                if let Ok(event) = serde_json::from_str::<Event>(text) {
                    self.event(&event, now);
                }
            }
        }
    }

    fn event(&mut self, event: &Event, now: f64) {
        match event.kind.as_str() {
            "sync.started" => {
                self.progress = SyncProgress { active: true, phase: "starting".to_owned(), values: None };
                return;
            }
            "sync.progress" => {
                let phase = event.data.get("phase").and_then(serde_json::Value::as_str).unwrap_or("starting");
                self.progress = SyncProgress {
                    active: true,
                    phase: phase.to_owned(),
                    values: progress(event.number("completed"), event.number("total")),
                };
                return;
            }
            "sync.completed" | "sync.unchanged" => {
                self.progress = SyncProgress::default();
                self.status.sync_in_progress = false;
            }
            _ => {}
        }
        let soon = now + EVENT_DELAY;
        match event.kind.as_str() {
            // Played, or its saves changed. The list holds the new time.
            "game.active" => {
                self.outdate(&Key::Games, soon);
                self.report(&event.game_id, now);
                return;
            }
            // Nothing changed except the time of the last sync.
            "sync.unchanged" => {
                self.outdate(&Key::Status, soon);
                return;
            }
            "sync.completed"
            | "snapshot.completed"
            | "snapshot.deleted"
            | "snapshot.retained"
            | "restore.completed"
            | "game.discovered"
            | "upload.completed"
            | "storage.reconcile.completed" => {
                self.outdate(&Key::Games, soon);
                self.outdate(&Key::Status, soon);
            }
            "upload.failed" | "storage.error" => self.outdate(&Key::Status, soon),
            "snapshot.started" | "restore.started" | "storage.reconcile.started" | "catalog.updated" => return,
            _ => {}
        }
        if event.kind == "storage.reconcile.completed" {
            self.outdate_all_games(soon);
        }
        if !event.game_id.is_empty() {
            self.outdate_game(&event.game_id, soon);
            if matches!(event.kind.as_str(), "snapshot.completed" | "upload.completed" | "restore.completed") {
                self.report(&event.game_id, now);
            }
        }
        self.activity_changed = true;
    }

    fn report(&mut self, game: &str, now: f64) {
        self.news.retain(|(known, _)| known != game);
        self.news.push((game.to_owned(), now));
        let old = self.news.len().saturating_sub(KEEP_NEWS);
        self.news.drain(..old);
    }

    fn accept(&mut self, key: &Key, payload: Payload, ctx: &egui::Context) -> Result<(), Failure> {
        let bytes = match (key, payload) {
            (Key::Cover(game) | Key::Art(game), Payload::Picture(picture)) => {
                if let Some(light) = crate::theme::light_of(&picture) {
                    self.lights.insert(game.clone(), light);
                }
                let texture = ctx.load_texture(format!("{key:?}"), picture, egui::TextureOptions::LINEAR);
                let shelf = if matches!(key, Key::Art(_)) { &mut self.art } else { &mut self.covers };
                shelf.insert(game.clone(), texture);
                return Ok(());
            }
            (_, Payload::Bytes(bytes)) => bytes,
            _ => return Ok(()),
        };
        self.revision += 1;
        match key {
            Key::Status => self.status = read(&bytes)?,
            Key::Games => self.games = read_list(&bytes)?,
            Key::Ignored => self.ignored = read_list(&bytes)?,
            Key::Activity => self.activity = read(&bytes)?,
            Key::Game(id) => {
                self.details.insert(id.clone(), read(&bytes)?);
            }
            Key::Backups(id) => {
                self.backups.insert(id.clone(), read_list(&bytes)?);
            }
            Key::Backup { game, id } => {
                let detail: BackupDetail = read(&bytes)?;
                let tree = FileTree::new(&detail);
                self.files.insert((game.clone(), id.clone()), FileList { detail, tree });
            }
            Key::Catalog(query) => {
                self.catalog.insert(query.clone(), read_list(&bytes)?);
            }
            Key::Cover(_) | Key::Art(_) => {}
        }
        if matches!(key, Key::Games | Key::Ignored) {
            let numbered = |ignored: bool, games: &[Game]| {
                games.iter().enumerate().map(|(index, game)| (game.id.clone(), (ignored, index))).collect::<Vec<_>>()
            };
            self.shelf = numbered(true, &self.ignored).into_iter().chain(numbered(false, &self.games)).collect();
        }
        Ok(())
    }

    fn finish(&mut self, key: Key, result: Result<(), Failure>, now: f64) {
        let slot = self.slots.entry(key).or_default();
        slot.loading = None;
        match result {
            Ok(()) => {
                slot.loaded = true;
                slot.loaded_at = now;
                slot.failure = None;
                slot.failures = 0;
            }
            Err(failure) => {
                slot.failures += 1;
                // A missing item stays missing until something changes it.
                slot.retry_at = if (400..500).contains(&failure.status) {
                    f64::INFINITY
                } else {
                    now + f64::from(2_u32.pow(slot.failures.min(6))).min(60.0)
                };
                slot.failure = Some(failure);
            }
        }
    }

    fn dispatch(&mut self, now: f64, settled: bool, platform: &mut dyn Platform) {
        let wanted = std::mem::take(&mut self.wanted);
        for (key, _) in &wanted {
            self.slots.entry(key.clone()).or_default().wanted_at = now;
        }
        // Drop requests for places that were only passed on the way.
        let abandoned: Vec<(u64, Key)> = self
            .requests
            .iter()
            .filter(|(_, key)| self.slots.get(key).is_some_and(|slot| now - slot.wanted_at > ABANDON_AFTER))
            .map(|(id, key)| (*id, key.clone()))
            .collect();
        for (id, key) in abandoned {
            platform.cancel(id);
            self.requests.remove(&id);
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.loading = None;
            }
        }
        for (key, urgent) in wanted {
            if self.requests.len() >= PARALLEL {
                break;
            }
            let picture = |key: &Key| matches!(key, Key::Cover(_) | Key::Art(_));
            let cover = picture(&key);
            let covers = self.requests.values().filter(|key| picture(key)).count();
            if (cover && covers >= PARALLEL_COVERS) || !(settled || urgent || key.shared()) || !self.due(&key, now) {
                continue;
            }
            self.next_id += 1;
            let id = self.next_id;
            platform.send(id, self.request(&key));
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.loading = Some(id);
                // A change from here on is not in the response.
                slot.stale = None;
            }
            self.requests.insert(id, key);
        }
    }

    fn due(&self, key: &Key, now: f64) -> bool {
        let Some(slot) = self.slots.get(key) else {
            return true;
        };
        if slot.loading.is_some() || now < slot.retry_at {
            return false;
        }
        match slot.stale {
            None => !slot.loaded || slot.failure.is_some(),
            Some(from) => now >= from && !(key.shared() && slot.loaded && now - slot.loaded_at < SHARED_INTERVAL),
        }
    }

    /// Seconds until something on screen may be due, so the page can sleep.
    pub fn next_due(&self, now: f64) -> Option<f64> {
        self.slots
            .values()
            .filter(|slot| slot.loading.is_none() && slot.wanted_at >= now)
            .filter_map(|slot| {
                let from = slot.stale.map(|from| from.max(slot.loaded_at + SHARED_INTERVAL));
                let retry = (slot.failure.is_some() && slot.retry_at.is_finite()).then_some(slot.retry_at);
                [from, retry].into_iter().flatten().reduce(f64::min)
            })
            .reduce(f64::min)
            .map(|at| (at - now).max(0.05))
    }

    fn request(&self, key: &Key) -> Request {
        let game = |id: &str, rest: &str| format!("/api/games/{}{rest}", encode(id));
        match key {
            Key::Status => Request::get("/api/status"),
            Key::Games => Request::get("/api/games"),
            Key::Ignored => Request::get("/api/games/ignored"),
            Key::Activity => Request::get("/api/activity?offset=0"),
            Key::Game(id) => Request::get(game(id, "")),
            Key::Backups(id) => Request::get(game(id, "/snapshots?view=summary")),
            Key::Backup { game: id, id: backup } => Request::get(game(id, &format!("/snapshots/{}", encode(backup)))),
            Key::Catalog(query) => Request::get(format!("/api/catalog?q={}", encode(query))),
            Key::Cover(id) | Key::Art(id) => {
                let image = self.game(id).map_or("", |game| game.image.as_str());
                let path = if image.starts_with("/artwork/") { image.to_owned() } else { game(id, "/cover") };
                let picture = if matches!(key, Key::Art(_)) { Picture::Full } else { Picture::Icon };
                Request { picture: Some(picture), ..Request::get(path) }
            }
        }
    }

    /// Forgets the details that have been off screen the longest.
    fn evict(&mut self) {
        let mut forget = |matches: fn(&Key) -> bool, keep: usize| {
            let mut held: Vec<(f64, Key)> = self
                .slots
                .iter()
                .filter(|(key, slot)| matches(key) && slot.loading.is_none())
                .map(|(key, slot)| (slot.wanted_at, key.clone()))
                .collect();
            if held.len() <= keep {
                return HashSet::new();
            }
            held.sort_by(|a, b| b.0.total_cmp(&a.0));
            let dropped: HashSet<Key> = held.drain(keep..).map(|(_, key)| key).collect();
            self.slots.retain(|key, _| !dropped.contains(key));
            dropped
        };
        let details = forget(|key| matches!(key, Key::Backup { .. }), KEEP_DETAILS);
        let covers = forget(|key| matches!(key, Key::Cover(_)), KEEP_COVERS);
        let art = forget(|key| matches!(key, Key::Art(_)), KEEP_ART);
        let catalog = forget(|key| matches!(key, Key::Catalog(_)), KEEP_DETAILS);
        for key in details.into_iter().chain(covers).chain(art).chain(catalog) {
            match key {
                Key::Backup { game, id } => drop(self.files.remove(&(game, id))),
                Key::Cover(game) => drop(self.covers.remove(&game)),
                Key::Art(game) => drop(self.art.remove(&game)),
                Key::Catalog(query) => drop(self.catalog.remove(&query)),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    struct Bench {
        store: Store,
        fake: Fake,
        ctx: egui::Context,
        now: f64,
    }

    impl Bench {
        fn new() -> Self {
            Self { store: Store::default(), fake: Fake::default(), ctx: egui::Context::default(), now: 10.0 }
        }

        /// One frame that shows `keys`.
        fn frame(&mut self, keys: &[Key], settled: bool) -> Vec<Outcome> {
            for key in keys {
                self.store.want(key.clone(), false);
            }
            self.now += 0.016;
            self.store.update(self.now, settled, &self.ctx, &mut self.fake)
        }

        fn load(&mut self, key: &Key, body: &str) {
            self.frame(std::slice::from_ref(key), true);
            self.fake.answer_last(200, body);
            self.frame(std::slice::from_ref(key), true);
        }
    }

    fn backups(id: &str) -> Key {
        Key::Backups(id.to_owned())
    }

    #[test]
    fn nothing_is_requested_while_the_view_moves() {
        let mut bench = Bench::new();
        for _ in 0..100 {
            bench.frame(&[backups("a")], false);
        }
        assert!(bench.fake.sent.is_empty());
        for _ in 0..100 {
            bench.frame(&[backups("a")], true);
        }
        assert_eq!(bench.fake.paths(), ["/api/games/a/snapshots?view=summary"]);
    }

    #[test]
    fn a_copy_is_reused_until_an_event_changes_it() {
        let mut bench = Bench::new();
        bench.load(&backups("a"), "[]");
        bench.load(&backups("b"), "[]");
        for _ in 0..200 {
            bench.frame(&[backups("a"), backups("b")], true);
        }
        assert_eq!(bench.fake.sent.len(), 2);
        // Three events about one game lead to one refresh of that game.
        for kind in ["snapshot.completed", "upload.completed", "snapshot.retained"] {
            bench.fake.signals.push(Signal::Message(format!(r#"{{"type":"{kind}","gameId":"a"}}"#)));
        }
        for _ in 0..200 {
            bench.frame(&[backups("a"), backups("b")], true);
        }
        assert_eq!(bench.fake.paths()[2..], ["/api/games/a/snapshots?view=summary"]);
    }

    #[test]
    fn only_a_few_requests_run_at_once() {
        let mut bench = Bench::new();
        let covers: Vec<Key> = (0..40).map(|index| Key::Cover(index.to_string())).collect();
        bench.frame(&covers, true);
        assert_eq!(bench.fake.sent.len(), PARALLEL_COVERS);
        let details: Vec<Key> = (0..40).map(|index| backups(&index.to_string())).collect();
        bench.frame(&[details, covers].concat(), true);
        assert_eq!(bench.fake.sent.len(), PARALLEL);
    }

    #[test]
    fn requests_for_places_left_behind_are_cancelled() {
        let mut bench = Bench::new();
        bench.frame(&[backups("a")], true);
        for _ in 0..40 {
            bench.frame(&[], true);
        }
        assert_eq!(bench.fake.cancelled.len(), 1);
        bench.frame(&[backups("a")], true);
        assert_eq!(bench.fake.sent.len(), 2);
    }

    #[test]
    fn failures_back_off_and_missing_items_are_not_retried() {
        let mut bench = Bench::new();
        bench.frame(&[backups("a")], true);
        for _ in 0..60 * 60 {
            bench.fake.answer_last(503, r#"{"error":"busy"}"#);
            bench.frame(&[backups("a")], true);
        }
        assert!((3..8).contains(&bench.fake.sent.len()), "{} requests in a minute", bench.fake.sent.len());
        let mut bench = Bench::new();
        bench.frame(&[backups("gone")], true);
        bench.fake.answer_last(404, r#"{"error":"game not found"}"#);
        for _ in 0..600 {
            bench.frame(&[backups("gone")], true);
        }
        assert_eq!(bench.fake.sent.len(), 1);
        assert_eq!(bench.store.failure(&backups("gone")).map(|failure| failure.status), Some(404));
    }

    #[test]
    fn a_change_during_a_request_is_read_again() {
        let mut bench = Bench::new();
        bench.frame(&[backups("a")], true);
        bench.fake.signals.push(Signal::Message(r#"{"type":"snapshot.completed","gameId":"a"}"#.to_owned()));
        bench.frame(&[backups("a")], true);
        bench.fake.answer_last(200, "[]");
        for _ in 0..100 {
            bench.frame(&[backups("a")], true);
        }
        assert_eq!(bench.fake.sent.len(), 2);
    }

    #[test]
    fn playing_a_game_only_refreshes_the_list() {
        let mut bench = Bench::new();
        let shown = [Key::Games, backups("a")];
        bench.frame(&shown, true);
        for (id, _) in bench.fake.open() {
            bench.fake.answer(id, 200, "[]");
        }
        bench.frame(&shown, true);
        bench.fake.signals.push(Signal::Message(r#"{"type":"game.active","gameId":"a"}"#.to_owned()));
        for _ in 0..300 {
            bench.frame(&shown, true);
        }
        let paths: Vec<&str> = bench.fake.sent.iter().skip(2).map(|(_, request)| request.path.as_str()).collect();
        assert_eq!(paths, ["/api/games"]);
        assert_eq!(bench.store.news.len(), 1);
        assert!(!bench.store.activity_changed, "playing is not an entry in Activity");
    }

    #[test]
    fn a_steady_stream_of_events_cannot_flood_the_daemon() {
        let mut bench = Bench::new();
        let shown = [Key::Status, Key::Games];
        for _ in 0..60 * 20 {
            bench.fake.signals.push(Signal::Message(r#"{"type":"upload.completed","gameId":"a"}"#.to_owned()));
            bench.frame(&shown, true);
            for (id, request) in bench.fake.open() {
                bench.fake.answer(id, 200, if request.path == "/api/games" { "null" } else { "{}" });
            }
        }
        assert!(bench.fake.sent.len() <= 2 * 11, "{} requests in 20 seconds", bench.fake.sent.len());
    }

    #[test]
    fn commands_run_once_and_refresh_what_they_changed() {
        let mut bench = Bench::new();
        bench.load(&Key::Games, "[]");
        bench.load(&backups("a"), "[]");
        let command = Command::Backup { game: "a".to_owned() };
        bench.store.run(command.clone(), &mut bench.fake);
        bench.store.run(command.clone(), &mut bench.fake);
        assert!(bench.store.busy(&command));
        assert_eq!(bench.fake.sent.len(), 3);
        bench.fake.answer_last(200, "{}");
        let outcomes = bench.frame(&[backups("a")], true);
        assert!(outcomes[0].result.is_ok() && !bench.store.busy(&command));
        assert_eq!(bench.fake.paths().last().unwrap(), "/api/games/a/snapshots?view=summary");
    }

    #[test]
    fn a_failed_step_stops_an_edit_but_not_device_settings() {
        let mut bench = Bench::new();
        let edit = crate::command::GameEdit { game: "a".to_owned(), ..Default::default() };
        bench.store.run(Command::EditGame(Box::new(edit)), &mut bench.fake);
        bench.fake.answer_last(400, r#"{"error":"name required"}"#);
        let outcomes = bench.frame(&[], true);
        assert_eq!(outcomes[0].result, Err("details: name required".to_owned()));
        assert_eq!(bench.fake.sent.len(), 1);

        bench.store.run(Command::SaveDevice { form: Default::default(), rescan: false }, &mut bench.fake);
        for _ in 0..3 {
            bench.fake.answer_last(400, r#"{"error":"no"}"#);
            bench.frame(&[], true);
        }
        assert_eq!(bench.fake.sent.len(), 4);
    }

    #[test]
    fn sync_progress_follows_events_and_resets_after_a_reconnect() {
        let mut bench = Bench::new();
        let message = |text: &str| Signal::Message(text.to_owned());
        bench
            .fake
            .signals
            .push(message(r#"{"type":"sync.progress","data":{"phase":"uploading","completed":2,"total":5}}"#));
        bench.frame(&[], true);
        assert_eq!(bench.store.progress.values, Some((2.0, 5.0)));
        assert!(bench.store.syncing() && !bench.store.activity_changed);
        bench.fake.signals.push(Signal::Lost);
        bench.fake.signals.push(Signal::Connected);
        bench.frame(&[], true);
        assert!(!bench.store.syncing());
        bench.fake.signals.push(message("not json"));
        bench.fake.signals.push(message(r#"{"type":"sync.started"}"#));
        bench.fake.signals.push(message(r#"{"type":"sync.unchanged"}"#));
        bench.frame(&[], true);
        assert!(!bench.store.syncing());
    }

    #[test]
    fn older_activity_continues_the_same_list() {
        let mut bench = Bench::new();
        bench.load(&Key::Activity, r#"{"events":[{"type":"a"}],"total":2,"until":"t"}"#);
        let command = Command::OlderActivity { offset: 1, until: "t".to_owned() };
        bench.store.run(command, &mut bench.fake);
        assert_eq!(bench.fake.paths().last().unwrap(), "/api/activity?offset=1&until=t");
        bench.fake.answer_last(200, r#"{"events":[{"type":"b"}],"total":2,"until":"t"}"#);
        bench.frame(&[], true);
        assert_eq!(bench.store.activity.events.len(), 2);
    }

    #[test]
    fn names_fall_back_to_the_end_of_the_identifier() {
        let store = Store::default();
        assert_eq!(store.game_name("abcdefghijkl"), "Game efghijkl");
        assert_eq!(store.game_name("é"), "Game é");
        assert_eq!(store.game_name(""), "");
    }
}
