//! What each body and page says. No drawing happens here, so the words and the
//! rules behind every button can be tested on their own.

use crate::command::{Command, FolderFor};
use crate::format::{self, Clock, activity, bytes, count, date_time, is_failure, month_name, relative};
use crate::icon::Icon;
use crate::library::{Choice, Health};
use crate::model::{BackupSummary, FileState, Game, SaveLocation};
use crate::store::{Key, Link, Store};
use crate::theme::Tone;
use crate::tree::{self, Node, Place};

/// The few words that go with a body in orbit. More of them appear as it grows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub title: String,
    /// The shortest useful name, for crowded orbits.
    pub brief: String,
    pub status: String,
    pub tone: Tone,
    pub facts: Vec<(String, String)>,
    pub note: String,
}

/// What a body looks like.
#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    /// The center of everything.
    Mark,
    /// A game: its picture, or its initials until there is one.
    Game {
        id: String,
        initials: String,
        picture: bool,
    },
    Icon(Icon),
    /// One or two short lines, such as a day and a month.
    Text(String, String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weight {
    Primary,
    #[default]
    Plain,
    Danger,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Confirm { title: String, text: String, action: String, command: Command },
    AddGame { name: String, path: String },
    AddLocation { game: String, path: String },
    AddExclusion { game: String, pattern: String },
    EditGame(Box<crate::command::GameEdit>),
    Keys,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Run(Command),
    Go(Vec<Node>),
    Open(Dialog),
    EditGame(String),
    Filter(Filter, Choice),
    RefreshActivity,
    Retry,
    Accent(crate::theme::Accent),
    /// Whether the orbits turn by themselves.
    Spin(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Watched,
    Pending,
    Backups,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: String,
    pub weight: Weight,
    pub act: Act,
    pub enabled: bool,
    pub hint: String,
}

impl Button {
    pub fn new(label: impl Into<String>, act: Act) -> Self {
        Self { label: label.into(), weight: Weight::Plain, act, enabled: true, hint: String::new() }
    }

    pub fn weight(mut self, weight: Weight) -> Self {
        self.weight = weight;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

#[allow(clippy::large_enum_variant, reason = "rows are few and rebuilt every frame")]
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Kicker(String),
    Status(Tone, String),
    Text(String),
    Warning(String),
    Fact(String, String),
    Buttons(Vec<Button>),
    Heading(String, Option<Button>),
    Item {
        title: String,
        detail: String,
        tone: Tone,
        buttons: Vec<Button>,
    },
    Progress {
        label: String,
        values: Option<(f64, f64)>,
    },
    Filter {
        filter: Filter,
        yes: &'static str,
        no: &'static str,
    },
    Accents,
    Spin,
    /// How much new data each recent backup stored, oldest first.
    History(Vec<u64>),
}

fn fact(label: &str, value: impl Into<String>) -> Row {
    Row::Fact(label.to_owned(), value.into())
}

pub fn title(store: &Store, clock: &dyn Clock, node: &Node) -> String {
    match node {
        Node::Home => "SaveKnot".to_owned(),
        Node::Place(place) => place.title().to_owned(),
        Node::Game(id) | Node::Ignored(id) => store.game_name(id),
        Node::Locations(_) => "Save locations".to_owned(),
        Node::Skipped(_) => "Skipped files".to_owned(),
        Node::Backup { game, id } => match store.backup(game, id) {
            Some(backup) => date_time(clock, Some(&backup.created_at)),
            None => "Backup".to_owned(),
        },
        Node::Folder { path, .. } => path.clone(),
        Node::File { path, .. } => path.rsplit('/').next().unwrap_or(path).to_owned(),
        Node::Event(index) => match store.activity.events.get(*index) {
            Some(event) => activity(event, &store.game_name(&event.game_id)).0,
            None => "Activity".to_owned(),
        },
        Node::OlderEvents => "Older activity".to_owned(),
    }
}

/// The breadcrumb leaves out what the step before already says.
pub fn crumb(store: &Store, clock: &dyn Clock, node: &Node, parent: Option<&Node>) -> String {
    match (node, parent) {
        (Node::Folder { path, .. }, Some(Node::Folder { path: outer, .. })) => {
            path.strip_prefix(outer.as_str()).unwrap_or(path).trim_start_matches('/').to_owned()
        }
        _ => title(store, clock, node),
    }
}

/// Data a page needs before it is complete.
pub fn needs(node: &Node) -> Vec<Key> {
    match node {
        Node::Place(Place::Activity) | Node::Event(_) => vec![Key::Activity],
        Node::Game(id) => vec![Key::Game(id.clone()), Key::Backups(id.clone())],
        Node::Locations(id) | Node::Skipped(id) => vec![Key::Game(id.clone())],
        Node::Backup { game, id } | Node::Folder { game, backup: id, .. } | Node::File { game, backup: id, .. } => {
            vec![Key::Backups(game.clone()), Key::Backup { game: game.clone(), id: id.clone() }]
        }
        _ => Vec::new(),
    }
}

/// The data that decides which children a node has.
pub fn children_key(node: &Node) -> Option<Key> {
    match node {
        Node::Home => Some(Key::Games),
        Node::Place(Place::Ignored) => Some(Key::Ignored),
        Node::Place(Place::Activity) => Some(Key::Activity),
        Node::Game(id) => Some(Key::Backups(id.clone())),
        Node::Backup { game, id } | Node::Folder { game, backup: id, .. } => {
            Some(Key::Backup { game: game.clone(), id: id.clone() })
        }
        _ => None,
    }
}

fn sync_label(store: &Store, game: &Game) -> String {
    let pending = game.pending_snapshot_count;
    match (store.status.r2_configured, game.sync_enabled) {
        (false, false) => "Remote sync off".to_owned(),
        (false, true) if pending > 0 => format!("{pending} waiting for R2"),
        (false, true) => "No R2 connected".to_owned(),
        (true, false) => "Sync off".to_owned(),
        (true, true) if pending > 0 => format!("{pending} pending"),
        (true, true) => "Up to date".to_owned(),
    }
}

fn missing_saves(game: &Game) -> &'static str {
    if game.source_count == 0 { "No save locations found" } else { "No save files found" }
}

pub fn health_tone(health: Health) -> Tone {
    match health {
        Health::NoSaves => Tone::Warn,
        Health::Pending => Tone::Accent,
        Health::Watching => Tone::Good,
        Health::Manual => Tone::Quiet,
    }
}

/// When a game was last active, and how that is known.
fn last_active(clock: &dyn Clock, game: &Game) -> Option<String> {
    let at = game.active_at()?;
    let what = if game.played_at() == Some(at) { "Played" } else { "Saved" };
    Some(format!("{what} {}", format::ago(clock, at)))
}

fn game_card(store: &Store, clock: &dyn Clock, game: &Game) -> Card {
    let health = Health::of(game, store.status.r2_configured);
    let tone = health_tone(health);
    let status = match health {
        Health::NoSaves => format!("{} · open to fix", missing_saves(game)),
        _ => health.label().to_owned(),
    };
    // What a healthy game says about itself is when it was last played.
    let status = match (health, last_active(clock, game)) {
        (Health::Watching | Health::Manual, Some(active)) => active,
        _ => status,
    };
    Card {
        title: game.display_name.clone(),
        status,
        tone,
        facts: vec![
            ("Last backup".to_owned(), relative(clock, game.last_backup.as_deref())),
            ("Backups".to_owned(), format!("{} · {}", game.snapshot_count, bytes(game.stored_size))),
            ("Cloud".to_owned(), sync_label(store, game)),
        ],
        note: game.notes.clone(),
        ..Card::default()
    }
}

/// Up to two letters that stand for a name.
fn initials(name: &str) -> String {
    let mut words = name.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty());
    let first = words.next().and_then(|word| word.chars().next());
    let last = words.next_back().and_then(|word| word.chars().next());
    first.into_iter().chain(last).flat_map(char::to_uppercase).collect()
}

/// The ending of a file name, such as "sav".
fn ending(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && !end.is_empty() => end.chars().take(4).collect(),
        _ => "file".to_owned(),
    }
}

