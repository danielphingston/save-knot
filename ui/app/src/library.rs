//! Search, order and grouping for the cards in a field.

use std::collections::{BTreeMap, BTreeSet};

use crate::format::{Clock, days_from_civil, month_name, parse_time, time_of};
use crate::model::{BackupDetail, BackupSummary, Event, FileState, Game};
use crate::tree::Node;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Any,
    Yes,
    No,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    pub query: String,
    pub watched: Choice,
    pub pending: Choice,
    pub backups: Choice,
}

impl Filters {
    pub fn active(&self) -> bool {
        !self.query.trim().is_empty()
            || self.watched != Choice::Any
            || self.pending != Choice::Any
            || self.backups != Choice::Any
    }

    pub fn matches(&self, game: &Game) -> bool {
        let query = self.query.trim().to_lowercase();
        let allows = |choice: Choice, value: bool| match choice {
            Choice::Any => true,
            Choice::Yes => value,
            Choice::No => !value,
        };
        let named = |name: &str| name.to_lowercase().contains(&query);
        (query.is_empty() || named(&game.display_name) || named(&game.catalog_name))
            && allows(self.watched, game.enabled)
            && allows(self.pending, game.pending_snapshot_count > 0)
            && allows(self.backups, game.snapshot_count > 0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Recent,
    Name,
    Size,
    Backups,
}

impl Sort {
    pub const ALL: [Self; 4] = [Self::Recent, Self::Name, Self::Size, Self::Backups];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Name => "Name",
            Self::Size => "Size",
            Self::Backups => "Backups",
        }
    }

    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|sort| *sort == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

/// What a game needs from its owner, from most to least urgent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Health {
    NoSaves,
    Pending,
    Watching,
    Manual,
}

impl Health {
    pub fn of(game: &Game, r2_connected: bool) -> Self {
        if game.available_sources == 0 {
            Self::NoSaves
        } else if r2_connected && game.sync_enabled && game.pending_snapshot_count > 0 {
            Self::Pending
        } else if game.enabled {
            Self::Watching
        } else {
            Self::Manual
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NoSaves => "Needs a save location",
            Self::Pending => "Waiting to upload",
            Self::Watching => "Watching",
            Self::Manual => "Manual backups",
        }
    }
}

/// Cards in display order, split into named groups for the cluster view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contents {
    pub nodes: Vec<Node>,
    pub groups: Vec<(String, usize)>,
}

impl Contents {
    pub fn flat(nodes: Vec<Node>) -> Self {
        let groups = vec![(String::new(), nodes.len())];
        Self { nodes, groups }
    }

    fn grouped<K: Ord>(items: Vec<(K, String, Node)>) -> Self {
        let mut groups: BTreeMap<K, (String, Vec<Node>)> = BTreeMap::new();
        for (key, label, node) in items {
            groups.entry(key).or_insert_with(|| (label, Vec::new())).1.push(node);
        }
        let mut contents = Self::default();
        for (label, nodes) in groups.into_values() {
            contents.groups.push((label, nodes.len()));
            contents.nodes.extend(nodes);
        }
        contents
    }
}

pub fn sorted_games(games: &[Game], sort: Sort) -> Vec<&Game> {
    let mut sorted: Vec<&Game> = games.iter().collect();
    // The API already returns games by name, so equal keys stay alphabetical.
    match sort {
        Sort::Name => {}
        Sort::Recent => {
            sorted.sort_by_key(|game| std::cmp::Reverse(time_of(game.last_backup.as_deref())));
        }
        Sort::Size => sorted.sort_by_key(|game| std::cmp::Reverse(game.stored_size)),
        Sort::Backups => sorted.sort_by_key(|game| std::cmp::Reverse(game.snapshot_count)),
    }
    sorted
}

