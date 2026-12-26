//! Dialogs and the settings that need typing.

use egui::{Align, Layout, RichText, TextEdit, Ui, vec2};

use crate::command::{Command, DeviceForm, FolderFor, GameEdit, R2Form, lines};
use crate::describe::{Act, Button, Dialog, Weight};
use crate::model::{Automation, GameDetail, Status};
use crate::paint::button;
use crate::platform::PickedFile;
use crate::store::{Key, Store};
use crate::theme::{self, Accent};
use crate::tree::Place;

/// What a form asks its surroundings to do.
#[allow(clippy::large_enum_variant, reason = "at most one exists per frame")]
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Act(Act),
    PickPicture,
}

/// Settings being edited. A draft follows the saved values until it is
/// touched, so live updates never overwrite typing.
struct Draft<T> {
    saved: T,
    edited: T,
}

impl<T: Clone + PartialEq> Draft<T> {
    fn follow(slot: &mut Option<Self>, saved: T) -> &mut Self {
        let draft = slot.get_or_insert_with(|| Self { saved: saved.clone(), edited: saved.clone() });
        if draft.edited == draft.saved {
            draft.edited = saved.clone();
        }
        draft.saved = saved;
        draft
    }

    fn changed(&self) -> bool {
        self.edited != self.saved
    }
}

#[derive(Default)]
pub struct Drafts {
    r2: Option<Draft<R2Form>>,
    device: Option<Draft<DeviceForm>>,
    automation: Option<Draft<Automation>>,
}

impl Drafts {
    /// Drops what was typed once it has been saved. The secret is never kept.
    pub fn saved(&mut self, command: &Command) {
        match command {
            Command::ConnectR2(_) | Command::DisconnectR2 => self.r2 = None,
            Command::SaveDevice { .. } => self.device = None,
            Command::SaveAutomation(_) => self.automation = None,
            _ => {}
        }
    }

    pub fn folder_picked(&mut self, path: &str) {
        if let Some(draft) = &mut self.device {
            draft.edited.backup_dir = path.to_owned();
        }
    }
}

fn r2_form(status: &Status) -> R2Form {
    R2Form {
        account_id: status.r2.account_id.clone(),
        bucket: status.r2.bucket.clone(),
        access_key_id: status.r2.access_key_id.clone(),
        secret: String::new(),
        prefix: if status.r2.prefix.is_empty() { "saveknot".to_owned() } else { status.r2.prefix.clone() },
    }
}

fn device_form(status: &Status) -> DeviceForm {
    DeviceForm {
        backup_dir: status.local_backup_dir.clone(),
        launch_at_login: status.launch_at_login,
        keep: if status.retention_keep == 0 { 50 } else { status.retention_keep },
        steam_roots: status.steam_roots.join("\n"),
        epic_manifests: status.epic_manifests.join("\n"),
        gog_roots: status.gog_roots.join("\n"),
        custom_manifests: status.custom_manifests.join("\n"),
    }
}

fn help(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(theme::TEXT_FAINT));
}

fn label(ui: &mut Ui, text: &str) -> egui::Response {
    ui.label(RichText::new(text).size(13.0).color(theme::TEXT_SOFT))
}

fn input(ui: &mut Ui, name: &str, value: &mut String, hint: &str) -> egui::Response {
    let label = label(ui, name);
    ui.add(TextEdit::singleline(value).hint_text(hint).desired_width(f32::INFINITY).margin(vec2(9.0, 7.0)))
        .labelled_by(label.id)
}

fn area(ui: &mut Ui, name: &str, value: &mut String, hint: &str) {
    let label = label(ui, name);
    ui.add(
        TextEdit::multiline(value).hint_text(hint).desired_rows(2).desired_width(f32::INFINITY).margin(vec2(9.0, 7.0)),
    )
    .labelled_by(label.id);
}

