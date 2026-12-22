use crate::{pulse, theme};
use crate::{App, Message};
use crate::lively::button;
use crate::dropdown::dropdown;
use crate::lively::scrollable;
use crate::lively::text_input;
use crate::lively::toggler;
use crate::lively::Tint;
use iced::widget::{column, container, image, row, Space};
use crate::lively::text;
use iced::{Element, Fill, Font};
use nexo_core::browse;
use nexo_core::instance::InstalledMod;
use nexo_core::nexo_mod;
use nexo_core::util::human_bytes;
use nexo_core::Instance;
use std::path::PathBuf;

/// The views onto an instance.
///
/// Deliberately the same set the other launchers offer, in the same order:
/// this is the one screen where someone arrives already knowing what they are
/// looking for, and inventing a different vocabulary for it would only make
/// them hunt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tab {
    Overview,
    #[default]
    Content,
    Worlds,
    Logs,
    Files,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Overview, Tab::Content, Tab::Worlds, Tab::Logs, Tab::Files];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Content => "Content",
            Tab::Worlds => "Worlds",
            Tab::Logs => "Logs",
            Tab::Files => "Files",
        }
    }
}

/// Details for a single instance: what it is, how to launch it, and the tabs
/// onto what is inside it.
///
/// The header names the Minecraft and loader versions, so they stay in view
/// whichever tab is open — that is the fact someone checks while looking at a
/// file or a log. The rest of the details (memory, Java, whole-instance
/// actions) live under Overview, where they no longer push every other tab
/// down the screen.
pub fn view<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let running = app.instance_running(&instance.id);

    // First letter of the name, as on the instance list. Always lit here:
    // this is the instance that is open, the one the list would highlight.
    let initial = instance
        .name
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    let tile = container(text(initial).size(16).font(theme::bold()))
        .width(44)
        .height(44)
        .center_x(44)
        .center_y(44)
        .tinted(theme::initial_tile(true));

    let heading = column![
        text(&instance.name).size(20).font(theme::bold()).color(theme::text()),
        text(format!(
            "Minecraft {} · {}{}",
            instance.game_version,
            instance.loader,
            instance
                .loader_version
                .as_deref()
                .map(|v| format!(" {v}"))
                .unwrap_or_default()
        ))
        .size(12)
        .color(theme::muted()),
    ]
    .spacing(2)
    .width(Fill);

    let body = match app.tab {
        Tab::Overview => column![details_card(app, instance, running), super::sandbox::instance_view(app, instance)]
            .spacing(14)
            .height(Fill)
            .into(),
        Tab::Content => content_tab(app, instance),
        Tab::Files => files_tab(app, instance),
        Tab::Worlds => worlds_tab(app, instance),
        Tab::Logs => logs_tab(app, instance),
    };

    let page = column![
        row![tile, heading, launch_control(app, instance, running)]
            .spacing(14)
            .align_y(iced::Center),
        tab_bar(app, instance),
        super::reveal(body, app.tab_content_progress(), app.page_rise),
    ]
    .spacing(14)
    .height(Fill);
    match &app.export_pick {
        Some((id, rows)) if *id == instance.id => iced::widget::stack![page, export_popup(rows)].into(),
        _ => match app.install_ask.iter().find(|q| q.instance == instance.id) {
            Some(queued) => iced::widget::stack![page, install_popup(&queued.plan)].into(),
            None => page.into(),
        },
    }
}

/// Everything an install would add, before any of it is downloaded.
fn install_popup(plan: &[nexo_core::content::PlanItem]) -> Element<'_, Message> {
    let mut list = column![].spacing(8).padding(iced::Padding { right: 14.0, ..Default::default() });
    // Drawn as a tree: each project, then what it pulls in, one step further in.
    let mut rows: Vec<(usize, &nexo_core::content::PlanItem)> = Vec::new();
    let mut open: Vec<(usize, &nexo_core::content::PlanItem)> =
        plan.iter().filter(|i| i.required_by.is_none()).map(|i| (0, i)).collect();
    while let Some((depth, item)) = open.pop() {
        rows.push((depth, item));
        open.extend(plan.iter().filter(|i| i.required_by.as_deref() == Some(&item.project_id)).map(|i| (depth + 1, i)));
    }
    for (depth, item) in rows {
        let mut about = format!("{} · {} downloads", item.version.version_number, compact(item.downloads));
        if item.little_vetted() {
            about.push_str(" · new or little used");
        }
        let branch = if depth > 0 { "└ " } else { "" };
        list = list.push(
            container(
                column![
                    text(format!("{branch}{}", item.title)).size(14).color(theme::text()),
                    text(about).size(11).color(theme::muted()),
                ]
                .spacing(2),
            )
            .padding(iced::Padding { left: 18.0 * depth as f32, ..Default::default() }),
        );
    }
    let card = column![
        text("Install these?").size(15).font(theme::bold()),
        // Bounded, or a long list pushes the buttons off the card.
        container(scrollable(list).height(iced::Shrink)).max_height(300),
        text("Each file is checked against Modrinth's hash. That does not show a mod is safe: it can do anything the game can.")
            .size(11)
            .color(theme::muted()),
        row![
            button(text("Install").size(13)).padding([7, 13]).style(theme::primary_button).on_press(Message::InstallConfirm(true)),
            button(text("Cancel").size(13)).padding([7, 13]).style(theme::ghost_button).on_press(Message::InstallConfirm(false)),
        ]
        .spacing(10),
    ]
    .spacing(12);
    let card = container(card).padding(22).width(460).max_height(520).style(theme::panel);
    iced::widget::opaque(
        container(crate::lively::appear(card))
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .style(theme::veil(0.72)),
    )
}

/// Modal checklist of what goes into the exported pack.
fn export_popup<'a>(rows: &'a [(String, bool)]) -> Element<'a, Message> {
    let mut list = column![].spacing(6).padding(iced::Padding { right: 14.0, ..Default::default() });
    for (i, (name, on)) in rows.iter().enumerate() {
        list = list.push(
            crate::lively::checkbox(*on)
                .label(name.clone())
                .on_toggle(move |_| Message::ExportToggle(i)),
        );
    }
    let mut card = column![
        text("Export which folders and files?").size(15).font(theme::bold()),
        scrollable(list).height(320),
    ]
    .spacing(12);
    if rows.iter().any(|r| r.0 == "config" && r.1) {
        card = card.push(
            text("config/ can contain tokens or webhook URLs. Check it before sharing.")
                .size(11)
                .color(theme::muted()),
        );
    }
    card = card.push(
        row![
            button(text("Export").size(13)).padding([7, 13]).style(theme::ghost_button).on_press(Message::ExportGo),
            button(text("Cancel").size(13)).padding([7, 13]).style(theme::ghost_button).on_press(Message::ExportCancel),
        ]
        .spacing(10),
    );
    let card = container(card).padding(22).width(460).style(theme::panel);
    iced::widget::opaque(
        container(crate::lively::appear(card))
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .style(theme::veil(0.72)),
    )
}