pub fn face(store: &Store, clock: &dyn Clock, node: &Node) -> Face {
    let day = |time: &str| match format::time_of(Some(time)).map(|ms| clock.local(ms)) {
        Some(time) => Face::Text(time.day.to_string(), month_name(time.month).to_uppercase()),
        None => Face::Icon(Icon::Save),
    };
    match node {
        Node::Home | Node::Place(Place::Library) => Face::Mark,
        Node::Place(place) => Face::Icon(match place {
            Place::Library | Place::Activity => Icon::Activity,
            Place::Cloud => Icon::Cloud,
            Place::Schedule => Icon::Clock,
            Place::Storage => Icon::Drive,
            Place::Look => Icon::Palette,
            Place::Discovery => Icon::Radar,
            Place::Ignored => Icon::Archive,
        }),
        Node::Game(id) | Node::Ignored(id) => Face::Game {
            id: id.clone(),
            initials: initials(&store.game_name(id)),
            picture: store.game(id).is_some_and(|game| !game.image.is_empty()),
        },
        Node::Locations(_) | Node::Folder { .. } => Face::Icon(Icon::Folder),
        Node::Skipped(_) => Face::Icon(Icon::Skip),
        Node::Backup { game, id } => {
            store.backup(game, id).map_or(Face::Icon(Icon::Save), |backup| day(&backup.created_at))
        }
        Node::File { path, .. } => Face::Text(ending(path), String::new()),
        Node::Event(index) => {
            let Some(event) = store.activity.events.get(*index) else { return Face::Icon(Icon::Activity) };
            Face::Icon(match event.kind.split('.').next().unwrap_or_default() {
                _ if is_failure(event) => Icon::Alert,
                "snapshot" => Icon::Save,
                "restore" => Icon::Restore,
                "upload" | "storage" => Icon::Cloud,
                "sync" => Icon::Sync,
                "game" | "discovery" | "catalog" => Icon::Radar,
                _ => Icon::Activity,
            })
        }
        Node::OlderEvents => Face::Text("…".to_owned(), String::new()),
    }
}

/// How much of a game's history is in R2, from 0 to 1.
pub fn uploaded(store: &Store, game: &str) -> f32 {
    match store.game(game) {
        Some(game) if store.status.r2_configured && game.sync_enabled && game.snapshot_count > 0 => {
            1.0 - (game.pending_snapshot_count as f32 / game.snapshot_count as f32).min(1.0)
        }
        _ => 1.0,
    }
}

fn changes(backup: &BackupSummary) -> String {
    if backup.first {
        return "First backup".to_owned();
    }
    let parts: Vec<String> = [(backup.changed, "changed"), (backup.added, "new"), (backup.removed, "removed")]
        .into_iter()
        .filter(|(amount, _)| *amount > 0)
        .map(|(amount, word)| format!("{amount} {word}"))
        .collect();
    if parts.is_empty() { "No file changes".to_owned() } else { parts.join(", ") }
}

fn place_of(backup: &BackupSummary) -> &'static str {
    if backup.synced() { "In R2 and on this device" } else { "On this device" }
}

fn file_state(state: FileState) -> (&'static str, Tone) {
    match state {
        FileState::Added => ("New", Tone::Good),
        FileState::Changed => ("Changed", Tone::Accent),
        FileState::Unchanged => ("Unchanged", Tone::Quiet),
        FileState::Removed => ("Removed since the backup before", Tone::Bad),
    }
}