fn number(ui: &mut Ui, name: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>, suffix: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(value).range(range).suffix(suffix).speed(0.2));
        label(ui, name);
    });
}

fn switch(ui: &mut Ui, on: &mut bool, name: &str, text: &str) {
    ui.checkbox(on, RichText::new(name).color(theme::TEXT));
    if !text.is_empty() {
        help(ui, text);
    }
}

/// Buttons on the right, the main one first in reading order.
fn footer(ui: &mut Ui, buttons: &[Button], accent: Accent) -> Option<usize> {
    let mut pressed = None;
    ui.add_space(6.0);
    crate::paint::centered(ui, "footer", |ui| {
        for (index, item) in buttons.iter().enumerate() {
            if button(ui, item, accent) {
                pressed = Some(index);
            }
        }
    });
    pressed
}

fn save(label: &str, command: Command, enabled: bool) -> Button {
    Button::new(label, Act::Run(command)).weight(Weight::Primary).enabled(enabled)
}

pub fn has_form(place: Place) -> bool {
    matches!(place, Place::Cloud | Place::Schedule | Place::Storage)
}

pub fn settings(ui: &mut Ui, place: Place, drafts: &mut Drafts, store: &Store, accent: Accent, asks: &mut Vec<Ask>) {
    match place {
        Place::Cloud => cloud(ui, drafts, store, accent, asks),
        Place::Schedule => automation(ui, drafts, store, accent, asks),
        Place::Storage => device(ui, drafts, store, accent, asks),
        _ => {}
    }
}

/// Two fields side by side, or below each other where that is too narrow.
fn pair<T>(ui: &mut Ui, first: impl FnOnce(&mut Ui, &mut T), second: impl FnOnce(&mut Ui, &mut T), form: &mut T) {
    if ui.available_width() < 300.0 {
        first(ui, form);
        second(ui, form);
        return;
    }
    ui.columns_const(|[left, right]| {
        first(left, form);
        second(right, form);
    });
}

fn cloud(ui: &mut Ui, drafts: &mut Drafts, store: &Store, accent: Accent, asks: &mut Vec<Ask>) {
    let draft = Draft::follow(&mut drafts.r2, r2_form(&store.status));
    let form = &mut draft.edited;
    pair(
        ui,
        |ui, form| drop(input(ui, "Account ID", &mut form.account_id, "")),
        |ui, form| drop(input(ui, "Bucket", &mut form.bucket, "")),
        form,
    );
    pair(
        ui,
        |ui, form| drop(input(ui, "Access key ID", &mut form.access_key_id, "")),
        |ui, form| {
            let label = label(ui, "Secret access key");
            let secret = TextEdit::singleline(&mut form.secret).password(true);
            ui.add(secret.desired_width(f32::INFINITY).margin(vec2(9.0, 7.0))).labelled_by(label.id);
        },
        form,
    );
    help(ui, "Kept in your operating system's credential vault, never in SaveKnot's own files.");
    input(ui, "Folder in the bucket", &mut form.prefix, "saveknot");
    let connecting = store.any_job(|command| matches!(command, Command::ConnectR2(_)));
    let complete = [&form.account_id, &form.bucket, &form.access_key_id, &form.secret]
        .iter()
        .all(|value| !value.trim().is_empty());
    let text = if connecting { "Connecting…" } else { "Test and connect" };
    let command = Command::ConnectR2(form.clone());
    if footer(ui, &[save(text, command.clone(), complete && !connecting)], accent).is_some() {
        asks.push(Ask::Act(Act::Run(command)));
    }
}