/// The tab strip: compact tabs on one 1px rule, the selected one standing on
/// a lit bar of its own.
fn tab_bar<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let mut bar = row![].spacing(4).align_y(iced::Bottom);

    for tab in Tab::ALL {
        let selected = app.tab == tab;
        let amount = app.motion.get(("tab", tab.label()), if selected { 1.0 } else { 0.0 });

        let mut label = row![text(tab.label()).size(13).font(theme::bold())]
            .spacing(8)
            .align_y(iced::Center);

        // Only for a tab that has actually counted. A badge reading 0 on a
        // directory nobody has opened yet would be a claim, not a number.
        if let Some(count) = app.tab_count(tab, instance) {
            label = label.push(
                container(text(count.to_string()).size(10))
                    .padding([1, 7])
                    .tinted(theme::tab_badge(selected)),
            );
        }

        // Shrink, so each tab is as wide as its label; the underline fills
        // that width and no more.
        bar = bar.push(
            column![
                button(label)
                    .padding([9, 16])
                    .style(theme::tab_button(amount))
                    .on_press(Message::SelectTab(tab)),
                super::tab_underline(amount),
            ]
            .width(iced::Shrink),
        );
    }

    column![
        bar,
        container(Space::new().width(Fill).height(1)).style(theme::divider),
    ]
    .into()
}

/// What is installed, and the two ways to install more.
fn content_tab<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    if app.browsing {
        return browser(app, instance);
    }
    scrollable(
        column![nexo_mod_card(app, instance), installed_card(app, instance)]
            .spacing(14)
            .width(Fill),
    )
    .height(Fill)
    .into()
}

/// Play, plus a Stop per running session. Play stays available while games
/// run so another account can be launched into the same instance; with more
/// than one account signed in a picker chooses which.
fn launch_control<'a>(
    app: &'a App,
    instance: &'a Instance,
    _running: bool,
) -> Element<'a, Message> {
    let signed_in = app.active_account().is_some();

    let mut col = column![].spacing(8).align_x(iced::Alignment::End);

    for (key, name) in app.instance_sessions(&instance.id) {
        col = col.push(
            row![
                text(name).size(12).color(theme::mint()),
                button(text("STOP").size(12).font(theme::bold()).center())
                    .width(96)
                    .padding([10, 0])
                    .style(theme::stop_button)
                    .on_press(Message::Stop(key)),
            ]
            .spacing(10)
            .align_y(iced::Center),
        );
    }

    let label = if app.is_busy() { "PREPARING…" } else { "PLAY" };

    // The picked account, falling back to the active one if it was signed out.
    let chosen = app
        .launch_account
        .get(&instance.id)
        .and_then(|u| app.accounts.iter().find(|a| &a.uuid == u))
        .or_else(|| app.active_account());
    let chosen_uuid = chosen.map(|a| a.uuid.clone());

    // Padded rather than fixed-width: "PREPARING…" must fit the same button,
    // and at this padding "PLAY" comes out at the mockup's 96px.
    let play = button(crate::lively::changed(label, text(label).size(12).font(theme::bold()).center()))
        .padding([11, 32])
        // The one place the full ramp is spent — see `theme::hero_button`.
        .style(theme::hero_button)
        // Launching without an account fails deep in the pipeline, so the
        // button is disabled until there is one.
        .on_press_maybe(
            (!app.is_busy() && signed_in)
                .then(|| Message::Launch(instance.id.clone(), chosen_uuid)),
        );

    if app.accounts.len() > 1 {
        let id = instance.id.clone();
        let names: Vec<String> = app.accounts.iter().map(|a| a.username.clone()).collect();
        let picker = dropdown(names, chosen.map(|a| a.username.clone()), move |name: String| {
            let uuid = app
                .accounts
                .iter()
                .find(|a| a.username == name)
                .map(|a| a.uuid.clone())
                .unwrap_or_default();
            Message::PickLaunchAccount(id.clone(), uuid)
        })
        .text_size(13);
        col = col.push(row![picker, play].spacing(10).align_y(iced::Center));
    } else if signed_in {
        col = col.push(play);
    } else {
        col = col.push(
            column![
                play,
                text("Sign in first").size(11).color(theme::muted()),
            ]
            .spacing(4)
            .align_x(iced::Center),
        );
    }
    col.into()
}

/// The injector. Compatibility is decided by the release's own manifest, so
/// this states what the published build targets rather than assuming.
fn nexo_mod_card<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let installed = nexo_mod::installed(instance);

    let mut body = column![
        row![
            column![
                text("Nexo Mod").size(17).color(theme::text()),
                text("HUDs, emotes, macros and privacy tools.")
                    .size(12)
                    .color(theme::muted()),
            ]
            .spacing(3)
            .width(Fill),
        ]
        .align_y(iced::Center),
    ]
    .spacing(12);

    // Bound with an explicit type: the arms produce different widget types,
    // so inference can't pick one for `push`.
    let section: Element<'a, Message> = match app.release_for_instance(instance) {
        Some(release) => release_section(app, instance, release, installed),

        // Release lookup hasn't landed, or it failed — offer a retry rather
        // than a dead card.
        //
        // The failure has to be said out loud. Reporting the pending line
        // after a failed lookup leaves the card claiming to be working on
        // something it gave up on, and the user waits on it indefinitely
        // rather than pressing the retry sitting right underneath.
        None => {
            let (line, tone) = match (&app.nexo_release_error, installed) {
                (Some(err), _) => (err.clone(), theme::danger()),
                (None, Some(current)) => {
                    (format!("Installed — {}", current.version_number), theme::muted())
                }
                (None, None) => ("Checking for the latest release…".to_string(), theme::muted()),
            };
            let retry = if app.nexo_release_error.is_some() {
                "Try again"
            } else {
                "Check again"
            };
            column![
                text(line).size(12).color(tone),
                button(text(retry).size(13))
                    .padding([7, 13])
                    .style(theme::ghost_button)
                    .on_press(Message::FetchNexoRelease),
            ]
            .spacing(10)
            .into()
        }
    };
    body = body.push(section);

    container(body)
        .padding(18)
        .width(Fill)
        .style(theme::card)
        .into()
}