pub fn library(games: &[Game], sort: Sort, grouped: bool, r2_connected: bool) -> Contents {
    let games = sorted_games(games, sort);
    let node = |game: &Game| Node::Game(game.id.clone());
    if !grouped {
        return Contents::flat(games.into_iter().map(node).collect());
    }
    Contents::grouped(
        games
            .into_iter()
            .map(|game| {
                let health = Health::of(game, r2_connected);
                (health, health.label().to_owned(), node(game))
            })
            .collect(),
    )
}

/// Sort key and label for "Today", "Yesterday", "Last 7 days", then months.
fn period(clock: &dyn Clock, ms: i64) -> (i64, String) {
    let day = |ms: i64| {
        let time = clock.local(ms);
        let days = days_from_civil(i64::from(time.year), i64::from(time.month), i64::from(time.day));
        (days, time)
    };
    let (today, now) = day(clock.now_ms());
    let (then, time) = day(ms);
    match today - then {
        ..=0 => (0, "Today".to_owned()),
        1 => (1, "Yesterday".to_owned()),
        2..=7 => (2, "Last 7 days".to_owned()),
        _ => {
            let months = i64::from(now.year - time.year) * 12 + i64::from(now.month) - i64::from(time.month);
            let year = if now.year == time.year { String::new() } else { format!(" {}", time.year) };
            (3 + months, format!("{}{year}", month_name(time.month)))
        }
    }
}

pub fn backups(game: &str, backups: &[BackupSummary], grouped: bool, clock: &dyn Clock) -> Contents {
    let node = |backup: &BackupSummary| Node::Backup { game: game.to_owned(), id: backup.id.clone() };
    if !grouped {
        return Contents::flat(backups.iter().map(node).collect());
    }
    Contents::grouped(
        backups
            .iter()
            .map(|backup| {
                let (key, label) = period(clock, parse_time(&backup.created_at).unwrap_or_default());
                (key, label, node(backup))
            })
            .collect(),
    )
}

pub fn events(events: &[Event], total: u32, grouped: bool, clock: &dyn Clock) -> Contents {
    let mut contents = if grouped {
        Contents::grouped(
            events
                .iter()
                .enumerate()
                .map(|(index, event)| {
                    let (key, label) = period(clock, parse_time(&event.timestamp).unwrap_or_default());
                    (key, label, Node::Event(index))
                })
                .collect(),
        )
    } else {
        Contents::flat((0..events.len()).map(Node::Event).collect())
    };
    if (events.len() as u32) < total {
        contents.nodes.push(Node::OlderEvents);
        contents.groups.push(("Earlier".to_owned(), 1));
    }
    contents
}

/// A backup's files as folders. Chains of single folders become one step, so
/// each zoom level offers a real choice.
#[derive(Clone, Debug, Default)]
pub struct FileTree {
    /// Display path to index in the backup's file list.
    pub files: BTreeMap<String, usize>,
}

impl FileTree {
    pub fn new(detail: &BackupDetail) -> Self {
        let mut locations: Vec<&str> = Vec::new();
        for file in &detail.files {
            if !locations.contains(&file.location.as_str()) {
                locations.push(&file.location);
            }
        }
        let mut files = BTreeMap::new();
        for (index, file) in detail.files.iter().enumerate() {
            let relative = file.path.replace('\\', "/");
            let mut path = if locations.len() > 1 {
                format!("{}/{relative}", location_label(&locations, &file.location))
            } else {
                relative
            };
            while files.contains_key(&path) {
                path.push('\'');
            }
            files.insert(path, index);
        }
        Self { files }
    }