fn place_card(store: &Store, clock: &dyn Clock, place: Place) -> Card {
    let mut card = Card { title: place.title().to_owned(), tone: Tone::Accent, ..Card::default() };
    match place {
        Place::Library => {
            card.status = count(store.games.len() as u64, "game");
            card.facts = vec![("Backups".to_owned(), total_backups(store).to_string())];
        }
        Place::Activity => {
            card.status = "The last 30 days on this device".to_owned();
        }
        Place::Cloud => {
            let (tone, status) = cloud_state(store);
            card.tone = tone;
            card.status = status;
            if !store.status.r2_configured {
                card.facts = vec![("Copies".to_owned(), "Connect a bucket to add them".to_owned())];
            } else {
                card.facts = vec![
                    ("Bucket".to_owned(), store.status.r2.bucket.clone()),
                    ("Last synced".to_owned(), relative(clock, store.status.r2_last_synced.as_deref())),
                ];
            }
        }
        Place::Schedule => {
            let automation = &store.status.automation;
            let every = |on: bool, minutes: u32| if on { format!("Every {minutes} min") } else { "Off".to_owned() };
            let sync = every(automation.periodic_sync_enabled, automation.sync_interval_minutes);
            let scan = every(automation.periodic_discovery_enabled, automation.discovery_interval_minutes);
            card.status = format!("Sync: {}", sync.to_lowercase());
            card.facts = vec![("New game scan".to_owned(), scan)];
        }
        Place::Storage => {
            card.status = format!("Keeps {} backups per game", store.status.retention_keep);
            card.facts = vec![("Backups in".to_owned(), store.status.local_backup_dir.clone())];
        }
        Place::Look => card.status = "Color and motion".to_owned(),
        Place::Discovery => {
            let last = store.status.diagnostics.discovery.last_run.as_deref();
            card.status = format!("Last scan {}", relative(clock, last));
            card.facts = vec![
                ("Game catalog".to_owned(), catalog_text(store)),
                ("Matched to save folders".to_owned(), store.status.diagnostics.discovery.catalog_matched.to_string()),
            ];
        }
        Place::Ignored => {
            card.tone = Tone::Quiet;
            card.status = count(store.ignored.len() as u64, "game");
        }
    }
    card
}

pub fn card(store: &Store, clock: &dyn Clock, node: &Node) -> Card {
    let title = title(store, clock, node);
    match node {
        Node::Home => Card { title, ..Card::default() },
        Node::Place(place) => place_card(store, clock, *place),
        Node::Game(id) => store.game(id).map_or_else(Card::default, |game| game_card(store, clock, game)),
        Node::Ignored(id) => {
            let Some(game) = store.game(id) else { return Card { title, ..Card::default() } };
            let kind = if game.store == "custom" { "Removed custom game" } else { "Ignored discovered game" };
            Card {
                title,
                status: kind.to_owned(),
                facts: vec![("Kept".to_owned(), count(u64::from(game.snapshot_count), "backup"))],
                ..Card::default()
            }
        }
        Node::Locations(id) => {
            let paths = store.details.get(id).map(|detail| detail.paths.len());
            let empty = store.game(id).is_some_and(|game| game.available_sources == 0);
            Card {
                title,
                status: paths.map_or_else(String::new, |paths| count(paths as u64, "location")),
                tone: if empty { Tone::Warn } else { Tone::Accent },
                ..Card::default()
            }
        }
        Node::Skipped(id) => {
            let rules = store.details.get(id).map(|detail| detail.exclusions.len());
            let status = rules.map_or_else(String::new, |rules| count(rules as u64, "pattern"));
            Card { title, status, tone: Tone::Accent, ..Card::default() }
        }
        Node::Backup { game, id } => {
            let Some(backup) = store.backup(game, id) else { return Card { title, ..Card::default() } };
            Card {
                title,
                brief: format::time_of(Some(&backup.created_at))
                    .map_or_else(String::new, |ms| format::clock_time(clock.local(ms), clock.twelve_hour())),
                status: changes(backup),
                tone: if backup.synced() { Tone::Good } else { Tone::Accent },
                facts: vec![
                    ("Files".to_owned(), format!("{} · {}", backup.file_count, bytes(backup.original_size))),
                    ("Stored".to_owned(), place_of(backup).to_owned()),
                ],
                note: if backup.registry { "Includes Windows registry data".to_owned() } else { String::new() },
            }
        }
        Node::Folder { game, backup, path } => {
            let Some(list) = store.file_list(game, backup) else { return Card { title, ..Card::default() } };
            let files = list.tree.indexes(path);
            let size: u64 = files.iter().filter_map(|index| list.detail.files.get(*index)).map(|file| file.size).sum();
            let altered = files
                .iter()
                .filter(|index| list.detail.files.get(**index).is_some_and(|file| file.state != FileState::Unchanged))
                .count();
            Card {
                title,
                brief: path.rsplit('/').next().unwrap_or(path).to_owned(),
                status: count(files.len() as u64, "file"),
                tone: if altered > 0 { Tone::Accent } else { Tone::Quiet },
                facts: vec![("Size".to_owned(), bytes(size)), ("Changed or new".to_owned(), altered.to_string())],
                ..Card::default()
            }
        }
        Node::File { game, backup, path } => {
            let file = store
                .file_list(game, backup)
                .and_then(|list| list.tree.files.get(path).and_then(|index| list.detail.files.get(*index)));
            let Some(file) = file else { return Card { title, ..Card::default() } };
            let (status, tone) = file_state(file.state);
            Card {
                title,
                status: status.to_owned(),
                tone,
                facts: vec![
                    ("Size".to_owned(), bytes(file.size)),
                    ("Modified".to_owned(), date_time(clock, Some(&file.modified))),
                ],
                ..Card::default()
            }
        }
        Node::Event(index) => {
            let Some(event) = store.activity.events.get(*index) else { return Card { title, ..Card::default() } };
            let (_, detail) = activity(event, &store.game_name(&event.game_id));
            let time = event.timestamp.as_str();
            Card {
                title,
                status: detail,
                tone: if is_failure(event) { Tone::Bad } else { Tone::Quiet },
                facts: vec![("When".to_owned(), date_time(clock, Some(time)))],
                ..Card::default()
            }
        }
        Node::OlderEvents => {
            let left = (store.activity.total as usize).saturating_sub(store.activity.events.len());
            Card { title, status: format!("{} more to load", count(left as u64, "event")), ..Card::default() }
        }
    }
}

fn catalog_text(store: &Store) -> String {
    let catalog = &store.status.diagnostics.catalog;
    if catalog.loaded { format!("{} games ready", catalog.game_count) } else { "Not ready".to_owned() }
}

fn total_backups(store: &Store) -> u64 {
    store.games.iter().map(|game| u64::from(game.snapshot_count)).sum()
}

/// One short line about the connection to R2.
pub fn cloud_state(store: &Store) -> (Tone, String) {
    match store.status.r2_state.as_str() {
        "verified" => (Tone::Good, "R2 connected".to_owned()),
        "unavailable" => (Tone::Bad, "R2 unavailable".to_owned()),
        _ if store.status.r2_configured => (Tone::Warn, "R2 saved, not checked yet".to_owned()),
        _ => (Tone::Quiet, "Local only".to_owned()),
    }
}