fn automation(ui: &mut Ui, drafts: &mut Drafts, store: &Store, accent: Accent, asks: &mut Vec<Ask>) {
    let draft = Draft::follow(&mut drafts.automation, store.status.automation.clone());
    let changed = draft.changed();
    let form = &mut draft.edited;
    switch(
        ui,
        &mut form.periodic_sync_enabled,
        "Sync watched games on a schedule",
        if store.status.r2_configured {
            "Checks for changes, backs them up and uploads what is waiting. Nothing is sent when nothing changed."
        } else {
            "Saved now, and starts once R2 is connected."
        },
    );
    number(ui, "between checks", &mut form.sync_interval_minutes, 1..=10_080, " min");
    ui.add_space(4.0);
    switch(
        ui,
        &mut form.periodic_discovery_enabled,
        "Look for new games on a schedule",
        "Scans Steam, Epic, GOG and known save folders on this device.",
    );
    number(ui, "between scans", &mut form.discovery_interval_minutes, 5..=43_200, " min");
    let command = Command::SaveAutomation(form.clone());
    let ready = changed && !store.busy(&command);
    if footer(ui, &[save("Save schedule", command.clone(), ready)], accent).is_some() {
        asks.push(Ask::Act(Act::Run(command)));
    }
}

fn browse(ui: &mut Ui, store: &Store, target: FolderFor, accent: Accent, asks: &mut Vec<Ask>) {
    let command = Command::PickFolder(target);
    let busy = store.busy(&command);
    let item = Button::new(if busy { "Choosing…" } else { "Browse…" }, Act::Run(command.clone())).enabled(!busy);
    if button(ui, &item, accent) {
        asks.push(Ask::Act(Act::Run(command)));
    }
}

fn device(ui: &mut Ui, drafts: &mut Drafts, store: &Store, accent: Accent, asks: &mut Vec<Ask>) {
    let draft = Draft::follow(&mut drafts.device, device_form(&store.status));
    let changed = draft.changed();
    let rescan = lines(&draft.edited.custom_manifests) != lines(&draft.saved.custom_manifests);
    let form = &mut draft.edited;
    input(ui, "Local backup folder", &mut form.backup_dir, "");
    browse(ui, store, FolderFor::Backups, accent, asks);
    number(ui, "backups kept per game", &mut form.keep, 1..=10_000, "");
    switch(
        ui,
        &mut form.launch_at_login,
        "Launch when I sign in",
        "Keeps automatic backups running without opening SaveKnot yourself.",
    );
    egui::CollapsingHeader::new(RichText::new("Launchers in unusual places").color(theme::TEXT_SOFT))
        .id_salt("launchers")
        .show(ui, |ui| {
            help(ui, "Only needed when SaveKnot does not find a launcher by itself. One full path per line.");
            area(ui, "Extra Steam folders", &mut form.steam_roots, "");
            area(ui, "Extra Epic manifest folders", &mut form.epic_manifests, "");
            area(ui, "Extra GOG game folders", &mut form.gog_roots, "");
            area(ui, "Custom Ludusavi manifests", &mut form.custom_manifests, "A file path or https:// address");
            help(ui, "Changing manifests starts a new game scan.");
        });
    let command = Command::SaveDevice { form: form.clone(), rescan };
    let busy = store.any_job(|command| matches!(command, Command::SaveDevice { .. }));
    let ready = changed && !busy && !form.backup_dir.trim().is_empty();
    if footer(ui, &[save("Save device settings", command.clone(), ready)], accent).is_some() {
        asks.push(Ask::Act(Act::Run(command)));
    }
}

pub fn edit_game(detail: &GameDetail) -> Dialog {
    Dialog::EditGame(Box::new(GameEdit {
        game: detail.game.id.clone(),
        display_name: detail.game.display_name.clone(),
        notes: detail.game.notes.clone(),
        enabled: detail.game.enabled,
        sync_enabled: detail.game.sync_enabled,
        catalog_id: None,
        policy: detail.policy.clone(),
        picture: None,
    }))
}

/// Text typed into the open dialog that is not part of its command.
#[derive(Default)]
pub struct Extra {
    pub catalog: Option<String>,
    catalog_typed_at: f64,
    /// Focus the first field once.
    focused: bool,
}