    fn within<'a>(&'a self, folder: &'a str) -> impl Iterator<Item = (&'a str, usize)> {
        let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
        self.files
            .range(prefix.clone()..)
            .take_while(move |(path, _)| path.starts_with(&prefix))
            .map(move |(path, index)| (&path[if folder.is_empty() { 0 } else { folder.len() + 1 }..], *index))
    }

    /// Indexes of every file inside a folder, at any depth.
    pub fn indexes(&self, folder: &str) -> Vec<usize> {
        self.within(folder).map(|(_, index)| index).collect()
    }

    /// The folders and files directly inside `folder`, as display paths.
    pub fn children(&self, folder: &str) -> (Vec<String>, Vec<String>) {
        let mut folders = BTreeSet::new();
        let mut files = Vec::new();
        let join = |name: &str| {
            if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
        };
        for (relative, _) in self.within(folder) {
            match relative.split_once('/') {
                Some((name, _)) => {
                    folders.insert(join(name));
                }
                None => files.push(join(relative)),
            }
        }
        (folders.into_iter().map(|path| self.collapse(path)).collect(), files)
    }

    fn collapse(&self, mut folder: String) -> String {
        while let Some(name) = self.only_folder(&folder) {
            folder = format!("{folder}/{name}");
        }
        folder
    }

    /// The name of the one folder everything in `folder` is inside, if any.
    fn only_folder(&self, folder: &str) -> Option<String> {
        let mut only: Option<&str> = None;
        for (relative, _) in self.within(folder) {
            let (name, _) = relative.split_once('/')?;
            if only.is_some_and(|seen| seen != name) {
                return None;
            }
            only = Some(name);
        }
        only.map(str::to_owned)
    }

    /// The folders to pass through on the way to a file or folder.
    pub fn ancestors(&self, path: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut current = String::new();
        loop {
            let (folders, _) = self.children(&current);
            let next = folders
                .into_iter()
                .find(|folder| path.strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('/')));
            match next {
                Some(folder) => {
                    found.push(folder.clone());
                    current = folder;
                }
                None => return found,
            }
        }
    }
}

fn location_label(locations: &[&str], location: &str) -> String {
    let name =
        |path: &str| path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("Another location").to_owned();
    let label = name(location);
    let earlier = locations.iter().take_while(|other| **other != location).filter(|other| name(other) == label).count();
    if earlier == 0 { label } else { format!("{label} ({})", earlier + 1) }
}