pub fn sync_text(store: &Store) -> String {
    let progress = &store.progress;
    if !progress.active && store.status.sync_in_progress {
        return "Sync already running…".to_owned();
    }
    match (progress.phase.as_str(), progress.values) {
        ("checking", Some((done, total))) => format!("Checking games {done}/{total}"),
        ("checking", None) => "Checking watched games…".to_owned(),
        ("uploading", Some((done, total))) => format!("Uploading backups {done}/{total}"),
        ("uploading", None) => "Checking for pending uploads…".to_owned(),
        _ => "Preparing sync…".to_owned(),
    }
}

pub fn sync_button(store: &Store) -> Button {
    if !store.status.r2_configured {
        return Button::new("Connect R2 to sync", Act::Go(tree::place(Place::Cloud)))
            .hint("Backups waiting for upload will sync once R2 is connected.");
    }
    let busy = store.syncing();
    Button::new(if busy { "Syncing…" } else { "Sync now" }, Act::Run(Command::SyncAll))
        .weight(Weight::Primary)
        .enabled(!busy)
        .hint("Check watched games for changes, back them up, and upload what is waiting.")
}

pub fn rows(store: &Store, clock: &dyn Clock, node: &Node) -> Vec<Row> {
    match node {
        Node::Home => Vec::new(),
        Node::Place(place) => place_rows(store, clock, *place),
        Node::Game(id) => game_rows(store, clock, id),
        Node::Locations(id) => location_rows(store, id),
        Node::Skipped(id) => skipped_rows(store, id),
        Node::Ignored(id) => ignored_rows(store, id),
        Node::Backup { game, id } => backup_rows(store, clock, game, id),
        Node::Folder { .. } | Node::File { .. } => file_rows(store, clock, node),
        Node::Event(index) => event_rows(store, clock, *index),
        Node::OlderEvents => Vec::new(),
    }
}

fn place_rows(store: &Store, clock: &dyn Clock, place: Place) -> Vec<Row> {
    let mut rows = Vec::new();
    match place {
        Place::Library => {
            rows.push(Row::Text(if store.status.r2_configured {
                "Local backups, copied to your R2 bucket.".to_owned()
            } else {
                "Your saves, backed up on this device.".to_owned()
            }));
            rows.push(fact("Games", store.games.len().to_string()));
            rows.push(fact("Backups", total_backups(store).to_string()));
            let lost = store.games.iter().filter(|game| game.available_sources == 0).count();
            if lost > 0 {
                rows.push(fact("Need a save location", lost.to_string()));
            }
            rows.push(Row::Buttons(vec![sync_button(store)]));
            if store.status.r2_configured {
                if store.syncing() {
                    rows.push(Row::Progress { label: sync_text(store), values: store.progress.values });
                } else {
                    rows.push(fact("Last synced", relative(clock, store.status.r2_last_synced.as_deref())));
                }
            }
            rows.push(Row::Buttons(vec![add_game_button(), scan_button(store)]));
            rows.push(Row::Heading("Highlight".to_owned(), None));
            rows.push(Row::Filter { filter: Filter::Watched, yes: "Watched", no: "Manual" });
            rows.push(Row::Filter { filter: Filter::Pending, yes: "Waiting to upload", no: "Nothing waiting" });
            rows.push(Row::Filter { filter: Filter::Backups, yes: "Has backups", no: "No backups" });
        }
        Place::Activity => {
            rows.push(Row::Text("Events from the last 30 days, including earlier sessions.".to_owned()));
            rows.push(fact("Events", store.activity.total.to_string()));
            let label = if store.activity_changed { "Show new activity" } else { "Refresh" };
            let weight = if store.activity_changed { Weight::Primary } else { Weight::Plain };
            rows.push(Row::Buttons(vec![Button::new(label, Act::RefreshActivity).weight(weight)]));
        }
        Place::Cloud => {
            let status = &store.status;
            let (tone, text) = cloud_state(store);
            rows.push(Row::Status(tone, text));
            rows.push(Row::Text(match status.r2_state.as_str() {
                "verified" => format!("Verified {}", relative(clock, status.r2_last_verified.as_deref())),
                "unavailable" => format!(
                    "Unavailable since {}. SaveKnot waits longer between tries until it works again.",
                    date_time(clock, status.r2_last_failure.as_deref())
                ),
                _ if status.r2_configured => "SaveKnot has not contacted this bucket since it started.".to_owned(),
                _ => "Connect a bucket to copy backups to your own storage. Until then they stay on this device."
                    .to_owned(),
            }));
            if !status.r2_last_error.is_empty() && status.r2_state == "unavailable" {
                rows.push(Row::Warning(status.r2_last_error.clone()));
            }
            if status.r2_configured {
                rows.push(fact("Last synced", date_time(clock, status.r2_last_synced.as_deref())));
                rows.push(Row::Buttons(vec![sync_button(store)]));
                if store.syncing() {
                    rows.push(Row::Progress { label: sync_text(store), values: store.progress.values });
                }
                rows.push(Row::Buttons(vec![
                    Button::new("Load history from R2", Act::Run(Command::RefreshR2))
                        .enabled(!store.busy(&Command::RefreshR2))
                        .hint("Lists the bucket once and adds backups made on other devices."),
                ]));
                rows.push(Row::Buttons(vec![
                    Button::new(
                        "Disconnect R2",
                        Act::Open(Dialog::Confirm {
                            title: "Disconnect R2?".to_owned(),
                            text: "Local backups and files already stored in R2 will not be deleted.".to_owned(),
                            action: "Disconnect R2".to_owned(),
                            command: Command::DisconnectR2,
                        }),
                    )
                    .weight(Weight::Danger)
                    .enabled(!store.busy(&Command::DisconnectR2)),
                ]));
            }
        }
        // Their forms say it all.
        Place::Schedule | Place::Storage => {}
        Place::Look => {
            rows.push(Row::Text("Kept in this browser only.".to_owned()));
            rows.push(Row::Heading("Colors".to_owned(), None));
            rows.push(Row::Accents);
            rows.push(Row::Heading("Motion".to_owned(), None));
            rows.push(Row::Spin);
        }
        Place::Discovery => discovery_rows(store, clock, &mut rows),
        Place::Ignored => {
            rows.push(Row::Text("Removed games stay here with their backups and settings.".to_owned()));
            rows.push(fact("Games", store.ignored.len().to_string()));
        }
    }
    rows
}