impl Dialog {
    /// Whether `command` finishing means this dialog is done.
    pub fn closes_after(&self, command: &Command) -> bool {
        matches!(
            (self, command),
            (Self::AddGame { .. }, Command::AddGame { .. })
                | (Self::AddLocation { .. }, Command::AddLocation { .. })
                | (Self::AddExclusion { .. }, Command::AddExclusion { .. })
                | (Self::EditGame(_), Command::EditGame(_) | Command::RemovePicture { .. })
        )
    }

    pub fn folder_picked(&mut self, target: FolderFor, chosen: &str) {
        match (self, target) {
            (Self::AddGame { path, name }, FolderFor::NewGame) => {
                if name.trim().is_empty() {
                    *name = chosen.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("").to_owned();
                }
                *path = chosen.to_owned();
            }
            (Self::AddLocation { path, .. }, FolderFor::NewLocation) => *path = chosen.to_owned(),
            _ => {}
        }
    }

    pub fn picture_picked(&mut self, file: PickedFile) {
        if let Self::EditGame(edit) = self {
            edit.picture = Some(file);
        }
    }
}

/// Draws the dialog's contents. Returns false once it should close.
pub fn dialog(
    ui: &mut Ui,
    dialog: &mut Dialog,
    extra: &mut Extra,
    store: &mut Store,
    accent: Accent,
    asks: &mut Vec<Ask>,
) -> bool {
    ui.set_width(ui.ctx().content_rect().width().min(500.0) - 48.0);
    ui.spacing_mut().item_spacing.y = 8.0;
    let mut open = true;
    let first = !std::mem::replace(&mut extra.focused, true);
    let focus = |response: egui::Response| {
        if first {
            response.request_focus();
        }
        response
    };
    let title = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).font(theme::bold(20.0)).color(theme::TEXT));
    let entered = |ui: &Ui, response: &egui::Response| {
        response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
    };
    match dialog {
        Dialog::Confirm { title: name, text, action, command } => {
            title(ui, name);
            ui.label(RichText::new(text.as_str()).color(theme::TEXT_SOFT));
            let close = Button::new("Cancel", Act::Retry);
            let weight = if matches!(command, Command::Restore { .. }) { Weight::Primary } else { Weight::Danger };
            let run = Button::new(action.as_str(), Act::Run(command.clone())).weight(weight);
            ui.add_space(4.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, &run, accent) {
                    asks.push(Ask::Act(run.act.clone()));
                    open = false;
                }
                open &= !button(ui, &close, accent);
            });
        }
        Dialog::AddGame { name, path } => {
            title(ui, "Add a game");
            focus(input(ui, "Name", name, ""));
            let typed = input(ui, "Save folder or file", path, "Choose a folder or type a full path");
            browse(ui, store, FolderFor::NewGame, accent, asks);
            help(ui, "You can add more locations afterwards.");
            let command = Command::AddGame { name: name.trim().to_owned(), path: path.trim().to_owned() };
            let ready = !name.trim().is_empty() && !path.trim().is_empty() && !store.busy(&command);
            submit(ui, "Add game", command, ready, entered(ui, &typed), accent, asks, &mut open);
        }
        Dialog::AddLocation { game, path } => {
            title(ui, "Add save location");
            help(ui, &store.game_name(game));
            let typed = focus(input(ui, "Save folder or file", path, "Choose a folder or type a full path"));
            browse(ui, store, FolderFor::NewLocation, accent, asks);
            let command = Command::AddLocation { game: game.clone(), path: path.trim().to_owned() };
            let ready = !path.trim().is_empty() && !store.busy(&command);
            submit(ui, "Add location", command, ready, entered(ui, &typed), accent, asks, &mut open);
        }
        Dialog::AddExclusion { game, pattern } => {
            title(ui, "Skip files");
            help(ui, &store.game_name(game));
            let typed = focus(input(ui, "Pattern", pattern, "**/*.tmp"));
            help(ui, "Matched against file paths, for example **/settings.json or **/*.tmp");
            let command = Command::AddExclusion { game: game.clone(), pattern: pattern.trim().to_owned() };
            let ready = !pattern.trim().is_empty() && !store.busy(&command);
            submit(ui, "Skip these files", command, ready, entered(ui, &typed), accent, asks, &mut open);
        }
        Dialog::EditGame(edit) => {
            title(ui, "Customize");
            egui::ScrollArea::vertical()
                .max_height(ui.ctx().content_rect().height() * 0.62)
                .show(ui, |ui| edit_fields(ui, edit, extra, store, accent, asks));
            let ready = !edit.display_name.trim().is_empty()
                && !store.any_job(|command| matches!(command, Command::EditGame(_)));
            submit(ui, "Save changes", Command::EditGame(edit.clone()), ready, false, accent, asks, &mut open);
        }
        Dialog::Keys => {
            title(ui, "Getting around");
            egui::Grid::new("keys").num_columns(2).spacing(vec2(20.0, 8.0)).show(ui, |ui| {
                for (keys, meaning) in [
                    ("Scroll or pinch", "Zoom in and out, as deep as a single file"),
                    ("Click", "Fly to something"),
                    ("Drag", "Turn the orbits, or move around while zoomed in"),
                    ("Arrow keys", "Choose something in orbit"),
                    ("Enter", "Fly to what is chosen"),
                    ("Page up, down", "Go to the next one on the same orbit"),
                    ("Esc", "Go back out"),
                    ("/", "Search games"),
                    ("S", "Change which games are closest"),
                    ("Space", "Stop or start the orbits"),
                ] {
                    ui.label(RichText::new(keys).font(theme::mono(12.5)).color(accent.color()));
                    ui.label(RichText::new(meaning).color(theme::TEXT_SOFT));
                    ui.end_row();
                }
            });
            open &= footer(ui, &[Button::new("Close", Act::Retry)], accent).is_none();
        }
    }
    open
}

