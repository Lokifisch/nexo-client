use crate::lively::{meter, scrollable, text};
use crate::theme;
use crate::{App, Message};
use iced::widget::{column, container, row, Space};
use iced::{Element, Fill};
use nexo_core::stats::{self, Summary, DAYS};
use std::collections::HashMap;

/// Reads the session file off the UI thread.
pub async fn load(paths: nexo_core::Paths) -> Vec<stats::Session> {
    tokio::task::spawn_blocking(move || stats::load(&paths)).await.unwrap_or_default()
}

/// Sessions boiled down for drawing, with instance ids turned into the names
/// the player gave them.
pub fn summarize(sessions: &[stats::Session], app: &App) -> Summary {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let names: HashMap<String, String> = app.instances.iter().map(|i| (i.id.clone(), i.name.clone())).collect();
    stats::summarize(sessions, now, &names)
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding(16).width(Fill).style(theme::card).into()
}

fn heading<'a>(title: &'a str) -> Element<'a, Message> {
    text(title).size(16).font(theme::bold()).color(theme::text()).into()
}

/// A big number over what it counts.
fn figure<'a>(value: String, label: &'a str) -> Element<'a, Message> {
    card(column![text(value).size(26).font(theme::bold()).color(theme::text()), text(label).size(13).color(theme::muted())].spacing(4))
}

/// What `secs` is of the largest, 0 to 1.
fn share(secs: u64, most: u64) -> f32 {
    if most == 0 { 0.0 } else { secs as f32 / most as f32 }
}

/// One bar: what it is, how full, and the amount, with the label and amount in fixed columns so the bars line up.
pub fn bar<'a>(label: String, share: f32, amount: String, label_width: f32) -> Element<'a, Message> {
    row![
        text(label).size(13).color(theme::text()).width(label_width),
        meter(share, 8.0, theme::accent(), theme::control()),
        text(amount).size(13).color(theme::muted()).width(70).align_x(iced::alignment::Horizontal::Right),
    ]
    .spacing(12)
    .align_y(iced::Center)
    .into()
}

/// Play time on this machine: totals, per instance, and the last two weeks.
pub fn view(app: &App) -> Element<'_, Message> {
    let header = crate::screens::header("Stats", "Time spent in games started from this launcher. Kept on this PC, sent nowhere.", None);
    let Some(sessions) = &app.stats else {
        return column![header, crate::empty_state("Reading your play time…", "")].spacing(20).height(Fill).into();
    };
    if sessions.is_empty() {
        return column![
            header,
            crate::empty_state("No play time yet", "Every game you start from here is timed once it closes, and shows up on this page."),
        ]
        .spacing(20)
        .height(Fill)
        .into();
    }
    let summary = summarize(sessions, app);

    let totals = row![
        figure(stats::format_duration(summary.total_secs), "Total play time"),
        figure(summary.sessions.to_string(), if summary.sessions == 1 { "Session" } else { "Sessions" }),
        figure(stats::format_duration(summary.average_secs()), "Average session"),
    ]
    .spacing(14);

    let most = summary.per_instance.first().map_or(0, |(_, secs)| *secs);
    let mut instances = column![heading("By instance")].spacing(10);
    for (name, secs) in summary.per_instance {
        instances = instances.push(bar(name, share(secs, most), stats::format_duration(secs), 180.0));
    }

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let today = now / 86_400;
    let busiest = summary.days.iter().copied().max().unwrap_or(0);
    let mut days = column![heading("Last 14 days")].spacing(10);
    for (at, &secs) in summary.days.iter().enumerate() {
        let label = if at == DAYS - 1 { "Today".to_string() } else { stats::day_label(today.saturating_sub((DAYS - 1 - at) as u64)) };
        days = days.push(bar(label, share(secs, busiest), stats::format_duration(secs), 100.0));
    }

    column![
        header,
        scrollable(
            column![totals, card(instances), card(days), Space::new().height(4)]
                .spacing(14)
                .padding(iced::Padding { right: 14.0, ..Default::default() }),
        )
        .height(Fill),
    ]
    .spacing(20)
    .height(Fill)
    .into()
}