fn discovery_rows(store: &Store, clock: &dyn Clock, rows: &mut Vec<Row>) {
    let catalog = &store.status.diagnostics.catalog;
    let discovery = &store.status.diagnostics.discovery;
    rows.push(Row::Text("Scan launchers and known save folders when a game is missing.".to_owned()));
    rows.push(Row::Buttons(vec![scan_button(store).weight(Weight::Primary), add_game_button()]));
    rows.push(fact("Last scan", date_time(clock, discovery.last_run.as_deref())));
    rows.push(fact("Game catalog", catalog_text(store)));
    let installed = discovery.steam_installed + discovery.epic_installed + discovery.gog_installed;
    rows.push(fact("Installed games found", installed.to_string()));
    rows.push(fact("Matched to save folders", discovery.catalog_matched.to_string()));
    rows.push(fact("Found from save files", discovery.local_save_games.to_string()));
    rows.push(fact("Added to library", discovery.games_registered.to_string()));
    for error in [&catalog.last_error, &discovery.last_error] {
        if !error.is_empty() {
            rows.push(Row::Warning(error.clone()));
        }
    }
    if !discovery.unmatched.is_empty() {
        rows.push(Row::Heading("Not matched".to_owned(), None));
        let names: Vec<&str> = discovery.unmatched.iter().take(10).map(String::as_str).collect();
        rows.push(Row::Text(names.join(", ")));
    }
}

pub fn add_game_button() -> Button {
    Button::new("Add game", Act::Open(Dialog::AddGame { name: String::new(), path: String::new() }))
}

pub fn scan_button(store: &Store) -> Button {
    let busy = store.busy(&Command::Scan);
    Button::new(if busy { "Scanning…" } else { "Scan for games" }, Act::Run(Command::Scan)).enabled(!busy)
}

fn game_rows(store: &Store, clock: &dyn Clock, id: &str) -> Vec<Row> {
    let Some(game) = store.game(id) else { return Vec::new() };
    let own = |command: &Command| command.game() == Some(id);
    let backing_up = store.any_job(|command| own(command) && matches!(command, Command::Backup { .. }));
    let mut rows = Vec::new();
    let store_name = format::store_name(&game.store);
    rows.push(Row::Kicker(if game.store_id.is_empty() {
        store_name.to_owned()
    } else {
        format!("{store_name} · {}", game.store_id)
    }));
    let card = game_card(store, clock, game);
    rows.push(Row::Status(card.tone, Health::of(game, store.status.r2_configured).label().to_owned()));
    if game.available_sources == 0 {
        rows.push(Row::Warning(
            if game.source_count == 0 {
                "No save locations were found. Add one before backing up."
            } else {
                "The save locations contain no files. Check them before backing up."
            }
            .to_owned(),
        ));
    }
    rows.push(Row::Buttons(vec![
        Button::new(
            if backing_up { "Backing up…" } else { "Back up now" },
            Act::Run(Command::Backup { game: id.to_owned() }),
        )
        .weight(Weight::Primary)
        .enabled(game.available_sources > 0 && !backing_up),
        game_sync_button(store, game),
    ]));
    if game.available_sources == 0 {
        let path = [tree::game(id), vec![Node::Locations(id.to_owned())]].concat();
        rows.push(Row::Buttons(vec![Button::new("Open save locations", Act::Go(path))]));
    }
    if game.played_at().is_some() {
        rows.push(fact("Last played on Steam", date_time(clock, game.last_played.as_deref())));
    }
    rows.push(fact("Saves last changed", date_time(clock, game.last_change.as_deref())));
    rows.push(fact("Last backup", date_time(clock, game.last_backup.as_deref())));
    rows.push(fact("Backups", format!("{} · {}", game.snapshot_count, bytes(game.stored_size))));
    if !game.notes.is_empty() {
        rows.push(Row::Text(game.notes.clone()));
    }
    let recent = store.backups.get(id).map_or(&[][..], |backups| &backups[..backups.len().min(40)]);
    let history: Vec<u64> = recent.iter().rev().map(|backup| backup.stored_size).collect();
    if history.len() > 1 {
        rows.push(Row::History(history));
    }
    if !store.status.r2_configured {
        rows.push(Row::Text(if game.sync_enabled {
            "On this device only. Waiting backups upload once R2 is connected.".to_owned()
        } else {
            "On this device only. Sync stays off for this game until you turn it on in Customize.".to_owned()
        }));
    }
    rows.push(Row::Buttons(vec![
        Button::new("Customize", Act::EditGame(id.to_owned())).enabled(store.details.contains_key(id)),
        hide_button(game),
    ]));
    rows
}

fn location_rows(store: &Store, id: &str) -> Vec<Row> {
    let add = Button::new("Add location", Act::Open(Dialog::AddLocation { game: id.to_owned(), path: String::new() }));
    let mut rows = vec![
        Row::Kicker(store.game_name(id)),
        Row::Text("SaveKnot backs up everything in these places.".to_owned()),
        Row::Buttons(vec![add.weight(Weight::Primary)]),
    ];
    let Some(detail) = store.details.get(id) else {
        rows.push(Row::Text("Loading…".to_owned()));
        return rows;
    };
    if detail.paths.is_empty() {
        rows.push(Row::Text("None yet. Add a folder to start local backups.".to_owned()));
    }
    rows.extend(detail.paths.iter().map(|path| location_row(store, id, path)));
    if !detail.registry.is_empty() {
        rows.push(Row::Heading("Windows registry".to_owned(), None));
        rows.extend(detail.registry.iter().map(|item| Row::Item {
            title: item.path.clone(),
            detail: "Backed up and restored with its subkeys".to_owned(),
            tone: Tone::Good,
            buttons: Vec::new(),
        }));
    }
    rows
}

fn skipped_rows(store: &Store, id: &str) -> Vec<Row> {
    let add =
        Button::new("Add pattern", Act::Open(Dialog::AddExclusion { game: id.to_owned(), pattern: String::new() }));
    let mut rows = vec![
        Row::Kicker(store.game_name(id)),
        Row::Text("Files that match these patterns stay out of new backups.".to_owned()),
        Row::Buttons(vec![add.weight(Weight::Primary)]),
    ];
    let Some(detail) = store.details.get(id) else {
        rows.push(Row::Text("Loading…".to_owned()));
        return rows;
    };
    if detail.exclusions.is_empty() {
        rows.push(Row::Text("None. For example **/settings.json or **/*.tmp".to_owned()));
    }
    rows.extend(detail.exclusions.iter().map(|item| {
        let command = Command::RemoveExclusion { game: id.to_owned(), exclusion: item.id.clone() };
        Row::Item {
            title: item.pattern.clone(),
            detail: String::new(),
            tone: Tone::Quiet,
            buttons: vec![Button::new("Remove", Act::Run(command.clone())).enabled(!store.busy(&command))],
        }
    }));
    rows
}

