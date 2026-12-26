//! Search and order for the bodies on each orbit.

use std::collections::{BTreeMap, BTreeSet};

use crate::format::DAY;
use crate::model::{BackupDetail, FileState, Game};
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
    pub health: Option<Health>,
    pub watched: Choice,
    pub pending: Choice,
    pub backups: Choice,
}

impl Filters {
    pub fn active(&self) -> bool {
        !self.query.trim().is_empty()
            || self.health.is_some()
            || self.watched != Choice::Any
            || self.pending != Choice::Any
            || self.backups != Choice::Any
    }

    pub fn matches(&self, game: &Game, r2_connected: bool) -> bool {
        let query = self.query.trim().to_lowercase();
        let allows = |choice: Choice, value: bool| match choice {
            Choice::Any => true,
            Choice::Yes => value,
            Choice::No => !value,
        };
        let named = |name: &str| name.to_lowercase().contains(&query);
        (query.is_empty() || named(&game.display_name) || named(&game.catalog_name))
            && self.health.is_none_or(|health| health == Health::of(game, r2_connected))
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

    pub fn closest(self) -> &'static str {
        match self {
            Self::Recent => "Closest: recently played",
            Self::Name => "Closest: first by name",
            Self::Size => "Closest: largest",
            Self::Backups => "Closest: most backups",
        }
    }

    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|sort| *sort == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

/// How long ago a game was active. Each age has its own orbits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Age {
    Week,
    Month,
    Older,
}

impl Age {
    pub const ALL: [Self; 3] = [Self::Week, Self::Month, Self::Older];

    pub fn of(game: &Game, now: i64) -> Self {
        match game.active_at().map(|at| now - at) {
            Some(age) if age < 7 * DAY => Self::Week,
            Some(age) if age < 30 * DAY => Self::Month,
            _ => Self::Older,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Week => "This week",
            Self::Month => "This month",
            Self::Older => "Earlier",
        }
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
    pub const ALL: [Self; 4] = [Self::NoSaves, Self::Pending, Self::Watching, Self::Manual];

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

    /// Follows a number, as in "2 need a save location".
    pub fn after(self, count: usize) -> &'static str {
        match self {
            Self::NoSaves if count == 1 => "needs a save location",
            Self::NoSaves => "need a save location",
            Self::Pending => "waiting to upload",
            Self::Watching => "watched",
            Self::Manual => "manual",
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

pub fn sorted_games(games: &[Game], sort: Sort) -> Vec<&Game> {
    let mut sorted: Vec<&Game> = games.iter().collect();
    // The API already returns games by name, so equal keys stay alphabetical.
    match sort {
        Sort::Name => {}
        Sort::Recent => {
            sorted.sort_by_key(|game| std::cmp::Reverse(game.active_at()));
        }
        Sort::Size => sorted.sort_by_key(|game| std::cmp::Reverse(game.stored_size)),
        Sort::Backups => sorted.sort_by_key(|game| std::cmp::Reverse(game.snapshot_count)),
    }
    sorted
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

/// What orbits a backup or a folder: folders first, then what changed.
pub fn files(game: &str, backup: &str, folder: &str, tree: &FileTree, detail: &BackupDetail) -> Vec<Node> {
    let (folders, mut files) = tree.children(folder);
    files.sort_by_key(|path| {
        let file = tree.files.get(path).and_then(|index| detail.files.get(*index));
        match file.map(|file| file.state).unwrap_or_default() {
            FileState::Changed => 0,
            FileState::Added => 1,
            FileState::Removed => 2,
            FileState::Unchanged => 3,
        }
    });
    let own = || (game.to_owned(), backup.to_owned());
    let folders = folders.into_iter().map(|path| {
        let (game, backup) = own();
        Node::Folder { game, backup, path }
    });
    let files = files.into_iter().map(|path| {
        let (game, backup) = own();
        Node::File { game, backup, path }
    });
    folders.chain(files).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BackupFile;

    fn game(id: &str, name: &str) -> Game {
        Game { id: id.to_owned(), display_name: name.to_owned(), available_sources: 1, ..Game::default() }
    }

    #[test]
    fn filters_combine() {
        let first = Game { catalog_name: "Catalog".to_owned(), enabled: true, snapshot_count: 2, ..game("a", "First") };
        let second = Game { pending_snapshot_count: 1, ..game("b", "Second") };
        let query = Filters { query: " CATALOG ".to_owned(), ..Filters::default() };
        assert!(query.matches(&first, true) && !query.matches(&second, true));
        let strict = Filters { watched: Choice::No, pending: Choice::Yes, backups: Choice::No, ..Filters::default() };
        assert!(!strict.matches(&first, true) && strict.matches(&second, true));
        let watching = Filters { health: Some(Health::NoSaves), ..Filters::default() };
        assert!(watching.active() && !watching.matches(&first, true));
        assert!(strict.active() && !Filters { query: "  ".to_owned(), ..Filters::default() }.active());
    }

    #[test]
    fn health_names_the_most_urgent_need() {
        let lost = Game { available_sources: 0, enabled: true, ..game("lost", "Lost") };
        let late = Game { sync_enabled: true, pending_snapshot_count: 2, ..game("late", "Late") };
        assert_eq!(Health::of(&lost, true), Health::NoSaves);
        assert_eq!(Health::of(&late, true), Health::Pending);
        // Without R2 there is nothing to wait for.
        assert_eq!(Health::of(&late, false), Health::Manual);
        assert_eq!(Health::of(&Game { enabled: true, ..late }, false), Health::Watching);
    }

    #[test]
    fn changed_files_come_before_unchanged_ones() {
        let mut detail = detail(&[("/s", "a.sav"), ("/s", "b.sav"), ("/s", "deep/c.sav"), ("/s", "deep/d.sav")]);
        detail.files[1].state = FileState::Changed;
        let nodes = files("g", "b", "", &FileTree::new(&detail), &detail);
        let paths: Vec<&str> = nodes
            .iter()
            .map(|node| match node {
                Node::Folder { path, .. } | Node::File { path, .. } => path.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(paths, ["deep", "b.sav", "a.sav"]);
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

    #[test]
    fn a_game_counts_as_active_from_its_latest_sign_of_life() {
        let time = |day: u32| Some(format!("2026-12-{day:02}T00:00:00Z"));
        // Backed up today, but last played long ago.
        let archived = Game { last_backup: time(26), last_change: time(1), ..game("a", "A") };
        let saved = Game { last_change: time(24), last_played: time(3), ..game("b", "B") };
        let played = Game { last_change: time(2), last_played: time(25), ..game("c", "C") };
        let games = [archived, saved, played, game("d", "D")];
        let ids: Vec<_> = sorted_games(&games, Sort::Recent).iter().map(|game| game.id.clone()).collect();
        assert_eq!(ids, ["c", "b", "a", "d"]);
        let now = crate::format::parse_time("2026-12-26T00:00:00Z").unwrap();
        assert_eq!(games.map(|game| Age::of(&game, now)), [Age::Month, Age::Week, Age::Week, Age::Older]);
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
}