/// The part of the injector card that needs a resolved release: what's
/// installed, which edition to install, and the one button that acts on it.
fn release_section<'a>(
    app: &'a App,
    instance: &'a Instance,
    release: &'a nexo_mod::Release,
    installed: Option<&'a InstalledMod>,
) -> Element<'a, Message> {
    // Refuses rather than adapting: installing never changes an instance's
    // loader or Minecraft version. Shown instead of the picker, since there
    // is nothing to pick between if nothing can be installed.
    if installed.is_none()
        && let Some(reason) = release.manifest.incompatibility(instance)
    {
        return column![
            text(reason).size(12).color(theme::muted()),
            button(text("Make a new Nexo instance & play").size(14))
                .padding([8, 17])
                .style(theme::primary_button)
                .on_press_maybe((!app.is_busy()).then_some(Message::QuickSetup)),
        ]
        .spacing(10)
        .into();
    }

    let installed_edition = nexo_mod::installed_edition(instance);
    // What every control below acts on: the user's pick, else what's already
    // installed, else what the release itself prefers. Filtered against what
    // the release actually publishes, so a stale pick can't point at nothing.
    let selected = app
        .nexo_edition
        .or(installed_edition)
        .filter(|edition| release.edition(*edition).is_some())
        .unwrap_or_else(|| release.default_edition());

    let up_to_date = installed.is_some_and(|m| m.version_number == release.manifest.mod_version);

    let status: Element<'a, Message> = match installed {
        Some(current) => {
            let edition = installed_edition.unwrap_or_default();
            if up_to_date {
                text(format!(
                    "Installed — {edition} {} (latest)",
                    current.version_number
                ))
                .size(12)
                .color(theme::mint())
                .into()
            } else {
                text(format!(
                    "Installed — {edition} {} · {} is available",
                    current.version_number, release.manifest.mod_version
                ))
                .size(12)
                .color(theme::text())
                .into()
            }
        }
        None => text(format!(
            "Ready to install: version {} for Minecraft {}",
            release.manifest.mod_version,
            release.manifest.minecraft_version
        ))
        .size(12)
        .color(theme::mint())
        .into(),
    };

    let mut section = column![status].spacing(12);

    // Installed into an instance the published release no longer fits. Every
    // button below is gone in that case, so say why rather than leaving a
    // card that looks broken.
    if let Some(reason) = release.manifest.incompatibility(instance) {
        section = section.push(text(reason).size(11).color(theme::muted()));
        // The usual cause is a release for a newer Minecraft; migrating
        // updates Nexo Mod along with everything else.
        let target = &release.manifest.minecraft_version;
        if release.manifest.loader.eq_ignore_ascii_case(instance.loader.as_str())
            && app.is_newer_version(target, &instance.game_version)
        {
            section = section.push(
                button(text(migrate_label(app, instance, target, " & update")).size(14))
                    .padding([8, 17])
                    .style(theme::primary_button)
                    .on_press_maybe((!app.is_busy() && !app.instance_running(&instance.id)).then(|| {
                        Message::MigrateInstance(instance.id.clone(), target.clone())
                    })),
            );
        }
    }

    // Only worth a picker when the release actually publishes more than one
    // build. Pre-0.5.0 releases have a single jar and get no chooser.
    if release.offers_a_choice() {
        let mut tiles = row![].spacing(10);
        for build in release.editions() {
            tiles = tiles.push(edition_tile(build, selected, installed_edition));
        }

        section = section.push(
            column![
                // Frames the choice as what it is. Which features sit in
                // which jar is the manifest's business — this line is about
                // the consequence, and holds no matter what a release ships.
                text("Not sure? Leave it as it is and press the button. This decides what the mod is allowed to do on a server.")
                    .size(11)
                    .color(theme::muted()),
                tiles,
            ]
            .spacing(8),
        );
    }

    // The two jars declare `breaks` on each other, so this is never an "also
    // install" — say so before the button is pressed.
    if let Some(current) = installed_edition
        && current != selected
    {
        section = section.push(
            text(format!(
                "Installing {selected} removes the {current} jar — Minecraft won't start with both."
            ))
            .size(11)
            .color(theme::muted()),
        );
    }

    let action = match installed_edition {
        // Same edition already there: only an update is left to offer.
        Some(current) if current == selected => (!up_to_date).then(|| "Update".to_string()),
        Some(_) => Some(format!("Switch to {selected}")),
        None if release.offers_a_choice() => Some(format!("Install Nexo Mod ({selected})")),
        None => Some("Install Nexo Mod".to_string()),
    };

    let mut actions = row![].spacing(10);
    if let Some(label) = action
        && release.manifest.supports(instance)
    {
        actions = actions.push(
            button(text(label).size(14))
                .padding([8, 17])
                .style(theme::primary_button)
                .on_press_maybe((!app.is_busy()).then(|| Message::InstallNexoMod {
                    instance: instance.id.clone(),
                    edition: selected,
                })),
        );
    }
    if installed.is_some() {
        actions = actions.push(
            button(text("Remove").size(13))
                .padding([7, 13])
                .style(theme::danger_button)
                .on_press(Message::RemoveNexoMod(instance.id.clone())),
        );
    }

    section.push(actions).into()
}

/// One edition in the picker. The label and the prose come from the release
/// manifest; only the rules line is the launcher's own, because that is the
/// part that has to stay true across releases.
fn edition_tile<'a>(
    build: &'a nexo_mod::ReleaseEdition,
    selected: nexo_mod::Edition,
    installed: Option<nexo_mod::Edition>,
) -> Element<'a, Message> {
    let is_selected = build.edition == selected;

    let mut inner = column![
        text(build.name.as_str()).size(14).color(theme::text()),
        text(build.edition.rules_note())
            .size(11)
            .color(if is_selected { theme::text() } else { theme::muted() }),
    ]
    .spacing(4);

    // Straight from the manifest rather than a copy kept here, which would
    // start lying the first time a release changes what's in a jar.
    if let Some(description) = &build.description {
        inner = inner.push(text(description.as_str()).size(11).color(theme::muted()));
    }
    if installed == Some(build.edition) {
        inner = inner.push(text("Currently installed").size(10).color(theme::mint()));
    }

    button(inner.width(Fill))
        .padding(12)
        .width(Fill)
        .style(if is_selected {
            theme::selected_tile
        } else {
            theme::tile
        })
        .on_press(Message::SelectNexoEdition(build.edition))
        .into()
}

/// What's already in the instance: a filter over the installed list, the two
/// ways to add more, and the entries themselves.
fn installed_card<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let needle = app.content_query.trim().to_lowercase();
    let matches: Vec<_> = instance
        .mods
        .iter()
        .filter(|m| {
            needle.is_empty()
                || m.name.to_lowercase().contains(&needle)
                || m.file_name.to_lowercase().contains(&needle)
        })
        .collect();

    // Searches what is installed, not Modrinth — adding is a separate action.
    let search = text_input("Search installed content…", &app.content_query)
        .on_input(Message::ContentQueryChanged)
        .padding(10)
        .style(theme::input)
        .width(Fill);

    let actions = row![
        button(text("Install from Modrinth").size(13))
            .padding([7, 13])
            .style(theme::primary_button)
            .on_press(Message::OpenModrinthBrowser),
        button(text("Add from file").size(13))
            .padding([7, 13])
            .style(theme::ghost_button)
            .on_press_maybe(
                (!app.is_busy()).then(|| Message::AddFromFile(instance.id.clone()))
            ),
    ]
    .spacing(10);

    let mut body = column![
        row![
            text(format!("Content ({})", instance.mods.len()))
                .size(16)
                .color(theme::text())
                .width(Fill),
            actions,
        ]
        .spacing(12)
        .align_y(iced::Center),
        search,
    ]
    .spacing(12);

    if instance.mods.is_empty() {
        body = body.push(
            text("Nothing installed yet.")
                .size(12)
                .color(theme::muted()),
        );
    } else if matches.is_empty() {
        body = body.push(
            text(format!("Nothing installed matches \"{}\".", app.content_query.trim()))
                .size(12)
                .color(theme::muted()),
        );
    } else {
        for (index, installed) in matches.into_iter().enumerate() {
            body = body.push(super::arrive(app, index,
                row![
                    icon_or_placeholder(app, &installed.project_id, 32.0),
                    column![
                        text(&installed.name).size(14).color(if installed.enabled {
                            theme::text()
                        } else {
                            theme::muted()
                        }),
                        text(&installed.file_name).size(11).color(theme::muted()),
                    ]
                    .spacing(2)
                    .width(Fill),
                    toggler(installed.enabled)
                        .size(18)
                        .style(theme::toggle)
                        .on_toggle_maybe(
                        (!app.is_busy()).then(|| {
                            let (instance_id, project) =
                                (instance.id.clone(), installed.project_id.clone());
                            move |enabled| Message::SetContentEnabled {
                                instance: instance_id.clone(),
                                project: project.clone(),
                                enabled,
                            }
                        })
                    ),
                    text(&installed.version_number).size(12).color(theme::muted()),
                    button(text("Remove").size(12))
                        .padding([5, 10])
                        .style(theme::danger_button)
                        .on_press_maybe((!app.is_busy()).then(|| Message::RemoveContent {
                            instance: instance.id.clone(),
                            project: installed.project_id.clone(),
                        })),
                ]
                .spacing(12)
                .align_y(iced::Center),
            ));
        }
    }

    container(body)
        .padding(18)
        .width(Fill)
        .style(theme::card)
        .into()
}