pub fn files(
    game: &str,
    backup: &str,
    folder: &str,
    tree: &FileTree,
    detail: &BackupDetail,
    grouped: bool,
) -> Contents {
    let (folders, files) = tree.children(folder);
    let mut items = Vec::new();
    for path in folders {
        items.push((0, "Folders".to_owned(), Node::Folder { game: game.to_owned(), backup: backup.to_owned(), path }));
    }
    for path in files {
        let state = tree.files.get(&path).and_then(|index| detail.files.get(*index)).map(|file| file.state);
        let (key, label) = match state.unwrap_or_default() {
            FileState::Changed => (1, "Changed"),
            FileState::Added => (2, "New"),
            FileState::Unchanged => (3, "Unchanged"),
            FileState::Removed => (4, "Removed since the backup before"),
        };
        items.push((key, label.to_owned(), Node::File { game: game.to_owned(), backup: backup.to_owned(), path }));
    }
    if grouped {
        Contents::grouped(items)
    } else {
        Contents::flat(items.into_iter().map(|(_, _, node)| node).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::FixedClock;
    use crate::model::BackupFile;

    fn game(id: &str, name: &str) -> Game {
        Game { id: id.to_owned(), display_name: name.to_owned(), available_sources: 1, ..Game::default() }
    }

    #[test]
    fn filters_combine() {
        let first = Game { catalog_name: "Catalog".to_owned(), enabled: true, snapshot_count: 2, ..game("a", "First") };
        let second = Game { pending_snapshot_count: 1, ..game("b", "Second") };
        let query = Filters { query: " CATALOG ".to_owned(), ..Filters::default() };
        assert!(query.matches(&first) && !query.matches(&second));
        let strict = Filters { watched: Choice::No, pending: Choice::Yes, backups: Choice::No, ..Filters::default() };
        assert!(!strict.matches(&first) && strict.matches(&second));
        assert!(strict.active() && !Filters { query: "  ".to_owned(), ..Filters::default() }.active());
    }

    #[test]
    fn library_groups_put_urgent_games_first() {
        let games = [
            Game { enabled: true, ..game("ok", "Ok") },
            Game { available_sources: 0, ..game("lost", "Lost") },
            Game { sync_enabled: true, pending_snapshot_count: 2, ..game("late", "Late") },
        ];
        let contents = library(&games, Sort::Name, true, true);
        assert_eq!(contents.nodes, ["lost", "late", "ok"].map(|id| Node::Game(id.to_owned())));
        assert_eq!(contents.groups.len(), 3);
        // Without R2 there is nothing to wait for.
        assert_eq!(library(&games, Sort::Name, true, false).groups.len(), 3);
        assert_eq!(Health::of(&games[2], false), Health::Manual);
    }

    #[test]
    fn sorting_puts_games_without_backups_last() {
        let games = [
            game("never", "A"),
            Game { last_backup: Some("2026-01-01T00:00:00Z".to_owned()), ..game("old", "B") },
            Game { last_backup: Some("2026-02-01T00:00:00Z".to_owned()), ..game("new", "C") },
        ];
        let ids: Vec<_> = sorted_games(&games, Sort::Recent).iter().map(|game| game.id.clone()).collect();
        assert_eq!(ids, ["new", "old", "never"]);
    }

    fn detail(files: &[(&str, &str)]) -> BackupDetail {
        BackupDetail {
            files: files
                .iter()
                .map(|(location, path)| BackupFile {
                    location: (*location).to_owned(),
                    path: (*path).to_owned(),
                    ..BackupFile::default()
                })
                .collect(),
            ..BackupDetail::default()
        }
    }

    #[test]
    fn folders_with_one_child_become_one_step() {
        let tree = FileTree::new(&detail(&[
            ("/s", "a/b/one.sav"),
            ("/s", "a/b/two.sav"),
            ("/s", "top.sav"),
            ("/s", "ab.sav"),
        ]));
        assert_eq!(tree.children(""), (vec!["a/b".to_owned()], vec!["ab.sav".to_owned(), "top.sav".to_owned()]));
        assert_eq!(tree.children("a/b").1, ["a/b/one.sav", "a/b/two.sav"]);
        assert_eq!(tree.ancestors("a/b/two.sav"), ["a/b"]);
        assert_eq!(tree.indexes("a/b").len(), 2);
    }

    #[test]
    fn equal_folder_names_in_two_locations_stay_apart() {
        let tree = FileTree::new(&detail(&[("/one/Saves", "slot"), ("/two/Saves", "slot")]));
        assert_eq!(tree.children("").0, ["Saves", "Saves (2)"]);
        assert_eq!(tree.files.len(), 2);
    }

    #[test]
    fn older_events_stay_reachable() {
        let clock = FixedClock(0);
        let list = vec![Event::default(); 50];
        let contents = events(&list, 125, false, &clock);
        assert_eq!(contents.nodes.len(), 51);
        assert_eq!(contents.nodes.last(), Some(&Node::OlderEvents));
        assert_eq!(events(&list, 50, false, &clock).nodes.len(), 50);
    }

    #[test]
    fn periods_run_from_today_backwards() {
        let clock = FixedClock(parse_time("2026-12-25T12:00:00Z").unwrap());
        let label = |time: &str| period(&clock, parse_time(time).unwrap());
        assert_eq!(label("2026-12-25T01:00:00Z").1, "Today");
        assert_eq!(label("2026-12-24T23:00:00Z").1, "Yesterday");
        assert_eq!(label("2026-12-20T23:00:00Z").1, "Last 7 days");
        assert_eq!(label("2026-12-02T23:00:00Z").1, "Dec");
        assert_eq!(label("2025-12-02T23:00:00Z").1, "Dec 2025");
        assert!(label("2025-12-02T23:00:00Z").0 > label("2026-01-02T23:00:00Z").0);
    }
}
