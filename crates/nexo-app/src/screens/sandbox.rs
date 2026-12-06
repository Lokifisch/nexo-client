//! The game sandbox's controls, drawn once and used twice: in Settings (the default for every instance)
//! and on an instance's Overview (its own choice). What the sandbox does is in `nexo_core::sandbox`.

use crate::dropdown::dropdown;
use crate::lively::{button, text, toggler};
use crate::theme;
use crate::{App, Message};
use iced::widget::{column, row, Space};
use iced::{Element, Fill};
use nexo_core::sandbox::{self, Access, NetworkMode, SandboxFolder, SandboxPolicy};
use nexo_core::settings::Settings;
use nexo_core::Instance;
use std::path::PathBuf;

/// What an edit applies to.
#[derive(Debug, Clone)]
pub enum Target {
    Global,
    Instance(String),
}

#[derive(Debug, Clone)]
pub enum Edit {
    /// Sandbox on or off. `None` (instances only) follows the default.
    Mode(Option<bool>),
    /// Instances only: its own permissions instead of the default ones.
    Custom(bool),
    Network(NetworkMode),
    Documents(Access),
    Downloads(Access),
    PickFolder,
    AddFolder(PathBuf),
    RemoveFolder(usize),
    FolderWrite(usize, bool),
}

/// Applies a permission edit. The on/off and custom switches are handled by the caller.
pub fn apply(policy: &mut SandboxPolicy, edit: Edit) {
    match edit {
        Edit::Network(mode) => policy.network = mode,
        Edit::Documents(access) => policy.documents = access,
        Edit::Downloads(access) => policy.downloads = access,
        Edit::AddFolder(path) => {
            let (_, _, home) = sandbox::user_folders();
            if !sandbox::is_too_broad(&path, home.as_deref()) && !policy.folders.iter().any(|f| f.path == path) {
                policy.folders.push(SandboxFolder { path, write: false });
            }
        }
        Edit::RemoveFolder(i) if i < policy.folders.len() => {
            policy.folders.remove(i);
        }
        Edit::FolderWrite(i, write) => {
            if let Some(folder) = policy.folders.get_mut(i) {
                folder.write = write;
            }
        }
        Edit::Mode(_) | Edit::Custom(_) | Edit::PickFolder | Edit::RemoveFolder(_) => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ModeChoice {
    Default,
    On,
    Off,
}

impl std::fmt::Display for ModeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Default => "Use the default",
            Self::On => "On",
            Self::Off => "Off",
        })
    }
}

fn row_of<'a>(label: &'a str, help: &'a str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    super::settings::field(label, help, control)
}