/// The Modrinth browser, shown in place of the instance's own content view:
/// filters on the left, search and results on the right.
fn browser<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let search = row![
        text_input("Search Modrinth", &app.modrinth_query)
            .on_input(Message::ModrinthQueryChanged)
            .on_submit(Message::SearchContent)
            .padding([10, 12])
            .size(13)
            .style(theme::input)
            .width(Fill),
        // Enter searches too; the button is for whoever reaches for the mouse.
        button(text("Search").size(13))
            .padding([9, 14])
            .style(theme::ghost_button)
            .on_press(Message::SearchContent),
        button(text("Done").size(13))
            .padding([9, 14])
            .style(theme::ghost_button)
            .on_press(Message::CloseModrinthBrowser),
    ]
    .spacing(8)
    .align_y(iced::Center);

    let mut results = column![].spacing(8).width(Fill);
    if app.content_searching {
        results = results.push(text("Searching…").size(12).color(theme::muted()));
    } else if app.content_results.is_empty() {
        results = results.push(
            text("Nothing found for this instance's version and loader.")
                .size(12)
                .color(theme::muted()),
        );
    } else {
        for (index, hit) in app.content_results.iter().enumerate() {
            results = results.push(super::arrive(app, index, result_row(app, instance, hit)));
        }
    }

    row![
        filter_panel(app, instance),
        column![
            search,
            // Room on the right for the overlay scrollbar, which otherwise
            // sits on top of each row's Install button.
            scrollable(container(results).padding(iced::Padding {
                right: 12.0,
                ..iced::Padding::ZERO
            }))
            .height(Fill),
        ]
        .spacing(8)
        .width(Fill)
        .height(Fill),
    ]
    .spacing(16)
    .height(Fill)
    .into()
}

/// Only what the search actually filters on. The project type is the user's
/// choice; the Minecraft version and (for mods) the loader are the
/// instance's, so they show as checked but locked — the list is narrowed by
/// them whether or not they are drawn, and drawing them says why a project
/// someone expected is missing.
fn filter_panel<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    use nexo_core::content::ProjectKind;

    let row_of = |item: crate::lively::Check<'a, Message>| {
        let item: Element<'a, Message> = item.size(16).spacing(10).text_size(13).style(theme::check).into();
        container(item)
            .height(30)
            .align_y(iced::Center)
    };

    let mut list = column![text("FILTERS").size(11).font(theme::bold()).color(theme::muted())]
        .spacing(0)
        .width(Fill);
    list = list.push(Space::new().height(6));

    // One kind at a time — Modrinth installs each into its own folder — so
    // checking one moves the check rather than adding to it.
    for kind in ProjectKind::ALL {
        list = list.push(row_of(
            crate::lively::checkbox(app.content_kind == kind)
                .label(kind.label())
                .on_toggle(move |_| Message::ContentKindChanged(kind)),
        ));
    }

    list = list.push(Space::new().height(8));
    list = list.push(container(Space::new().width(Fill).height(1)).style(theme::divider));
    list = list.push(Space::new().height(8));

    list = list.push(row_of(
        crate::lively::checkbox(true).label(format!("Minecraft {}", instance.game_version)),
    ));
    // Mirrors `Message::SearchContent`, which only narrows mods by loader —
    // packs and shaders are loader-agnostic.
    if app.content_kind == ProjectKind::Mod && instance.loader.modrinth_facet().is_some() {
        list = list.push(row_of(
            crate::lively::checkbox(true).label(instance.loader.to_string()),
        ));
    }

    container(list)
        .padding(14)
        .width(210)
        .style(theme::panel)
        .into()
}

/// One search hit: icon, name and author, one line of description, the
/// download count, and the button that installs it.
fn result_row<'a>(
    app: &'a App,
    instance: &'a Instance,
    hit: &'a nexo_core::modrinth::SearchHit,
) -> Element<'a, Message> {
    let installed = instance.mods.iter().any(|m| m.project_id == hit.project_id);

    let mut name = row![text(&hit.title)
        .size(15)
        .font(theme::bold())
        .color(theme::text())
        .wrapping(iced::widget::text::Wrapping::None)]
        .spacing(6)
        .align_y(iced::Center);
    if let Some(author) = &hit.author {
        name = name.push(
            text(format!("by {author}"))
                .size(12)
                .color(theme::muted())
                .wrapping(iced::widget::text::Wrapping::None),
        );
    }

    // One line, cut at the edge: the row's height is fixed so the list scans
    // as a column of equal rows, and a wrapped description would break that.
    let about = container(
        column![
            name,
            text(&hit.description)
                .size(12)
                .color(theme::muted())
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(3),
    )
    .width(Fill)
    .clip(true);

    let action = if installed {
        button(text("INSTALLED").size(11).font(theme::bold()).center())
            .width(104)
            .padding([10, 0])
            .style(theme::ghost_button)
    } else if let Some(place) = app
        .install_queue
        .iter()
        .position(|q| q.instance == instance.id && q.project == hit.project_id)
    {
        let label = if place == 0 { "INSTALLING…" } else { "QUEUED" };
        button(crate::lively::changed(label, text(label).size(11).font(theme::bold()).center()))
            .width(104)
            .padding([10, 0])
            .style(theme::ghost_button)
    } else if app.planning.iter().any(|(i, p)| *i == instance.id && *p == hit.project_id) {
        button(text("CHECKING…").size(11).font(theme::bold()).center())
            .width(104)
            .padding([10, 0])
            .style(theme::ghost_button)
    } else {
        // Stays clickable during other installs, so a list can be worked down
        // as fast as it can be clicked.
        button(text("INSTALL").size(11).font(theme::bold()).center())
            .width(104)
            .padding([10, 0])
            .style(theme::primary_button)
            .on_press_maybe((!app.other_work()).then(|| Message::InstallProject {
                instance: instance.id.clone(),
                project: hit.project_id.clone(),
            }))
    };

    container(
        row![
            icon_or_initial(app, &hit.project_id, &hit.title, 46.0),
            about,
            text(format!("{} downloads", compact(hit.downloads)))
                .size(12)
                .color(theme::muted()),
            action,
        ]
        .spacing(14)
        .align_y(iced::Center),
    )
    .padding([0, 14])
    .height(76)
    .align_y(iced::Center)
    .width(Fill)
    .style(theme::card)
    .into()
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

/// The instance directory, browsable in place.
///
/// Read-only apart from opening things: this exists so someone can check
/// whether a config landed where they think it did without leaving the
/// launcher, and a file manager is one button away for anything more.
fn files_tab<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let mut header = row![breadcrumb(app)].spacing(10).align_y(iced::Center);

    header = header.push(
        button(text("Open in file manager").size(13))
            .padding([7, 13])
            .style(theme::ghost_button)
            .on_press(Message::OpenFolder(instance.id.clone())),
    );

    let mut list = column![].spacing(2).width(Fill);

    // A folder that has vanished under us is worth saying out loud — the
    // alternative is a listing that silently reads as empty.
    if let Some(err) = &app.files_error {
        list = list.push(text(err.as_str()).size(12).color(theme::danger()));
    } else if app.files.is_empty() {
        list = list.push(
            text(if app.files_at.as_os_str().is_empty() {
                "This instance has no files yet. Installing something or launching it once will fill it in."
            } else {
                "This folder is empty."
            })
            .size(12)
            .color(theme::muted()),
        );
    }

    for (index, entry) in app.files.iter().enumerate() {
        let meta = row![
            text(if entry.is_dir {
                String::new()
            } else {
                human_bytes(entry.size)
            })
            .size(11)
            .color(theme::muted())
            .width(80),
            text(entry.modified.map(ago).unwrap_or_default())
                .size(11)
                .color(theme::muted())
                .width(110),
        ]
        .spacing(10)
        .align_y(iced::Center);

        let label = row![
            // A glyph rather than an icon: it is the one distinction the list
            // has to make at a glance, and it costs no asset.
            text(if entry.is_dir { "▸" } else { "·" })
                .size(13)
                .color(if entry.is_dir {
                    theme::violet()
                } else {
                    theme::muted()
                })
                .width(14),
            text(entry.name.as_str())
                .size(13)
                .color(theme::text())
                .width(Fill),
            meta,
        ]
        .spacing(10)
        .align_y(iced::Center);

        // Directories navigate; files hand off to whatever the OS uses for
        // them. Both are the whole row, since a row-sized target is easier to
        // hit than a word.
        list = list.push(super::arrive(app, index,
            button(label)
                .padding([7, 10])
                .width(Fill)
                .style(theme::row_button(false))
                .on_press(if entry.is_dir {
                    Message::BrowseFiles(entry.rel.clone())
                } else {
                    Message::OpenPath(entry.path.clone())
                }),
        ));
    }

    column![
        header,
        // Room on the right for the overlay scrollbar, which otherwise sits
        // on top of each row's size and timestamp.
        scrollable(container(list).padding(iced::Padding {
            top: 4.0,
            right: 12.0,
            bottom: 4.0,
            left: 0.0,
        }))
        .height(Fill),
    ]
    .spacing(12)
    .height(Fill)
    .into()
}

