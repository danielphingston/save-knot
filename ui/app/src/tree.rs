//! The places a person can zoom into, and how they map to addresses.

/// One item on the canvas. Zooming into a node shows its children.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Node {
    Home,
    Place(Place),
    Game(String),
    Ignored(String),
    Backup { game: String, id: String },
    Folder { game: String, backup: String, path: String },
    File { game: String, backup: String, path: String },
    Event(usize),
    OlderEvents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    Library,
    Activity,
    Cloud,
    Device,
    Discovery,
    Ignored,
}

impl Place {
    pub const ALL: [Self; 6] =
        [Self::Library, Self::Activity, Self::Cloud, Self::Device, Self::Discovery, Self::Ignored];

    pub fn title(self) -> &'static str {
        match self {
            Self::Library => "Game saves",
            Self::Activity => "Activity",
            Self::Cloud => "Cloudflare R2",
            Self::Device => "This device",
            Self::Discovery => "Find games",
            Self::Ignored => "Ignored games",
        }
    }
}

/// Which field of cards a node opens. Each kind remembers its own arrangement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Places,
    Library,
    Backups,
    Files,
    Events,
    Ignored,
    /// A page of controls or a single item: nothing further to zoom into.
    Leaf,
}

impl Node {
    pub fn field(&self) -> Field {
        match self {
            Self::Home => Field::Places,
            Self::Place(Place::Library) => Field::Library,
            Self::Place(Place::Activity) => Field::Events,
            Self::Place(Place::Ignored) => Field::Ignored,
            Self::Game(_) => Field::Backups,
            Self::Backup { .. } | Self::Folder { .. } => Field::Files,
            _ => Field::Leaf,
        }
    }
}

pub fn library() -> Vec<Node> {
    vec![Node::Home, Node::Place(Place::Library)]
}

/// The nodes to pass through on the way to a file inside a backup.
fn file_path(game: &str, backup: &str, path: &str) -> Vec<Node> {
    let mut nodes = library();
    nodes.push(Node::Game(game.to_owned()));
    nodes.push(Node::Backup { game: game.to_owned(), id: backup.to_owned() });
    // Folders on the way are filled in once the file list is known.
    nodes.push(Node::File { game: game.to_owned(), backup: backup.to_owned(), path: path.to_owned() });
    nodes
}

/// Reads a location hash. Unknown or damaged addresses open the library.
pub fn parse_route(hash: &str) -> Vec<Node> {
    let trimmed = hash.trim_start_matches('#').trim_start_matches('/');
    let parts: Option<Vec<String>> = trimmed.split('/').map(decode).collect();
    let Some(parts) = parts else {
        return library();
    };
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let place = |place| vec![Node::Home, Node::Place(place)];
    match parts.as_slice() {
        ["home"] => vec![Node::Home],
        ["activity"] => place(Place::Activity),
        ["settings", "r2"] => place(Place::Cloud),
        ["settings"] | ["settings", "device"] => place(Place::Device),
        ["settings", "find"] => place(Place::Discovery),
        ["ignored"] => place(Place::Ignored),
        ["games", game] if !game.is_empty() => {
            let mut path = library();
            path.push(Node::Game((*game).to_owned()));
            path
        }
        ["games", game, backup] if !game.is_empty() && !backup.is_empty() => {
            let mut path = file_path(game, backup, "");
            path.pop();
            path
        }
        ["games", game, backup, file] if !game.is_empty() && !backup.is_empty() => file_path(game, backup, file),
        _ => library(),
    }
}

pub fn route(path: &[Node]) -> String {
    match path.last() {
        None | Some(Node::Home) => "#/home".to_owned(),
        Some(Node::Place(place)) => match place {
            Place::Library => "#/games",
            Place::Activity => "#/activity",
            Place::Cloud => "#/settings/r2",
            Place::Device => "#/settings",
            Place::Discovery => "#/settings/find",
            Place::Ignored => "#/ignored",
        }
        .to_owned(),
        Some(Node::Game(game)) => format!("#/games/{}", encode(game)),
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
        let game = "game/id ü".to_owned();
        let backup = Node::Backup { game: game.clone(), id: "b1".to_owned() };
        let mut paths = vec![vec![Node::Home]];
        paths.extend(Place::ALL.map(|place| vec![Node::Home, Node::Place(place)]));
        let mut path = library();
        path.push(Node::Game(game.clone()));
        paths.push(path.clone());
        path.push(backup);
        paths.push(path.clone());
        path.push(Node::File { game, backup: "b1".to_owned(), path: "saves/a b.dat".to_owned() });
        paths.push(path);
        for path in paths {
            assert_eq!(parse_route(&route(&path)), path);
        }
    }

    #[test]
    fn keeps_existing_addresses_working() {
        assert_eq!(parse_route("#/games/game%2Fid").last(), Some(&Node::Game("game/id".to_owned())));
        assert_eq!(parse_route("#/settings/r2").last(), Some(&Node::Place(Place::Cloud)));
        assert_eq!(parse_route("#/settings").last(), Some(&Node::Place(Place::Device)));
        assert_eq!(parse_route("#/activity").last(), Some(&Node::Place(Place::Activity)));
    }

    #[test]
    fn damaged_addresses_open_the_library() {
        for hash in ["", "#/unknown", "#/games/%ZZ", "#/games/%F", "#/games/", "#/games/%FF"] {
            assert_eq!(parse_route(hash), library(), "{hash}");
        }
    }
}