fn hide_button(game: &Game) -> Button {
    let action = if game.store == "custom" { "Remove from library" } else { "Ignore this game" };
    Button::new(
        action,
        Act::Open(Dialog::Confirm {
            title: format!("{action}?"),
            text: format!(
                "{} leaves the library and SaveKnot stops watching it. All backups here and in R2, save locations and \
                 settings are kept. You can bring the game back from Ignored games.",
                game.display_name
            ),
            action: action.to_owned(),
            command: Command::HideGame { game: game.id.clone(), name: game.display_name.clone() },
        }),
    )
    .weight(Weight::Danger)
}

fn game_sync_button(store: &Store, game: &Game) -> Button {
    if !store.status.r2_configured {
        return Button::new("Connect R2 to sync", Act::Go(tree::place(Place::Cloud)));
    }
    let command = Command::SyncGame { game: game.id.clone() };
    let busy = store.busy(&command);
    let label = match game.pending_snapshot_count {
        _ if !game.sync_enabled => "Sync is off".to_owned(),
        _ if busy => "Uploading…".to_owned(),
        0 => "Up to date".to_owned(),
        pending => format!("Upload {pending} waiting"),
    };
    let enabled = game.sync_enabled && game.pending_snapshot_count > 0 && !busy;
    Button::new(label, Act::Run(command)).enabled(enabled)
}

fn location_row(store: &Store, game: &str, path: &SaveLocation) -> Row {
    let include = Command::IncludeLocation { game: game.to_owned(), location: path.id.clone(), include: !path.enabled };
    let mut buttons = vec![
        Button::new(if path.enabled { "Exclude" } else { "Include" }, Act::Run(include.clone()))
            .enabled(!store.busy(&include)),
    ];
    if path.source == "custom" {
        buttons.push(Button::new(
            "Remove",
            Act::Open(Dialog::Confirm {
                title: "Remove save location?".to_owned(),
                text: "Existing backups are not deleted.".to_owned(),
                action: "Remove location".to_owned(),
                command: Command::RemoveLocation { game: game.to_owned(), location: path.id.clone() },
            }),
        ));
    }
    let (tone, detail) = match (path.enabled, path.has_files) {
        (false, _) => (Tone::Quiet, "Excluded"),
        (true, true) => (Tone::Good, "Save files found"),
        (true, false) => (Tone::Warn, "No save files found"),
    };
    Row::Item { title: path.resolved.clone(), detail: detail.to_owned(), tone, buttons }
}

fn ignored_rows(store: &Store, id: &str) -> Vec<Row> {
    let Some(game) = store.game(id) else { return Vec::new() };
    let command = Command::RestoreGame { game: id.to_owned() };
    vec![
        Row::Text(format!("{} kept, with every setting.", count(u64::from(game.snapshot_count), "backup"))),
        Row::Buttons(vec![
            Button::new("Bring back to library", Act::Run(command.clone()))
                .weight(Weight::Primary)
                .enabled(!store.busy(&command)),
        ]),
    ]
}

fn backup_rows(store: &Store, clock: &dyn Clock, game: &str, id: &str) -> Vec<Row> {
    let Some(backup) = store.backup(game, id) else { return Vec::new() };
    let restore = Command::Restore { game: game.to_owned(), backup: id.to_owned() };
    let delete = Command::DeleteBackup { game: game.to_owned(), backup: id.to_owned(), remote: backup.synced() };
    let restoring = store.any_job(|command| command.game() == Some(game) && matches!(command, Command::Restore { .. }));
    let scope = if backup.synced() { "from this device and from R2" } else { "from this device" };
    let name = store.game_name(game);
    let when = date_time(clock, Some(&backup.created_at));
    let mut rows = vec![
        Row::Kicker(name.clone()),
        Row::Status(if backup.synced() { Tone::Good } else { Tone::Accent }, place_of(backup).to_owned()),
        Row::Buttons(vec![
            Button::new(
                if restoring { "Restoring…" } else { "Restore this version" },
                Act::Open(Dialog::Confirm {
                    title: "Restore this version?".to_owned(),
                    text: format!("{name} goes back to {when}. SaveKnot backs up your current files first."),
                    action: "Restore version".to_owned(),
                    command: restore,
                }),
            )
            .weight(Weight::Primary)
            .enabled(!restoring),
        ]),
        fact("Changes", changes(backup)),
        fact("Files", format!("{} · {}", backup.file_count, bytes(backup.original_size))),
        fact("New data stored", bytes(backup.stored_size)),
        fact("Age", relative(clock, Some(&backup.created_at))),
    ];
    if !backup.device_id.is_empty() {
        let own = backup.device_id == store.status.device_id;
        rows.push(fact("Made on", if own { "This device".to_owned() } else { backup.device_id.clone() }));
    }
    if let Some(list) = store.file_list(game, id)
        && !list.detail.registry_keys.is_empty()
    {
        rows.push(Row::Heading("Windows registry".to_owned(), None));
        rows.extend(list.detail.registry_keys.iter().map(|key| Row::Text(key.clone())));
    }
    rows.push(Row::Buttons(vec![
        Button::new(
            "Delete backup",
            Act::Open(Dialog::Confirm {
                title: "Delete this backup?".to_owned(),
                text: format!(
                    "This permanently removes the backup from {when} {scope}. Other backups are not affected."
                ),
                action: "Delete backup".to_owned(),
                command: delete.clone(),
            }),
        )
        .weight(Weight::Danger)
        .enabled(!store.busy(&delete)),
    ]));
    rows
}