/// Where the browser is, one clickable segment per level.
fn breadcrumb(app: &App) -> Element<'_, Message> {
    let mut trail = row![].spacing(4).align_y(iced::Center);

    let at_root = app.files_at.as_os_str().is_empty();
    trail = trail.push(
        button(text("Instance").size(13))
            .padding([5, 8])
            .style(theme::row_button(at_root))
            .on_press(Message::BrowseFiles(PathBuf::new())),
    );

    // Each segment gets the path *up to and including itself*, so clicking
    // one goes there rather than to wherever the browser happens to be.
    let mut so_far = PathBuf::new();
    let last = app.files_at.components().count();
    for (index, component) in app.files_at.components().enumerate() {
        so_far.push(component);
        trail = trail.push(text("/").size(12).color(theme::muted()));
        trail = trail.push(
            button(text(component.as_os_str().to_string_lossy().into_owned()).size(13))
                .padding([5, 8])
                .style(theme::row_button(index + 1 == last))
                .on_press(Message::BrowseFiles(so_far.clone())),
        );
    }

    trail.width(Fill).into()
}

// ---------------------------------------------------------------------------
// Worlds
// ---------------------------------------------------------------------------

/// Everywhere this instance can be played: single-player worlds under
/// `saves/`, and the multiplayer list out of `servers.dat`.
///
/// One tab rather than two because that is the question being asked — *where
/// can I go* — and splitting it would mean knowing whether a place is a folder
/// or an address before you can look for it.
fn worlds_tab<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let running = app.instance_running(&instance.id);

    let mut list = column![section_heading(
        "Singleplayer",
        app.worlds.len(),
        None,
    )]
    .spacing(10)
    .width(Fill);

    if app.worlds.is_empty() {
        list = list.push(empty_note(
            "No worlds yet",
            "Worlds appear here once this instance has been played.",
        ));
    }
    for (index, world) in app.worlds.iter().enumerate() {
        list = list.push(super::arrive(app, index, world_row(app, instance, world)));
    }

    // The form is open for a *new* server when it carries no index; an open
    // edit belongs against its own row further down.
    let adding = matches!(&app.server_form, Some(form) if form.editing.is_none());

    list = list.push(Space::new().height(8));
    list = list.push(section_heading(
        "Servers",
        app.servers.len(),
        Some(
            row![
                // Pings happen once per instance, so a server that was down
                // when the tab opened would read as down until the instance is
                // reopened. This is the way to ask again.
                button(text("Refresh").size(12))
                    .padding([6, 12])
                    .style(theme::ghost_button)
                    .on_press(Message::RepingServers),
                button(text(if adding { "Cancel" } else { "Add server" }).size(12))
                    .padding([6, 12])
                    .style(theme::ghost_button)
                    .on_press(if adding {
                        Message::CloseServerForm
                    } else {
                        Message::OpenServerForm(None)
                    }),
            ]
            .spacing(8)
            .into(),
        ),
    ));

    if adding && let Some(form) = &app.server_form {
        list = list.push(crate::lively::appear(server_form(form, running)));
    }

    if app.servers.is_empty() && !adding {
        list = list.push(empty_note(
            "No servers yet",
            "Servers you add in-game show up here, and so does anything added above.",
        ));
    }

    for server in &app.servers {
        // The form takes the row's place while that row is being edited, so
        // the fields sit exactly where the values they replace were.
        match &app.server_form {
            Some(form) if form.editing == Some(server.index) => {
                list = list.push(crate::lively::appear(server_form(form, running)))
            }
            _ => list = list.push(super::arrive(app, server.index, server_row(app, server))),
        }
    }

    // The scrollbar is an overlay, so without room reserved for it on the
    // right it sits on top of each row's buttons.
    scrollable(container(list).padding([0, 12]))
        .height(Fill)
        .into()
}

/// A heading over one of the tab's two lists, with its count and an optional
/// action on the right.
fn section_heading<'a>(
    label: &'a str,
    count: usize,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut head = row![
        text(label).size(13).color(theme::text()),
        text(count.to_string()).size(12).color(theme::muted()),
        Space::new().width(Fill),
    ]
    .spacing(8)
    .align_y(iced::Center);

    if let Some(action) = action {
        head = head.push(action);
    }
    head.into()
}

fn empty_note<'a>(title: &'a str, detail: &'a str) -> Element<'a, Message> {
    container(
        column![
            text(title).size(15).color(theme::text()),
            text(detail).size(12).color(theme::muted()),
        ]
        .spacing(4),
    )
    .padding(18)
    .width(Fill)
    .style(theme::card)
    .into()
}

/// Name and address, written straight into `servers.dat`. One form for both
/// adding and editing — the only difference is where it is rendered and which
/// verb the button carries.
fn server_form(form: &crate::ServerForm, running: bool) -> Element<'_, Message> {
    let ready = !form.address.trim().is_empty() && !running;
    let editing = form.editing.is_some();

    let mut body = column![
        row![
            text_input("Name (optional)", &form.name)
                .on_input(Message::ServerFormNameChanged)
                .padding(9)
                .style(theme::input)
                .width(Fill),
            text_input("Address — mc.example.com or 192.168.1.9:25577", &form.address)
                .on_input(Message::ServerFormAddressChanged)
                .on_submit_maybe(ready.then_some(Message::SubmitServerForm))
                .padding(9)
                .style(theme::input)
                .width(Fill),
        ]
        .spacing(10),
    ]
    .spacing(10);

    // Minecraft writes the whole list back when it closes the multiplayer
    // screen, so anything added now would vanish on exit. Said out loud rather
    // than left as a mysteriously dead button.
    if running {
        body = body.push(
            text("Close the game first — Minecraft overwrites its server list on exit.")
                .size(11)
                .color(theme::danger()),
        );
    }

    let mut actions = row![Space::new().width(Fill)].spacing(10);
    // An edit is rendered in place of its row, so without its own way out
    // there would be nothing on screen to dismiss it.
    if editing {
        actions = actions.push(
            button(text("Cancel").size(13))
                .padding([7, 16])
                .style(theme::ghost_button)
                .on_press(Message::CloseServerForm),
        );
    }
    body = body.push(
        actions.push(
            button(text(if editing { "Save" } else { "Add" }).size(13))
                .padding([7, 16])
                .style(theme::primary_button)
                .on_press_maybe(ready.then_some(Message::SubmitServerForm)),
        ),
    );

    container(body)
        .padding(14)
        .width(Fill)
        .style(theme::card)
        .into()
}

