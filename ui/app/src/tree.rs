//! The places a person can zoom into, and how they map to addresses.

/// One body in the universe. Its children orbit it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Node {
    Home,
    Place(Place),
    Game(String),
    /// Where a game's saves are, and which files are left out.
    Locations(String),
    Skipped(String),
    Ignored(String),
    Backup {
        game: String,
        id: String,
    },
    Folder {
        game: String,
        backup: String,
        path: String,
    },
    File {
        game: String,
        backup: String,
        path: String,
    },
    Event(usize),
    OlderEvents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    /// The center everything else orbits.
    Library,
    Activity,
    Cloud,
    Schedule,
    Storage,
    Look,
    Discovery,
    Ignored,
}

impl Place {
    /// The places on the innermost orbit.
    pub const ORBIT: [Self; 7] =
        [Self::Activity, Self::Cloud, Self::Schedule, Self::Storage, Self::Look, Self::Discovery, Self::Ignored];

    pub fn title(self) -> &'static str {
        match self {
            Self::Library => "Library",
            Self::Activity => "Activity",
            Self::Cloud => "Cloudflare R2",
            Self::Schedule => "Schedule",
            Self::Storage => "Storage",
            Self::Look => "Appearance",
            Self::Discovery => "Find games",
            Self::Ignored => "Ignored games",
        }
    }
}

impl Node {
    /// Whether anything can orbit this node.
    pub fn has_orbits(&self) -> bool {
        matches!(
            self,
            Self::Home
                | Self::Game(_)
                | Self::Backup { .. }
                | Self::Folder { .. }
                | Self::Place(Place::Activity | Place::Ignored)
        )
    }
}

/// Where every game orbits.
pub fn home() -> Vec<Node> {
    vec![Node::Home]
}

pub fn game(id: &str) -> Vec<Node> {
    vec![Node::Home, Node::Game(id.to_owned())]
}

pub fn place(place: Place) -> Vec<Node> {
    vec![Node::Home, Node::Place(place)]
}

/// Reads a location hash. Unknown or damaged addresses open the orbits.
pub fn parse_route(hash: &str) -> Vec<Node> {
    let trimmed = hash.trim_start_matches('#').trim_start_matches('/');
    let parts: Option<Vec<String>> = trimmed.split('/').map(decode).collect();
    let Some(parts) = parts else {
        return home();
    };
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let inside = |id: &str, node: Node| {
        let mut path = game(id);
        path.push(node);
        path
    };
    let backup = |id: &str, backup: &str| Node::Backup { game: id.to_owned(), id: backup.to_owned() };
    match parts.as_slice() {
        ["library"] => place(Place::Library),
        ["activity"] => place(Place::Activity),
        ["settings", "r2"] => place(Place::Cloud),
        ["settings", "schedule"] => place(Place::Schedule),
        ["settings"] | ["settings", "device" | "storage"] => place(Place::Storage),
        ["settings", "appearance"] => place(Place::Look),
        ["settings", "find"] => place(Place::Discovery),
        ["ignored"] => place(Place::Ignored),
        ["games", id] if !id.is_empty() => game(id),
        ["games", id, "locations"] => inside(id, Node::Locations((*id).to_owned())),
        ["games", id, "skipped"] => inside(id, Node::Skipped((*id).to_owned())),
        ["games", id, version] if !id.is_empty() && !version.is_empty() => inside(id, backup(id, version)),
        ["games", id, version, file] if !id.is_empty() && !version.is_empty() => {
            let mut path = inside(id, backup(id, version));
            // Folders on the way are filled in once the file list is known.
            path.push(Node::File { game: (*id).to_owned(), backup: (*version).to_owned(), path: (*file).to_owned() });
            path
        }
        _ => home(),
    }
}

pub fn route(path: &[Node]) -> String {
    match path.last() {
        None | Some(Node::Home) => "#/games".to_owned(),
        Some(Node::Place(place)) => match place {
            Place::Library => "#/library",
            Place::Activity => "#/activity",
            Place::Cloud => "#/settings/r2",
            Place::Schedule => "#/settings/schedule",
            Place::Storage => "#/settings/storage",
            Place::Look => "#/settings/appearance",
            Place::Discovery => "#/settings/find",
            Place::Ignored => "#/ignored",
        }
        .to_owned(),
        Some(Node::Game(game)) => format!("#/games/{}", encode(game)),
        Some(Node::Locations(game)) => format!("#/games/{}/locations", encode(game)),
        Some(Node::Skipped(game)) => format!("#/games/{}/skipped", encode(game)),
        Some(Node::Backup { game, id }) => format!("#/games/{}/{}", encode(game), encode(id)),
        Some(Node::Folder { game, backup, .. }) => {
            format!("#/games/{}/{}", encode(game), encode(backup))
        }
        Some(Node::File { game, backup, path }) => {
            format!("#/games/{}/{}/{}", encode(game), encode(backup), encode(path))
        }
        Some(Node::Ignored(_)) => "#/ignored".to_owned(),
        Some(Node::Event(_) | Node::OlderEvents) => "#/activity".to_owned(),
    }
}

pub fn encode(value: &str) -> String {
    use std::fmt::Write as _;
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

fn decode(value: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let digits = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_round_trip() {
        let id = "game/id ü";
        let mut paths = vec![home(), game(id)];
        paths.extend(Place::ORBIT.map(place));
        paths.push(place(Place::Library));
        for node in [Node::Locations(id.to_owned()), Node::Skipped(id.to_owned())] {
            paths.push([game(id), vec![node]].concat());
        }
        let mut path = game(id);
        path.push(Node::Backup { game: id.to_owned(), id: "b1".to_owned() });
        paths.push(path.clone());
        path.push(Node::File { game: id.to_owned(), backup: "b1".to_owned(), path: "saves/a b.dat".to_owned() });
        paths.push(path);
        for path in paths {
            assert_eq!(parse_route(&route(&path)), path);
        }
    }

    #[test]
    fn keeps_existing_addresses_working() {
        assert_eq!(parse_route("#/games"), home());
        assert_eq!(parse_route("#/games/game%2Fid").last(), Some(&Node::Game("game/id".to_owned())));
        assert_eq!(parse_route("#/settings/r2").last(), Some(&Node::Place(Place::Cloud)));
        assert_eq!(parse_route("#/settings").last(), Some(&Node::Place(Place::Storage)));
        assert_eq!(parse_route("#/activity").last(), Some(&Node::Place(Place::Activity)));
    }

    #[test]
    fn damaged_addresses_open_the_orbits() {
        for hash in ["", "#/unknown", "#/games/%ZZ", "#/games/%F", "#/games/", "#/games/%FF"] {
            assert_eq!(parse_route(hash), home(), "{hash}");
        }
    }
}