fn file_rows(store: &Store, clock: &dyn Clock, node: &Node) -> Vec<Row> {
    let (Node::Folder { game, backup, path } | Node::File { game, backup, path }) = node else { return Vec::new() };
    let card = card(store, clock, node);
    let mut rows = vec![Row::Kicker(store.game_name(game)), Row::Status(card.tone, card.status)];
    rows.extend(card.facts.into_iter().map(|(label, value)| Row::Fact(label, value)));
    let file = store
        .file_list(game, backup)
        .and_then(|list| list.tree.files.get(path).and_then(|index| list.detail.files.get(*index)));
    if let (Node::File { .. }, Some(file)) = (node, file) {
        rows.push(Row::Heading("Path".to_owned(), None));
        rows.push(Row::Text(file.path.clone()));
        if !file.location.is_empty() {
            rows.push(Row::Heading("Restores to".to_owned(), None));
            rows.push(Row::Text(file.location.clone()));
        }
        if !file.hash.is_empty() {
            rows.push(Row::Heading("Fingerprint".to_owned(), None));
            rows.push(Row::Text(file.hash.clone()));
        }
    }
    rows
}

fn event_rows(store: &Store, clock: &dyn Clock, index: usize) -> Vec<Row> {
    let Some(event) = store.activity.events.get(index) else { return Vec::new() };
    let card = card(store, clock, &Node::Event(index));
    let mut rows = Vec::new();
    if !card.status.is_empty() {
        rows.push(if is_failure(event) { Row::Warning(card.status) } else { Row::Text(card.status) });
    }
    rows.push(fact("When", date_time(clock, Some(&event.timestamp))));
    if event.game_id.is_empty() {
        return rows;
    }
    rows.push(fact("Game", store.game_name(&event.game_id)));
    let mut buttons = Vec::new();
    if event.kind == "upload.failed" && store.status.r2_configured {
        let command = Command::SyncGame { game: event.game_id.clone() };
        buttons.push(
            Button::new("Retry upload", Act::Run(command.clone()))
                .weight(Weight::Primary)
                .enabled(!store.busy(&command)),
        );
    }
    if store.games.iter().any(|game| game.id == event.game_id) {
        buttons.push(Button::new("Open game", Act::Go(tree::game(&event.game_id))));
    }
    rows.push(Row::Buttons(buttons));
    rows
}

/// What the daemon says when a backup would be identical (`snapshot.ErrUnchanged`).
const UNCHANGED: &str = "unchanged since the latest snapshot";

/// What a finished command has to say, and whether it is bad news.
pub fn outcome(command: &Command, result: &Result<Vec<u8>, String>) -> Option<(bool, String)> {
    let response = match result {
        Ok(response) => response,
        Err(message) => {
            // The daemon refuses a second identical backup. That is good news, not a failure.
            if matches!(command, Command::Backup { .. }) && message.contains(UNCHANGED) {
                return Some((false, "Nothing has changed since the latest backup".to_owned()));
            }
            let text = match command {
                Command::SaveDevice { .. } => format!("Some settings were not saved. {message}"),
                _ => message.clone(),
            };
            return Some((true, text));
        }
    };
    let text = match command {
        Command::Backup { .. } => "Backup created".to_owned(),
        Command::SyncGame { .. } => "Waiting backups uploaded".to_owned(),
        Command::SyncAll => {
            let result: crate::model::SyncResult = serde_json::from_slice(response).unwrap_or_default();
            let failed = result.backup_failed + result.failed;
            let mut parts = vec![
                format!("{} checked", count(u64::from(result.checked_games), "game")),
                count(u64::from(result.created_snapshots), "new backup"),
                format!("{} uploaded", result.synced),
            ];
            if failed > 0 {
                parts.push(format!("{failed} failed"));
            }
            if !result.error.is_empty() {
                parts.push(result.error.clone());
            }
            return Some((failed > 0 || !result.error.is_empty(), parts.join(" · ")));
        }
        Command::Scan => {
            let value: serde_json::Value = serde_json::from_slice(response).unwrap_or_default();
            let number = |key: &str| value["discovery"][key].as_u64().unwrap_or_default();
            let installed = number("steamInstalled") + number("epicInstalled") + number("gogInstalled");
            format!("Found {}, matched {}", count(installed, "installed game"), number("catalogMatched"))
        }
        Command::Restore { .. } => "Save restored. Your previous files are in a new backup.".to_owned(),
        Command::DeleteBackup { .. } => "Backup deleted".to_owned(),
        Command::EditGame(_) => "Changes saved".to_owned(),
        Command::RemovePicture { .. } => "Custom picture removed".to_owned(),
        Command::HideGame { name, .. } => format!("{name} left the library. Its backups are kept."),
        Command::RestoreGame { .. } => "Game is back in the library".to_owned(),
        Command::ConnectR2(_) => "R2 connection checked and saved".to_owned(),
        Command::DisconnectR2 => "R2 disconnected. Local backups are unchanged.".to_owned(),
        Command::RefreshR2 => {
            let result: crate::model::ReconcileResult = serde_json::from_slice(response).unwrap_or_default();
            let mut text =
                format!("{} loaded, {} already here", count(u64::from(result.snapshots), "new backup"), result.skipped);
            if result.invalid > 0 {
                text += &format!(", {} unreadable", result.invalid);
            }
            return Some((result.invalid > 0, text));
        }
        Command::SaveAutomation(_) => "Schedule saved".to_owned(),
        Command::SaveDevice { .. } => "Device settings saved".to_owned(),
        Command::AddGame { .. }
        | Command::AddLocation { .. }
        | Command::IncludeLocation { .. }
        | Command::RemoveLocation { .. }
        | Command::AddExclusion { .. }
        | Command::RemoveExclusion { .. }
        | Command::PickFolder(FolderFor::NewGame | FolderFor::NewLocation | FolderFor::Backups)
        | Command::OlderActivity { .. } => return None,
    };
    Some((false, text))
}