/// One entry from the multiplayer list, filled in by a live ping.
fn server_row<'a>(app: &'a App, server: &'a browse::Server) -> Element<'a, Message> {
    // The icon a server publishes is 64×64, so this is a downscale rather than
    // the blur an upscale would give.
    let icon: Element<'a, Message> = match app.server_icons.get(&server.address) {
        Some(handle) => crate::lively::appear(image(handle.clone()).width(48).height(48)),
        None => container(Space::new().width(48).height(48))
            .style(theme::well)
            .into(),
    };

    // Three states, and they have to stay distinguishable: still waiting, up,
    // or unreachable. Collapsing "waiting" into "down" would report every
    // server as offline for the first few seconds the tab is open.
    let detail: Element<'a, Message> = match app.server_status.get(&server.address) {
        None => text("Pinging…").size(11).color(theme::muted()).into(),
        Some(Err(err)) => row![
            text("Unreachable").size(11).color(theme::danger()),
            text(err.as_str()).size(11).color(theme::muted()),
        ]
        .spacing(8)
        .into(),
        Some(Ok(status)) => column![
            text(status.motd.as_str()).size(12).color(theme::text()),
            row![
                text(format!(
                    "{}/{} online",
                    status.players_online, status.players_max
                ))
                .size(11)
                .color(theme::mint()),
                text(status.version.as_str()).size(11).color(theme::muted()),
                text(format!("{} ms", status.latency_ms))
                    .size(11)
                    .color(theme::muted()),
            ]
            .spacing(10),
        ]
        .spacing(3)
        .into(),
    };

    container(
        row![
            icon,
            column![
                row![
                    text(server.name.as_str()).size(15).color(theme::text()),
                    text(server.address.as_str()).size(11).color(theme::muted()),
                ]
                .spacing(8)
                .align_y(iced::Center),
                detail,
            ]
            .spacing(4)
            .width(Fill),
            // Addressed by index rather than by name: two servers may share
            // both a name and an address, so position is the only identity
            // an edit can safely act on.
            button(text("✎").size(14))
                .padding([6, 11])
                .style(theme::ghost_button)
                .on_press(Message::OpenServerForm(Some(server.index))),
        ]
        .spacing(14)
        .align_y(iced::Center),
    )
    .padding(14)
    .width(Fill)
    .style(theme::card)
    .into()
}

fn world_row<'a>(
    app: &'a App,
    instance: &'a Instance,
    world: &'a browse::World,
) -> Element<'a, Message> {
    // Minecraft's own world icon, straight off disk — iced loads it lazily and
    // caches it, so there is no reason to route it through app state the way
    // the network-fetched project icons are.
    let icon: Element<'a, Message> = match &world.icon {
        Some(path) => image(path).width(56).height(56).into(),
        None => container(Space::new().width(56).height(56))
            .style(theme::well)
            .into(),
    };

    let mut tags = row![].spacing(10).align_y(iced::Center);
    if world.hardcore {
        tags = tags.push(text("Hardcore").size(11).color(theme::danger()));
    }
    if let Some(mode) = world.mode {
        tags = tags.push(text(mode).size(11).color(theme::muted()));
    }
    if let Some(version) = &world.game_version {
        // The version that last *wrote* the world, which is not always the
        // instance's — opening a world in an older Minecraft is how they get
        // broken, so the mismatch is worth colouring.
        let matches_instance = *version == instance.game_version;
        tags = tags.push(text(version.as_str()).size(11).color(if matches_instance {
            theme::muted()
        } else {
            theme::magenta()
        }));
    }
    tags = tags.push(text(human_bytes(world.size)).size(11).color(theme::muted()));
    tags = tags.push(
        text(
            world
                .last_played
                .map(|when| format!("played {}", ago(when)))
                .unwrap_or_else(|| "never played".to_string()),
        )
        .size(11)
        .color(theme::muted()),
    );

    let mut details = column![text(world.name.as_str()).size(15).color(theme::text())]
        .spacing(4)
        .width(Fill);

    // Only when it says something the name doesn't. Minecraft names the folder
    // after the world, so for most worlds these two lines are identical and
    // the second is pure noise; it earns its place exactly when a world has
    // been renamed and the folder no longer matches.
    if world.folder != world.name {
        details = details.push(text(world.folder.as_str()).size(11).color(theme::muted()));
    }
    details = details.push(tags);

    // Three states: normal, "delete for good?", and "agree to the EULA?" —
    // the last one doubles as Paper's EULA consent (see Mod/ROADMAP.md
    // Phase 7), so hosting never starts on an implicit agreement.
    let actions: Element<'a, Message> = if app.confirm_delete_world.as_deref() == Some(&world.folder)
    {
        row![
            text("Delete for good?").size(12).color(theme::danger()),
            button(text("Cancel").size(12))
                .padding([6, 12])
                .style(theme::ghost_button)
                .on_press(Message::AskDeleteWorld(None)),
            button(text("Delete").size(12))
                .padding([6, 12])
                .style(theme::danger_button)
                .on_press(Message::DeleteWorld(world.folder.clone())),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    } else if app
        .confirm_convert_world
        .as_ref()
        .is_some_and(|(pending_instance, folder)| pending_instance == &instance.id && folder == &world.folder)
    {
        row![
            text("Agree to Mojang's EULA (aka.ms/MinecraftEULA) to host this?")
                .size(12)
                .color(theme::muted()),
            button(text("Cancel").size(12))
                .padding([6, 12])
                .style(theme::ghost_button)
                .on_press(Message::AskConvertToPaperServer(None)),
            button(text("Agree & convert").size(12))
                .padding([6, 12])
                .style(theme::primary_button)
                .on_press_maybe((!app.is_busy()).then(|| Message::ConvertToPaperServer {
                    world_folder: world.folder.clone(),
                    world_path: world.path.clone(),
                    game_version: instance.game_version.clone(),
                    world_mode: world.mode,
                })),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    } else {
        row![
            button(text("Open folder").size(12))
                .padding([6, 12])
                .style(theme::ghost_button)
                .on_press(Message::OpenPath(world.path.clone())),
            button(text("Host as Paper Server").size(12))
                .padding([6, 12])
                .style(theme::ghost_button)
                .on_press_maybe((!app.is_busy()).then(|| Message::AskConvertToPaperServer(Some((
                    instance.id.clone(),
                    world.folder.clone()
                ))))),
            button(text("Delete").size(12))
                .padding([6, 12])
                .style(theme::ghost_button)
                .on_press(Message::AskDeleteWorld(Some(world.folder.clone()))),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    };

    container(
        row![icon, details, actions]
            .spacing(14)
            .align_y(iced::Center),
    )
    .padding(14)
    .width(Fill)
    .style(theme::card)
    .into()
}

// ---------------------------------------------------------------------------
// Logs
// ---------------------------------------------------------------------------

/// `logs/` and `crash-reports/`, with the selected file's tail beside them.
fn logs_tab<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let running = app.instance_running(&instance.id);
    let mut list = column![].spacing(2).width(Fill);

    if app.logs.is_empty() {
        list = list.push(
            text("No logs yet — they appear after the first launch.")
                .size(12)
                .color(theme::muted()),
        );
    }

    for (index, log) in app.logs.iter().enumerate() {
        let selected = app.selected_log.as_deref() == Some(&log.name);

        let mut title = row![text(log.name.as_str()).size(12).color(if log.crash {
            // The file someone came to this tab to find.
            theme::danger()
        } else {
            theme::text()
        })]
        .spacing(6)
        .align_y(iced::Center);

        // The same dot as the viewer's, so the file that is being written is
        // recognisable in the list without selecting it first.
        if is_live_file(log) {
            title = title.push(pulse::view(if running {
                pulse::Pulse::live(app.clock)
            } else {
                pulse::Pulse::idle()
            }));
        }

        list = list.push(super::arrive(app, index,
            button(
                column![
                    title,
                    text(format!(
                        "{}{}",
                        human_bytes(log.size),
                        log.modified.map(|w| format!(" · {}", ago(w))).unwrap_or_default()
                    ))
                    .size(10)
                    .color(theme::muted()),
                ]
                .spacing(2)
                .width(Fill),
            )
            .padding([7, 10])
            .width(Fill)
            .style(theme::row_button(selected))
            .on_press(Message::SelectLog(log.name.clone())),
        ));
    }

    let selected = app
        .selected_log
        .as_ref()
        .and_then(|name| app.logs.iter().find(|l| &l.name == name));

    let viewer: Element<'_, Message> = match (selected, &app.log_text) {
        (Some(log), Some((body, truncated))) => {
            let live = running && is_live_file(log);

            let mut head = row![text(log.name.as_str()).size(14).color(theme::text())]
                .spacing(8)
                .align_y(iced::Center);

            // `latest.log` is the session's own log, so it gets the indicator
            // either way: pulsing while the game writes to it, dimmed once it
            // stops. Two states rather than one, because a dot that simply
            // disappears reads as a bug in the dot.
            if is_live_file(log) {
                head = head.push(pulse::view(if live {
                    pulse::Pulse::live(app.clock)
                } else {
                    pulse::Pulse::idle()
                }));
                head = head.push(
                    text(if live { "Live" } else { "Last session" })
                        .size(11)
                        .color(pulse::label_color(live)),
                );
            }

            head = head.push(Space::new().width(Fill));

            // Saying so matters: without it the first visible line looks like
            // the start of the session, and someone would go looking for a
            // startup error that is simply off the top.
            if *truncated {
                head = head.push(text("showing the end only").size(11).color(theme::muted()));
            }

            head = head.push(
                button(text("Open file").size(12))
                    .padding([6, 12])
                    .style(theme::ghost_button)
                    .on_press(Message::OpenPath(log.path.clone())),
            );

            column![
                head,
                container(
                    scrollable(
                        container(
                            text(body.as_str())
                                .size(11)
                                .font(Font::MONOSPACE)
                                .color(theme::text())
                        )
                        .padding(12)
                    )
                    // Measured from the bottom, so a log that grows under the
                    // viewer keeps its newest line in view instead of pushing
                    // it off the end and making the reader chase it.
                    .anchor_bottom()
                    .height(Fill)
                    .width(Fill)
                )
                .style(theme::well)
                .height(Fill),
            ]
            .spacing(10)
            .height(Fill)
            .into()
        }
        (Some(_), None) => centered_note("Reading…"),
        (None, _) if app.logs.is_empty() => centered_note("Nothing to show."),
        (None, _) => centered_note("Pick a log to read it."),
    };

    row![
        container(scrollable(list).height(Fill))
            .width(250)
            .height(Fill),
        container(viewer).width(Fill).height(Fill),
    ]
    .spacing(14)
    .height(Fill)
    .into()
}