#[expect(clippy::too_many_arguments, reason = "one call shape shared by every dialog")]
fn submit(
    ui: &mut Ui,
    text: &str,
    command: Command,
    ready: bool,
    entered: bool,
    accent: Accent,
    asks: &mut Vec<Ask>,
    open: &mut bool,
) {
    ui.add_space(4.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let pressed = button(ui, &save(text, command.clone(), ready), accent);
        if ready && (pressed || entered) {
            asks.push(Ask::Act(Act::Run(command)));
        }
        *open &= !button(ui, &Button::new("Cancel", Act::Retry), accent);
    });
}

fn edit_fields(
    ui: &mut Ui,
    edit: &mut GameEdit,
    extra: &mut Extra,
    store: &mut Store,
    accent: Accent,
    asks: &mut Vec<Ask>,
) {
    let Some(detail) = store.details.get(&edit.game).cloned() else { return };
    input(ui, "Name", &mut edit.display_name, "");
    area(ui, "Notes", &mut edit.notes, "");
    switch(ui, &mut edit.enabled, "Watch for changes and back up automatically", "");
    let note = if store.status.r2_configured { "" } else { "Takes effect once R2 is connected." };
    switch(ui, &mut edit.sync_enabled, "Sync this game's backups to R2", note);
    ui.horizontal(|ui| {
        label(ui, "Picture");
        if button(ui, &Button::new("Choose picture…", Act::Retry), accent) {
            asks.push(Ask::PickPicture);
        }
        if detail.game.image.starts_with("/artwork/") {
            let command = Command::RemovePicture { game: edit.game.clone() };
            let item = Button::new("Remove picture", Act::Run(command.clone()))
                .weight(Weight::Danger)
                .enabled(!store.busy(&command));
            if button(ui, &item, accent) {
                asks.push(Ask::Act(item.act));
            }
        }
    });
    if let Some(picture) = &edit.picture {
        help(ui, &format!("{} will be used once you save.", picture.name));
    }
    egui::CollapsingHeader::new(RichText::new("Backup timing and game match").color(theme::TEXT_SOFT))
        .id_salt("advanced")
        .show(ui, |ui| {
            number(ui, "wait after a change", &mut edit.policy.quiet_seconds, 1..=86_400, " s");
            number(ui, "least time between backups", &mut edit.policy.min_gap_seconds, 0..=604_800, " s");
            number(ui, "longest wait", &mut edit.policy.max_dirty_seconds, 1..=604_800, " s");
            catalog_field(ui, edit, extra, store, &detail);
        });
}