/// The permission rows for one policy.
fn permissions<'a>(target: &Target, policy: &'a SandboxPolicy) -> Element<'a, Message> {
    let send = |target: &Target, edit: fn(Access) -> Edit| {
        let target = target.clone();
        move |access| Message::Sandbox(target.clone(), edit(access))
    };
    let (documents, downloads) = (sandbox::user_folders().0.is_some(), sandbox::user_folders().1.is_some());
    let mut col = column![
        row_of(
            "Network",
            "Open: the game reaches everything, including this computer's local services. Approve: a notification asks \
             before the game reaches each new address (web connections only; voice chat and other UDP stop). \
             Closed: no network at all, so servers, skins and downloads stop working.",
            network_chips(target, policy.network),
        ),
        row_of(
            "Documents",
            if documents { "Your Documents folder." } else { "This system has no Documents folder." },
            dropdown(Access::ALL.to_vec(), Some(policy.documents), send(target, Edit::Documents)),
        ),
        row_of(
            "Downloads",
            if downloads { "Your Downloads folder." } else { "This system has no Downloads folder." },
            dropdown(Access::ALL.to_vec(), Some(policy.downloads), send(target, Edit::Downloads)),
        ),
    ]
    .spacing(12);

    let mut folders = column![].spacing(6);
    for (i, folder) in policy.folders.iter().enumerate() {
        let (t1, t2) = (target.clone(), target.clone());
        folders = folders.push(
            row![
                text(folder.path.display().to_string()).size(12).color(theme::text()).width(Fill),
                button(text(if folder.write { "Read and write" } else { "Read only" }).size(12))
                    .padding([5, 9])
                    .style(theme::nav_chip(folder.write))
                    .on_press(Message::Sandbox(t1, Edit::FolderWrite(i, !folder.write))),
                button(text("Remove").size(12))
                    .padding([5, 9])
                    .style(theme::ghost_button)
                    .on_press(Message::Sandbox(t2, Edit::RemoveFolder(i))),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    folders = folders.push(
        button(text("Add a folder…").size(12))
            .padding([5, 9])
            .style(theme::ghost_button)
            .on_press(Message::Sandbox(target.clone(), Edit::PickFolder)),
    );
    col = col.push(row_of("Other folders", "Shared with the game as you choose. Your home folder and above are refused.", folders));
    col.into()
}

fn network_chips<'a>(target: &Target, current: NetworkMode) -> Element<'a, Message> {
    let mut chips = row![].spacing(6);
    for mode in NetworkMode::ALL {
        if mode == NetworkMode::Approve && !cfg!(target_os = "linux") {
            continue;
        }
        let t = target.clone();
        chips = chips.push(
            button(text(mode.label()).size(12))
                .padding([5, 9])
                .style(theme::nav_chip(mode == current))
                .on_press(Message::Sandbox(t, Edit::Network(mode))),
        );
    }
    chips.into()
}

fn warning<'a>() -> Option<Element<'a, Message>> {
    sandbox::available().err().map(|why| text(why).size(12).color(theme::danger()).into())
}

fn blurb<'a>() -> Element<'a, Message> {
    text(
        "Runs the game in a box that hides your files, browser data and other programs from mods. \
         Network access is the weak spot: the game still holds your login, so a hostile mod with network \
         could use it. Set Network to Closed to close that, or Approve to see every address it reaches for.",
    )
    .size(12)
    .color(theme::muted())
    .into()
}

/// Settings screen: the default for every instance.
pub fn global_view(app: &App) -> Element<'_, Message> {
    let settings: &Settings = &app.settings;
    let mut col = column![
        row_of(
            "Sandbox",
            "Off by default. Linux only so far.",
            toggler(settings.sandbox)
                .on_toggle(|on| Message::Sandbox(Target::Global, Edit::Mode(Some(on))))
                .style(theme::toggle),
        ),
        blurb(),
    ]
    .spacing(12);
    if let Some(w) = warning() {
        col = col.push(w);
    }
    col.push(permissions(&Target::Global, &settings.sandbox_policy)).into()
}

/// Instance Overview: this instance's own choice.
pub fn instance_view<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let target = Target::Instance(instance.id.clone());
    let choice = match instance.sandbox {
        None => ModeChoice::Default,
        Some(true) => ModeChoice::On,
        Some(false) => ModeChoice::Off,
    };
    let t = target.clone();
    let mode = dropdown(vec![ModeChoice::Default, ModeChoice::On, ModeChoice::Off], Some(choice), move |c| {
        Message::Sandbox(t.clone(), Edit::Mode(match c {
            ModeChoice::Default => None,
            ModeChoice::On => Some(true),
            ModeChoice::Off => Some(false),
        }))
    });
    let help = if instance.sandbox.is_none() {
        if app.settings.sandbox { "The default is on." } else { "The default is off." }
    } else {
        "Set for this instance only."
    };
    let mut col = column![row_of("Sandbox", help, mode)].spacing(12);
    if instance.sandbox.unwrap_or(app.settings.sandbox) {
        if let Some(w) = warning() {
            col = col.push(w);
        }
        let t = target.clone();
        col = col.push(row_of(
            "Permissions",
            "Follow the default ones from Settings, or set this instance's own.",
            toggler(instance.sandbox_policy.is_some())
                .on_toggle(move |on| Message::Sandbox(t.clone(), Edit::Custom(on)))
                .style(theme::toggle),
        ));
        if let Some(policy) = &instance.sandbox_policy {
            col = col.push(permissions(&target, policy));
        }
    }
    col.push(Space::new().height(2)).into()
}