/// Shown in the middle of a field that has no cards.
pub fn empty_text(store: &Store, node: &Node) -> (String, String) {
    let own = |title: &str, text: &str| (title.to_owned(), text.to_owned());
    if let Some(key) = children_key(node) {
        if let Some(failure) = store.failure(&key) {
            let title = if failure.status == 404 { "Not found" } else { "Could not load this" };
            return (title.to_owned(), failure.message.clone());
        }
        if !store.loaded(&key) {
            return own(if store.link == Link::Lost { "SaveKnot is not responding" } else { "Loading…" }, "");
        }
    }
    match node {
        Node::Home => {
            own("Add your first game", "Scan for installed games, or choose a save folder to start backing it up.")
        }
        Node::Place(Place::Activity) => own("Quiet for now", "Backups, restores, scans and syncs will appear here."),
        Node::Place(Place::Ignored) => own("No ignored games", "Games you remove from the library wait here."),
        Node::Game(_) => own("No backups yet", "Use Back up now, or let SaveKnot catch the next save."),
        Node::Backup { .. } => own("No files", "This backup holds registry data only."),
        _ => own("", ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{FixedClock, parse_time};
    use crate::model::Status;

    #[test]
    fn an_identical_backup_is_not_reported_as_a_failure() {
        let command = Command::Backup { game: "g".to_owned() };
        let refused = |text: &str| outcome(&command, &Err(text.to_owned())).unwrap();
        assert!(!refused("save data is unchanged since the latest snapshot").0);
        assert_eq!(refused("disk is full"), (true, "disk is full".to_owned()));
    }

    #[test]
    fn names_become_short_enough_for_an_icon() {
        for (name, short) in
            [("Ashen Harbor", "AH"), ("Moss & Marrow", "MM"), ("hades", "H"), ("ÿ-wing 2", "Ÿ2"), ("", "")]
        {
            assert_eq!(initials(name), short);
        }
        for (path, short) in
            [("a/slot-1.sav", "sav"), ("a.b/slot", "file"), (".config", "file"), ("x.settings", "sett")]
        {
            assert_eq!(ending(path), short);
        }
    }

    #[test]
    fn the_ring_around_a_game_shows_what_is_uploaded() {
        let game = Game { sync_enabled: true, snapshot_count: 8, pending_snapshot_count: 2, ..Game::default() };
        assert_eq!(uploaded(&store(true, game.clone()), "g"), 0.75);
        assert_eq!(uploaded(&store(false, game), "g"), 1.0);
    }

    fn clock() -> FixedClock {
        FixedClock(parse_time("2026-12-25T12:00:00Z").unwrap())
    }

    fn store(connected: bool, game: Game) -> Store {
        let mut store = Store::default();
        store.status = Status { r2_configured: connected, ..Status::default() };
        store.games = vec![Game { id: "g".to_owned(), display_name: "Hades".to_owned(), ..game }];
        store
    }

    fn buttons(rows: &[Row]) -> Vec<Button> {
        let mut found = Vec::new();
        for row in rows {
            match row {
                Row::Buttons(buttons) | Row::Item { buttons, .. } => found.extend(buttons.clone()),
                Row::Heading(_, Some(button)) => found.push(button.clone()),
                _ => {}
            }
        }
        found
    }

    fn button(rows: &[Row], label: &str) -> Button {
        let found = buttons(rows);
        found.iter().find(|button| button.label == label).cloned().unwrap_or_else(|| {
            panic!("no {label:?} in {:?}", found.iter().map(|button| &button.label).collect::<Vec<_>>())
        })
    }

    #[test]
    fn a_game_without_saves_cannot_be_backed_up_and_says_why() {
        let store = store(false, Game::default());
        let rows = rows(&store, &clock(), &Node::Game("g".to_owned()));
        assert!(!button(&rows, "Back up now").enabled);
        assert!(rows.iter().any(|row| matches!(row, Row::Warning(text) if text.contains("No save locations"))));
    }

    #[test]
    fn syncing_without_r2_leads_to_its_settings() {
        let game = Game { sync_enabled: true, pending_snapshot_count: 2, available_sources: 1, ..Game::default() };
        let offline = store(false, game.clone());
        let page = rows(&offline, &clock(), &Node::Game("g".to_owned()));
        assert!(matches!(button(&page, "Connect R2 to sync").act, Act::Go(_)));
        let online = store(true, game);
        let page = rows(&online, &clock(), &Node::Game("g".to_owned()));
        assert!(button(&page, "Upload 2 waiting").enabled);
    }

    #[test]
    fn restore_and_delete_always_ask_first() {
        let mut store = store(true, Game { available_sources: 1, ..Game::default() });
        let backup =
            BackupSummary { id: "b".to_owned(), remote_state: "synced".to_owned(), ..BackupSummary::default() };
        store.backups.insert("g".to_owned(), vec![backup]);
        let rows = rows(&store, &clock(), &Node::Backup { game: "g".to_owned(), id: "b".to_owned() });
        let Act::Open(Dialog::Confirm { text, command, .. }) = button(&rows, "Restore this version").act else {
            panic!("restore must ask first");
        };
        assert!(text.contains("backs up your current files first"));
        assert!(matches!(command, Command::Restore { .. }));
        let Act::Open(Dialog::Confirm { text, command, .. }) = button(&rows, "Delete backup").act else {
            panic!("delete must ask first");
        };
        assert!(text.contains("from R2"));
        assert!(matches!(command, Command::DeleteBackup { remote: true, .. }));
    }

    #[test]
    fn only_added_locations_can_be_removed() {
        let store = store(false, Game::default());
        let path =
            SaveLocation { source: "manifest".to_owned(), enabled: true, has_files: true, ..SaveLocation::default() };
        assert_eq!(buttons(&[location_row(&store, "g", &path)]).len(), 1);
        let path = SaveLocation { source: "custom".to_owned(), ..path };
        assert_eq!(buttons(&[location_row(&store, "g", &path)]).len(), 2);
    }

    #[test]
    fn failures_and_partial_syncs_are_reported() {
        let (bad, text) =
            outcome(&Command::SyncAll, &Ok(br#"{"checkedGames":3,"synced":1,"failed":2}"#.to_vec())).unwrap();
        assert!(bad);
        assert_eq!(text, "3 games checked · 0 new backups · 1 uploaded · 2 failed");
        let failed = outcome(&Command::Scan, &Err("no launcher".to_owned()));
        assert_eq!(failed, Some((true, "no launcher".to_owned())));
    }

    #[test]
    fn failed_uploads_offer_a_retry() {
        let mut store = store(true, Game::default());
        let event =
            crate::model::Event { kind: "upload.failed".to_owned(), game_id: "g".to_owned(), ..Default::default() };
        store.activity.events = vec![event];
        let rows = rows(&store, &clock(), &Node::Event(0));
        assert!(button(&rows, "Retry upload").enabled);
        assert!(matches!(button(&rows, "Open game").act, Act::Go(_)));
    }
}