/// Whether this is the log the game writes into as it runs.
///
/// Minecraft's own naming, not a guess: `latest.log` is the open handle and
/// everything else in `logs/` has been rotated out and closed. Kept in one
/// place because the tab bar, the file list and the viewer all have to agree
/// on which row gets the indicator.
pub fn is_live_file(log: &browse::LogFile) -> bool {
    !log.crash && log.name == "latest.log"
}

fn centered_note(message: &str) -> Element<'_, Message> {
    container(text(message.to_string()).size(12).color(theme::muted()))
        .width(Fill)
        .height(Fill)
        .align_x(iced::Center)
        .align_y(iced::Center)
        .style(theme::well)
        .into()
}

/// Coarse relative time, for rows where the exact second never matters.
///
/// Clamped at zero rather than going negative: a file's mtime can sit slightly
/// in the future after a clock correction or on a network share, and "in 3
/// seconds" would be a strange thing for a log to say.
pub fn ago(when: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(when);
    let seconds = now.saturating_sub(when);

    match seconds {
        s if s < 60 => "just now".to_string(),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86_400 => format!("{}h ago", s / 3600),
        s if s < 86_400 * 30 => format!("{}d ago", s / 86_400),
        s => format!("{}mo ago", s / (86_400 * 30)),
    }
}

/// A project's icon, or reserved space while it loads. Keeping the space
/// stops rows from reflowing as icons arrive one by one.
fn icon_or_placeholder<'a>(app: &'a App, project: &str, size: f32) -> Element<'a, Message> {
    match app.icons.get(project) {
        Some(handle) => crate::lively::appear(image(handle.clone()).width(size).height(size)),
        None => Space::new().width(size).height(size).into(),
    }
}

/// The same, for the browser: rounded like the mockup's tiles, and the
/// project's initial on a flat tile while the icon loads (or when it has
/// none), so a row is never a hole at its left edge.
fn icon_or_initial<'a>(app: &'a App, project: &str, title: &str, size: f32) -> Element<'a, Message> {
    match app.icons.get(project) {
        Some(handle) => crate::lively::appear(image(handle.clone()).width(size).height(size).border_radius(theme::radius(8.0))),
        None => container(
            text(title.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default())
                .size(16)
                .font(theme::bold()),
        )
        .width(size)
        .height(size)
        .center_x(size)
        .center_y(size)
        .tinted(theme::initial_tile(false))
        .into(),
    }
}

/// Download counts run to millions, which are unreadable in full.
fn compact(n: u64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1_000_000.0),
        n if n >= 1_000 => format!("{:.1}k", n as f64 / 1_000.0),
        n => n.to_string(),
    }
}

/// One entry in the Java picker.
///
/// `Automatic` is not "no Java" — it means "whatever `java::ensure` decides",
/// which prefers a system JVM and downloads one only when there is nothing
/// suitable. It stays the default because it is right for almost everyone;
/// the picker exists for the machine with four JDKs where it guesses wrong.
#[derive(Clone, PartialEq, Eq)]
pub enum JavaChoice {
    Automatic,
    /// On an instance: whatever the launcher's settings say.
    FromSettings,
    Explicit(nexo_core::java::JavaInstall),
}

impl std::fmt::Display for JavaChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Automatic => f.write_str("Automatic"),
            Self::FromSettings => f.write_str("Launcher default"),
            Self::Explicit(java) => {
                // The version alone is ambiguous on a machine with several
                // builds of the same release, so the directory it lives in
                // comes along. The full path would be too wide for the row —
                // it is still shown underneath the picker.
                let where_ = java
                    .path
                    .parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if where_.is_empty() {
                    write!(f, "Java {}", java.version)
                } else {
                    write!(f, "Java {} · {where_}", java.version)
                }
            }
        }
    }
}

