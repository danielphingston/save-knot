//! Changes a person can ask for, and the API calls that carry them out.

use serde_json::json;

use crate::model::{Automation, Policy};
use crate::platform::{Body, Method, PickedFile, Request};
use crate::tree::encode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderFor {
    NewGame,
    NewLocation,
    Backups,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameEdit {
    pub game: String,
    pub display_name: String,
    pub notes: String,
    pub enabled: bool,
    pub sync_enabled: bool,
    /// Set only when the match changed.
    pub catalog_id: Option<String>,
    pub policy: Policy,
    pub picture: Option<PickedFile>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct R2Form {
    pub account_id: String,
    pub bucket: String,
    pub access_key_id: String,
    pub secret: String,
    pub prefix: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceForm {
    pub backup_dir: String,
    pub launch_at_login: bool,
    pub keep: u32,
    pub steam_roots: String,
    pub epic_manifests: String,
    pub gog_roots: String,
    pub custom_manifests: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Backup { game: String },
    SyncGame { game: String },
    SyncAll,
    Scan,
    Restore { game: String, backup: String },
    DeleteBackup { game: String, backup: String, remote: bool },
    AddGame { name: String, path: String },
    EditGame(Box<GameEdit>),
    RemovePicture { game: String },
    HideGame { game: String, name: String },
    RestoreGame { game: String },
    AddLocation { game: String, path: String },
    IncludeLocation { game: String, location: String, include: bool },
    RemoveLocation { game: String, location: String },
    AddExclusion { game: String, pattern: String },
    RemoveExclusion { game: String, exclusion: String },
    ConnectR2(R2Form),
    DisconnectR2,
    RefreshR2,
    SaveAutomation(Automation),
    SaveDevice { form: DeviceForm, rescan: bool },
    PickFolder(FolderFor),
    OlderActivity { offset: usize, until: String },
}

/// One API call of a command, named for error messages.
pub struct Step {
    pub label: &'static str,
    pub request: Request,
}

pub fn lines(text: &str) -> Vec<&str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty()).collect()
}

impl Command {
    /// The game whose pages this command changes.
    pub fn game(&self) -> Option<&str> {
        match self {
            Self::Backup { game }
            | Self::SyncGame { game }
            | Self::Restore { game, .. }
            | Self::DeleteBackup { game, .. }
            | Self::RemovePicture { game }
            | Self::HideGame { game, .. }
            | Self::RestoreGame { game }
            | Self::AddLocation { game, .. }
            | Self::IncludeLocation { game, .. }
            | Self::RemoveLocation { game, .. }
            | Self::AddExclusion { game, .. }
            | Self::RemoveExclusion { game, .. } => Some(game),
            Self::EditGame(edit) => Some(&edit.game),
            _ => None,
        }
    }

    /// Whether the other steps should still run after one fails. Device
    /// settings are independent of each other, so one bad value must not lose
    /// the rest.
    pub fn independent_steps(&self) -> bool {
        matches!(self, Self::SaveDevice { .. })
    }

    pub fn steps(&self) -> Vec<Step> {
        let one = |request| vec![Step { label: "", request }];
        let game = |id: &str, rest: &str| format!("/api/games/{}{rest}", encode(id));
        match self {
            Self::Backup { game: id } => one(Request::bare(Method::Post, game(id, "/backup"))),
            Self::SyncGame { game: id } => one(Request::bare(Method::Post, game(id, "/sync"))),
            Self::SyncAll => one(Request::bare(Method::Post, "/api/sync")),
            Self::Scan => one(Request::bare(Method::Post, "/api/discovery")),
            Self::Restore { game: id, backup } => {
                one(Request::bare(Method::Post, game(id, &format!("/restore/{}", encode(backup)))))
            }
            Self::DeleteBackup { game: id, backup, remote } => {
                one(Request::bare(Method::Delete, game(id, &format!("/snapshots/{}?remote={remote}", encode(backup)))))
            }
            Self::AddGame { name, path } => {
                one(Request::json(Method::Post, "/api/games", &json!({ "name": name, "paths": [path] })))
            }
            Self::EditGame(edit) => edit_steps(edit),
            Self::RemovePicture { game: id } => one(Request::bare(Method::Delete, game(id, "/image"))),
            Self::HideGame { game: id, .. } => one(Request::bare(Method::Delete, game(id, ""))),
            Self::RestoreGame { game: id } => one(Request::bare(Method::Post, game(id, "/restore-library"))),
            Self::AddLocation { game: id, path } => {
                one(Request::json(Method::Post, game(id, "/paths"), &json!({ "path": path })))
            }
            Self::IncludeLocation { game: id, location, include } => one(Request::json(
                Method::Patch,
                game(id, &format!("/paths/{}", encode(location))),
                &json!({ "enabled": include }),
            )),
            Self::RemoveLocation { game: id, location } => {
                one(Request::bare(Method::Delete, game(id, &format!("/paths/{}", encode(location)))))
            }
            Self::AddExclusion { game: id, pattern } => {
                one(Request::json(Method::Post, game(id, "/exclusions"), &json!({ "pattern": pattern })))
            }
            Self::RemoveExclusion { game: id, exclusion } => {
                one(Request::bare(Method::Delete, game(id, &format!("/exclusions/{}", encode(exclusion)))))
            }
            Self::ConnectR2(form) => one(Request::json(
                Method::Post,
                "/api/r2",
                &json!({
                    "accountId": form.account_id.trim(),
                    "bucket": form.bucket.trim(),
                    "accessKeyId": form.access_key_id.trim(),
                    "secretAccessKey": form.secret.trim(),
                    "prefix": form.prefix.trim(),
                }),
            )),
            Self::DisconnectR2 => one(Request::bare(Method::Delete, "/api/r2")),
            Self::RefreshR2 => one(Request::bare(Method::Post, "/api/r2/reconcile")),
            Self::SaveAutomation(automation) => {
                one(Request::json(Method::Put, "/api/settings/automation", &json!(automation)))
            }
            Self::SaveDevice { form, rescan } => device_steps(form, *rescan),
            Self::PickFolder(_) => one(Request::bare(Method::Post, "/api/folder")),
            Self::OlderActivity { offset, until } => {
                one(Request::get(format!("/api/activity?offset={offset}&until={}", encode(until))))
            }
        }
    }
}

fn edit_steps(edit: &GameEdit) -> Vec<Step> {
    let path = format!("/api/games/{}", encode(&edit.game));
    let mut steps = vec![Step {
        label: "details",
        request: Request::json(
            Method::Patch,
            path.clone(),
            &json!({
                "displayName": edit.display_name.trim(),
                "notes": edit.notes,
                "enabled": edit.enabled,
                "syncEnabled": edit.sync_enabled,
            }),
        ),
    }];
    if let Some(catalog) = &edit.catalog_id {
        let request = Request::json(Method::Put, format!("{path}/remap"), &json!({ "catalogId": catalog }));
        steps.push(Step { label: "catalog match", request });
    }
    let request = Request::json(Method::Put, format!("{path}/policy"), &json!(edit.policy));
    steps.push(Step { label: "backup timing", request });
    if let Some(picture) = &edit.picture {
        let request = Request {
            method: Method::Post,
            path: format!("{path}/image"),
            body: Body::Picture(picture.clone()),
            picture: false,
        };
        steps.push(Step { label: "picture", request });
    }
    steps
}

fn device_steps(form: &DeviceForm, rescan: bool) -> Vec<Step> {
    let put = |path: &str, body| Request::json(Method::Put, path, &body);
    let mut steps = vec![
        Step { label: "backups kept per game", request: put("/api/settings/retention", json!({ "keep": form.keep })) },
        Step {
            label: "folders",
            request: put(
                "/api/settings/local",
                json!({
                    "localBackupDir": form.backup_dir.trim(),
                    "steamRoots": lines(&form.steam_roots),
                    "epicManifests": lines(&form.epic_manifests),
                    "gogRoots": lines(&form.gog_roots),
                    "customManifests": lines(&form.custom_manifests),
                }),
            ),
        },
        Step {
            label: "launch when I sign in",
            request: put("/api/settings/autostart", json!({ "enabled": form.launch_at_login })),
        },
    ];
    if rescan {
        steps.push(Step { label: "game scan", request: Request::bare(Method::Post, "/api/discovery") });
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(command: &Command) -> Vec<String> {
        command.steps().iter().map(|step| format!("{:?} {}", step.request.method, step.request.path)).collect()
    }

    #[test]
    fn identifiers_are_escaped() {
        let command = Command::DeleteBackup { game: "a/b".to_owned(), backup: "c d".to_owned(), remote: true };
        assert_eq!(paths(&command), ["Delete /api/games/a%2Fb/snapshots/c%20d?remote=true"]);
    }

    #[test]
    fn editing_only_remaps_when_the_match_changed() {
        let mut edit = GameEdit { game: "g".to_owned(), ..GameEdit::default() };
        assert_eq!(
            paths(&Command::EditGame(Box::new(edit.clone()))),
            ["Patch /api/games/g", "Put /api/games/g/policy"]
        );
        edit.catalog_id = Some("Other".to_owned());
        edit.picture = Some(PickedFile { name: "a.png".to_owned(), mime: "image/png".to_owned(), bytes: vec![1] });
        assert_eq!(paths(&Command::EditGame(Box::new(edit))).len(), 4);
    }

    #[test]
    fn device_folders_are_read_line_by_line() {
        let form = DeviceForm { steam_roots: " /a \n\n/b\r\n".to_owned(), ..DeviceForm::default() };
        let steps = Command::SaveDevice { form, rescan: true }.steps();
        assert_eq!(steps.len(), 4);
        let Body::Json(body) = &steps[1].request.body else { panic!("expected JSON") };
        assert!(body.contains(r#""steamRoots":["/a","/b"]"#), "{body}");
    }
}