fn catalog_field(ui: &mut Ui, edit: &mut GameEdit, extra: &mut Extra, store: &mut Store, detail: &GameDetail) {
    const TYPING_PAUSE: f64 = 0.35;
    let now = ui.input(|input| input.time);
    let text = extra.catalog.get_or_insert_with(|| detail.game.catalog_id.clone());
    if input(ui, "Game catalog match", text, "Search titles").changed() {
        extra.catalog_typed_at = now;
    }
    let query = text.trim().to_owned();
    edit.catalog_id = (!query.is_empty() && query != detail.game.catalog_id).then(|| query.clone());
    help(
        ui,
        if detail.game.store == "custom" {
            "Links this game to a Ludusavi title. Your own save locations stay as they are."
        } else {
            "Change this only when SaveKnot matched the wrong game."
        },
    );
    if edit.catalog_id.is_none() {
        return;
    }
    // Ask the local catalog once typing pauses, not for every letter.
    let pause = now - extra.catalog_typed_at;
    if pause < TYPING_PAUSE {
        ui.ctx().request_repaint_after_secs((TYPING_PAUSE - pause) as f32 + 0.02);
        return;
    }
    store.want(Key::Catalog(query.clone()), true);
    let mut chosen = None;
    if let Some(choices) = store.catalog.get(&query) {
        ui.horizontal_wrapped(|ui| {
            for choice in choices.iter().filter(|choice| choice.id != query).take(6) {
                let name = if choice.name.is_empty() { &choice.id } else { &choice.name };
                if ui.button(RichText::new(name).size(12.5)).clicked() {
                    chosen = Some(choice.id.clone());
                }
            }
        });
    }
    if chosen.is_some() {
        extra.catalog = chosen;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_survives_live_updates() {
        let mut slot = None;
        assert_eq!(Draft::follow(&mut slot, 1).edited, 1);
        assert_eq!(Draft::follow(&mut slot, 2).edited, 2, "an untouched draft follows the saved value");
        Draft::follow(&mut slot, 2).edited = 9;
        let draft = Draft::follow(&mut slot, 3);
        assert_eq!((draft.edited, draft.changed()), (9, true));
        assert!(!Draft::follow(&mut slot, 9).changed(), "saving the same value settles the draft");
    }

    #[test]
    fn a_chosen_folder_suggests_the_name() {
        let mut dialog = Dialog::AddGame { name: String::new(), path: String::new() };
        dialog.folder_picked(FolderFor::NewGame, "C:\\Saves\\Hades\\");
        assert_eq!(dialog, Dialog::AddGame { name: "Hades".to_owned(), path: "C:\\Saves\\Hades\\".to_owned() });
        dialog.folder_picked(FolderFor::NewLocation, "/other");
        assert!(matches!(dialog, Dialog::AddGame { path, .. } if path.ends_with("Hades\\")));
    }

    #[test]
    fn the_secret_is_dropped_after_connecting() {
        let mut drafts = Drafts::default();
        Draft::follow(&mut drafts.r2, R2Form::default()).edited.secret = "secret".to_owned();
        drafts.saved(&Command::ConnectR2(R2Form::default()));
        assert!(drafts.r2.is_none());
    }
}