/// A picker over the JVMs on this machine. `none` is the entry meaning no JVM of
/// its own, which is worded differently per caller.
pub fn java_picker<'a>(
    app: &'a App,
    current: Option<&std::path::Path>,
    none: JavaChoice,
    on_pick: impl Fn(Option<std::path::PathBuf>) -> Message + 'a,
) -> crate::dropdown::Dropdown<'a, JavaChoice, Message> {
    let mut choices = vec![none.clone()];
    choices.extend(app.java_options.iter().cloned().map(JavaChoice::Explicit));

    // A setting can name a JVM that discovery no longer finds — an uninstalled
    // JDK, an unplugged drive. Adding it keeps the picker showing what is
    // actually configured instead of silently snapping back to Automatic, which
    // would look like the setting had been lost.
    let selected = match current {
        None => none,
        Some(path) => {
            let known = app.java_options.iter().find(|j| j.path == path).cloned();
            match known {
                Some(java) => JavaChoice::Explicit(java),
                None => {
                    let missing = nexo_core::java::JavaInstall {
                        path: path.to_path_buf(),
                        major: 0,
                        version: "not found".to_string(),
                    };
                    choices.push(JavaChoice::Explicit(missing.clone()));
                    JavaChoice::Explicit(missing)
                }
            }
        }
    };

    dropdown(choices, Some(selected), move |choice| {
        on_pick(match choice {
            JavaChoice::Automatic | JavaChoice::FromSettings => None,
            JavaChoice::Explicit(java) => Some(java.path),
        })
    })
    .padding(6)
    .text_size(12)
    .width(260)
}

/// Which JVM this instance launches with.
fn java_field<'a>(app: &'a App, instance: &'a Instance) -> Element<'a, Message> {
    let id = instance.id.clone();
    let picker = java_picker(app, instance.java_path.as_deref(), JavaChoice::FromSettings, move |path| {
        Message::SetInstanceJava { instance: id.clone(), path }
    });

    let label_width = 42;
    let mut rows = column![
        row![
            text("Java").size(12).color(theme::muted()).width(label_width),
            picker,
            button(text("Browse…").size(12))
                .padding([5, 9])
                .style(theme::ghost_button)
                .on_press(Message::BrowseForJava(instance.id.clone())),
        ]
        .spacing(10)
        .align_y(iced::Center)
    ]
    .spacing(4)
    .width(Fill);

    // The exact path matters when two entries read alike, and it is the only
    // way to see what Automatic actually resolved to.
    if let Some(path) = &instance.java_path {
        rows = rows.push(
            row![
                Space::new().width(label_width),
                text(path.display().to_string()).size(11).color(theme::muted()),
            ]
            .spacing(10),
        );
    }

    rows.into()
}

/// The facts about the instance, and the actions that apply to all of it.
///
/// Laid out across rather than down: this sits above the tabs now, so every
/// row it takes is a row the tab below loses. The old stacked-label form cost
/// five, this costs two.
fn details_card<'a>(app: &'a App, instance: &'a Instance, running: bool) -> Element<'a, Message> {
    let fact = |label: &'static str, value: String| {
        column![
            text(label).size(10).color(theme::muted()),
            text(value).size(13).color(theme::text()),
        ]
        .spacing(2)
    };

    let facts = row![
        fact("Minecraft", instance.game_version.clone()),
        fact(
            "Loader",
            match &instance.loader_version {
                Some(version) => format!("{} {version}", instance.loader),
                None => instance.loader.to_string(),
            }
        ),
        fact(
            "Memory",
            instance
                .memory_mb
                .map(|mb| format!("{mb} MiB"))
                .unwrap_or_else(|| "Default".to_string()),
        ),
        fact("Folder", instance.id.clone()),
        fact(
            "Content",
            match instance.mods.len() {
                1 => "1 item".to_string(),
                n => format!("{n} items"),
            }
        ),
    ]
    .spacing(28);

    container(
        column![
            facts,
            row![
                java_field(app, instance),
                row![
                    button(text("Open folder").size(13))
                        .padding([7, 13])
                        .style(theme::ghost_button)
                        .on_press(Message::OpenFolder(instance.id.clone())),
                    button(text("Export .mrpack").size(13))
                        .padding([7, 13])
                        .style(theme::ghost_button)
                        .on_press_maybe(
                            (!app.is_busy()).then(|| Message::ExportPack(instance.id.clone()))
                        ),
                    // Copies this instance's options.txt over every other
                    // one's. Stays live for this session if it's running —
                    // see `nexo_core::options_sync`.
                    // Only offered while the instance is behind the version
                    // Nexo Mod targets. See `nexo_core::migrate`.
                    migrate_picker(app, instance, running),
                    button(text("Sync options to all").size(13))
                        .padding([7, 13])
                        .style(theme::ghost_button)
                        .on_press_maybe(
                            (!app.is_busy()).then(|| Message::SyncOptions(instance.id.clone()))
                        ),
                    // Rehomed here when the tabs took over the card stack the
                    // danger card used to sit in. It belongs with the other
                    // whole-instance actions anyway — the tabs are all about
                    // what is *inside* the instance.
                    button({
                        let label = if app.is_armed(&crate::Armed::Delete(instance.id.clone())) {
                            "Click again to delete"
                        } else {
                            "Delete"
                        };
                        crate::lively::changed(label, text(label).size(13))
                    })
                        .padding([7, 13])
                        .style(theme::danger_button)
                        // Deleting the folder out from under a running game
                        // would leave it writing into nothing.
                        .on_press_maybe(
                            (!running).then(|| Message::DeleteInstance(instance.id.clone()))
                        ),
                ]
                .spacing(10),
            ]
            .spacing(16)
            .align_y(iced::Center),
        ]
        .spacing(14),
    )
    .padding(16)
    .width(Fill)
    .style(theme::card)
    .into()
}

/// A list of the newer Minecraft versions and the button that migrates to the one picked.
/// Nothing is shown when the instance is already on the newest.
fn migrate_picker<'a>(app: &'a App, instance: &Instance, running: bool) -> Element<'a, Message> {
    let Some(target) = app.migrate_target(instance) else {
        return Space::new().into();
    };
    let id = instance.id.clone();
    let picker = crate::dropdown::dropdown(app.migrate_choices(instance), Some(target.clone()), {
        let id = id.clone();
        move |v: String| Message::MigrateTargetChanged(id.clone(), v)
    })
    .padding(7)
    .width(110);
    row![
        picker,
        button(text(migrate_label(app, instance, &target, "")).size(13))
            .padding([7, 13])
            .style(theme::ghost_button)
            .on_press_maybe((!running && !app.is_busy()).then(|| Message::MigrateInstance(id, target))),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// First click arms, second migrates — worlds only go one way.
fn migrate_label(app: &App, instance: &Instance, target: &str, suffix: &str) -> String {
    if app.is_armed(&crate::Armed::Migrate(instance.id.clone())) {
        if app.is_newer_version(target, &instance.game_version) {
            "Click again to migrate — worlds and mods get backed up".to_string()
        } else {
            "Click again to go back — worlds saved by a newer version may not open; a backup is kept".to_string()
        }
    } else {
        let verb = if app.is_newer_version(target, &instance.game_version) { "Migrate" } else { "Switch" };
        format!("{verb} to {target}{suffix}")
    }
}
