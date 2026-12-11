// No console window next to the app; the price is no CLI output on Windows
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(clippy::all, clippy::pedantic, clippy::nursery)]
#![allow(clippy::unreadable_literal)]
#![allow(clippy::missing_errors_doc)]
#![allow(clippy::unsafe_derive_deserialize)]
#![allow(clippy::enum_glob_use)]
#![deny(clippy::shadow_unrelated)]
#![deny(clippy::str_to_string)]
#![deny(clippy::unused_trait_names)]
#![deny(clippy::print_stderr)]
#![deny(clippy::print_stdout)]
#![deny(clippy::filter_map_bool_then)]
#![deny(clippy::if_then_some_else_none)]
#![deny(clippy::return_and_then)]

use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Instant;

use clap::{crate_version, Parser as _};
use entities::Preferences;
use iced::futures::StreamExt as _;
use iced::keyboard::key::Named as NamedKey;
use iced::stream::try_channel;
use iced::widget::{
    button, center, column, container, horizontal_rule, row, scrollable, text,
};
use iced::window::settings::PlatformSpecific;
use iced::{keyboard, window, Center, Element, Fill, Padding, Task as Command};
use iced_aw::menu;
use iced_fonts::Bootstrap;
use itertools::Itertools as _;
use log::{debug, error, info};
use screens::{LegalInfo, LegalInfoMessage};
use state::{EntryEditAction, EntryEditInfo};
use utils::{duration_to_hm, is_select_all_on_foreign_layout};
use widgets::{
    day_summary_style, default_button_text, entry_separator_style, menu_button,
    menu_icon, repaint_marker,
};

mod cli;
mod customization;
mod entities;
mod run_lock;
mod screens;
mod state;
mod sync;
#[cfg(test)]
mod test;
mod time_entry;
mod tray;
mod updater;
mod utils;
mod widgets;

use crate::cli::CliArgs;
use crate::customization::CustomizationMessage;
use crate::entities::{ExtendedMe, ProjectId, WorkspaceId};
use crate::screens::{
    EditTimeEntry, EditTimeEntryMessage, LoginScreen, LoginScreenMessage,
};
use crate::state::{State, StatePersistenceError};
use crate::time_entry::{TimeEntry, TimeEntryMessage};
use crate::updater::UpdateStep;
use crate::utils::{duration_to_hms, Client, ExactModifiers as _};
use crate::widgets::{
    menu_select_item, menu_text, menu_text_disabled, top_level_menu_text,
    CustomWidget as _, RunningEntry, RunningEntryMessage,
};

pub fn main() -> iced::Result {
    // The default wgpu renderer takes ~218 MB of memory, tiny-skia ~31 MB.
    // Set before any thread starts; a value set by the user wins.
    if std::env::var_os("ICED_BACKEND").is_none() {
        std::env::set_var("ICED_BACKEND", "tiny-skia");
    }
    env_logger::init();
    if CliArgs::parse().run().is_some() {
        return Ok(());
    }
    // Check this before launching the UI to prevent a flickering window
    // that will be closed immediately
    match run_lock::ping_other_sync() {
        Ok(run_lock::PingResult::Alive) => {
            log::warn!("Another instance is already running.");
            return Ok(());
        }
        Ok(run_lock::PingResult::Dead) => {
            log::warn!("Found a dead skeleton of a previous instance.");
        }
        Ok(run_lock::PingResult::Hacked) => {
            log::warn!("Check your computer, you might have some strange software around.");
        }
        Ok(run_lock::PingResult::NotFound) => {}
        Err(_) => {
            log::warn!(
                "Failed to ping the existing app for some mysterious reason."
            );
        }
    }
    iced::application(App::title, App::update, App::view)
        .subscription(App::subscription)
        .theme(App::theme)
        .settings(iced::Settings {
            default_text_size: 14.into(),
            fonts: vec![
                iced_fonts::BOOTSTRAP_FONT_BYTES.into(),
                iced_fonts::REQUIRED_FONT_BYTES.into(),
            ],
            ..Default::default()
        })
        .window(window::Settings {
            size: (400.0, 600.0).into(),
            platform_specific: platform_specific(),
            ..Default::default()
        })
        .run_with(App::new)
}

#[cfg(target_os = "linux")]
fn platform_specific() -> PlatformSpecific {
    PlatformSpecific {
        application_id: "toggl".to_owned(),
        ..Default::default()
    }
}

#[cfg(not(target_os = "linux"))]
fn platform_specific() -> PlatformSpecific {
    Default::default()
}

#[derive(Debug, Default)]
struct TemporaryState {
    running_entry_widget: RunningEntry,
    update_step: UpdateStep,
}

#[derive(Debug, Default)]
struct App {
    state: State,
    screen: Screen,
    window_id: Option<window::Id>,
    error: String,
    tray: tray::Tray,
    focused: bool,
    unfocused_at: Option<Instant>,
    /// The last answer of `sync_url`, to skip the work when nothing changed
    last_feed: Option<String>,
    sync_failed: bool,
}

// There's one instance of this enum at a time, no need to box
#[expect(clippy::large_enum_variant)]
#[derive(Debug, Default)]
enum Screen {
    #[default]
    Loading,
    Unauthed(LoginScreen),
    Loaded(TemporaryState),
    EditEntry(EditTimeEntry),
    Legal(LegalInfo),
}

#[derive(Debug, Clone)]
enum Message {
    Loaded(Result<Box<State>, StatePersistenceError>),
    DataFetched(ExtendedMe),
    LoginProxy(LoginScreenMessage),
    TimeEntryProxy(TimeEntryMessage),
    EditTimeEntryProxy(EditTimeEntryMessage),
    RunningEntryProxy(RunningEntryMessage),
    CustomizationProxy(CustomizationMessage),
    LegalProxy(LegalInfoMessage),
    LoadMore,
    LoadedMore(Vec<TimeEntry>),
    Tick,
    Focus,
    /// Carries when the tray icon was pressed.
    TrayClicked(Instant),
    TrayToggle(window::Mode, Option<bool>, Instant),
    WindowFocused(bool),
    Quit,
    Reload,
    Logout(String),
    LogoutDone,
    NewProfile,
    Discarded,
    Error(String),
    WindowIdReceived(Option<window::Id>),
    SelectWorkspace(WorkspaceId),
    SelectProject(Option<ProjectId>),
    SelectProfile(String),
    KeyPressed(NamedKey, keyboard::Modifiers),
    SelectAllFocused,
    SetUpdateStep(UpdateStep),
    OpenLegalScreen,
    OptimisticUpdate(EntryEditInfo),
    SyncTick,
    SyncFetched {
        profile: String,
        result: Result<String, String>,
    },
}

static RUNNING_ICON: LazyLock<window::Icon> = LazyLock::new(|| {
    window::icon::from_file_data(include_bytes!("../assets/icon.png"), None)
        .expect("Icon must parse")
});

static DEFAULT_ICON: LazyLock<window::Icon> = LazyLock::new(|| {
    window::icon::from_file_data(
        include_bytes!("../assets/icon-gray.png"),
        None,
    )
    .expect("Icon must parse")
});

impl App {
    pub fn new() -> (Self, Command<Message>) {
        (
            Self {
                // `new` runs on the event loop thread, as the tray requires
                tray: tray::Tray::new(),
                ..Self::default()
            },
            Command::batch(vec![
                Command::perform(State::load(), Message::Loaded),
                iced::window::get_latest().map(Message::WindowIdReceived),
            ]),
        )
    }

    pub fn title(&self) -> String {
        if self.state.current_profile().running_entry.is_some() {
            "* Toggl Tracker".to_owned()
        } else {
            "Toggl Tracker".to_owned()
        }
    }

    pub fn icon(&self) -> window::Icon {
        if self.is_running() {
            RUNNING_ICON.clone()
        } else {
            DEFAULT_ICON.clone()
        }
    }

    fn is_running(&self) -> bool {
        self.state.current_profile().running_entry.is_some()
    }

    /// Called after every change of the running entry.
    fn update_icon(&mut self) -> Command<Message> {
        if let Screen::Loaded(temp_state) = &mut self.screen {
            let running = self.state.current_profile().running_entry.as_ref();
            temp_state
                .running_entry_widget
                .drop_stale_edit(running.map(|e| e.id));
        }
        self.tray.set_running(self.is_running());
        let profile = self.state.current_profile();
        self.tray.set_tooltip(&tray::tooltip(
            profile.running_entry.as_ref(),
            &profile.projects,
        ));
        self.window_id.map_or_else(Command::none, |id| {
            window::change_icon(id, self.icon())
        })
    }

    #[expect(clippy::too_many_lines)]
    pub fn update(&mut self, message: Message) -> Command<Message> {
        match message {
            Message::WindowIdReceived(id) => {
                debug!("Setting window id to {id:?}");
                self.window_id = id;
                if let Some(id) = id {
                    return window::change_icon(id, self.icon());
                }
            }
            Message::Focus => {
                if let Some(id) = self.window_id {
                    debug!("Received a focus request");
                    // The window may be hidden to the tray (Windows only)
                    let show = if cfg!(windows) {
                        window::change_mode(id, window::Mode::Windowed)
                    } else {
                        Command::none()
                    };
                    return show
                        .chain(window::maximize::<()>(id, false))
                        .chain(window::gain_focus(id))
                        .map(|()| Message::Discarded);
                }
                log::warn!("Ignored a focus request: no window id yet.");
                // Retry a bit later
                return Command::future(async {
                    tokio::time::sleep(std::time::Duration::from_millis(100))
                        .await;
                    Message::Focus
                });
            }
            Message::WindowFocused(focused) => {
                self.focused = focused;
                if !focused {
                    self.unfocused_at = Some(Instant::now());
                }
            }
            Message::TrayClicked(pressed_at) => {
                if let Some(id) = self.window_id {
                    return window::get_mode(id).then(move |mode| {
                        window::get_minimized(id).map(move |min| {
                            Message::TrayToggle(mode, min, pressed_at)
                        })
                    });
                }
            }
            Message::TrayToggle(mode, minimized, pressed_at) => {
                if let Some(id) = self.window_id {
                    let focused = tray::was_focused(
                        self.focused,
                        self.unfocused_at,
                        pressed_at,
                    );
                    if tray::should_hide(mode, minimized, focused) {
                        return window::change_mode(id, window::Mode::Hidden);
                    }
                    return window::change_mode::<()>(
                        id,
                        window::Mode::Windowed,
                    )
                    .chain(window::minimize(id, false))
                    .chain(window::gain_focus(id))
                    .map(|()| Message::Discarded);
                }
            }
            Message::Quit => {
                if let Some(id) = self.window_id {
                    debug!("Closing as requested");
                    return window::close(id);
                }
                log::warn!("Ignored a close request: no window id yet.");
                // Retry a bit later
                return Command::future(async {
                    tokio::time::sleep(std::time::Duration::from_millis(100))
                        .await;
                    Message::Quit
                });
            }
            Message::DataFetched(context) => {
                info!("Loaded initial data.");
                // The load could have started before a remote change
                self.last_feed = None;
                if !matches!(&self.screen, Screen::Loaded(_)) {
                    self.screen = Screen::Loaded(TemporaryState::default());
                }
                self.state.update_from_context(context);
                let mut steps = vec![self.save_state(), self.update_icon()];
                if !self.state.current_profile().has_whole_last_week() {
                    steps.push(Command::done(Message::LoadMore));
                }
                return Command::batch(steps);
            }
            Message::Logout(profile) => {
                info!("Logging out...");
                let state = self.state.clone();
                return Command::future(async move {
                    state.remove_profile(&profile).await
                })
                .map(|res| match res {
                    Ok(Some(new_state)) => {
                        Message::Loaded(Ok(new_state.into()))
                    }
                    Ok(None) | Err(_) => Message::LogoutDone,
                });
            }
            Message::LogoutDone | Message::NewProfile => {
                // Do not leave the logged out user's entry in the tray
                if matches!(message, Message::LogoutDone) {
                    self.tray.set_running(false);
                    self.tray.set_tooltip(&tray::tooltip(None, &[]));
                }
                self.screen = Screen::Unauthed(LoginScreen::new());
            }
            Message::Error(e) => {
                error!("Received generic error: {e}");
                self.error = e;
                return Command::none();
            }
            Message::SelectAllFocused => {
                return utils::select_all_focused();
            }
            Message::KeyPressed(NamedKey::Tab, m) => {
                return if m.is_empty() {
                    iced::widget::focus_next()
                } else if m.shift() && m.is_exact() {
                    iced::widget::focus_previous()
                } else {
                    Command::none()
                }
            }
            Message::OpenLegalScreen => {
                self.screen = Screen::Legal(LegalInfo::new());
            }
            Message::OptimisticUpdate(change) => {
                return if self.state.apply_change(&change).is_err() {
                    Command::done(Message::Reload)
                } else {
                    Command::batch(vec![self.update_icon(), self.save_state()])
                }
            }
            Message::SyncTick => {
                let profile = self.state.active_profile.clone();
                return match self.state.current_profile().sync_url.clone() {
                    Some(url) if !url.is_empty() => {
                        Command::future(async move {
                            Message::SyncFetched {
                                profile,
                                result: sync::fetch(url).await,
                            }
                        })
                    }
                    _ => Command::none(),
                };
            }
            Message::SyncFetched { profile, result } => {
                // After a logout the state is still in memory, but the profile
                // must not come back to the disk
                if profile != self.state.active_profile
                    || matches!(
                        self.screen,
                        Screen::Unauthed(_) | Screen::Loading
                    )
                {
                    return Command::none();
                }
                let parsed = result.and_then(|body| {
                    if self.last_feed.as_ref() == Some(&body) {
                        return Ok(None);
                    }
                    sync::parse(&body)
                        .map(|feed| Some((body, feed)))
                        .map_err(|e| e.to_string())
                });
                // Log only the transitions: the laptop may be offline for hours
                match parsed {
                    Err(e) => {
                        if !self.sync_failed {
                            log::warn!("Sync failed: {e}");
                            self.sync_failed = true;
                        }
                    }
                    Ok(parsed) => {
                        if self.sync_failed {
                            info!("Sync restored");
                            self.sync_failed = false;
                        }
                        if let Some((body, feed)) = parsed {
                            self.last_feed = Some(body);
                            self.state.current_profile_mut().apply_feed(feed);
                            return Command::batch(vec![
                                self.update_icon(),
                                self.save_state(),
                            ]);
                        }
                    }
                }
                return Command::none();
            }
            Message::Loaded(Ok(state)) => {
                info!("Loaded state file.");
                self.last_feed = None;
                if !matches!(self.screen, Screen::Loaded(_)) {
                    self.screen = Screen::Loaded(TemporaryState::default());
                }
                let api_token = state.api_token();
                self.state = *state;
                // Show a persisted running entry even if the fetch fails
                return Command::batch(vec![
                    self.update_icon(),
                    Command::future(Self::load_everything(api_token)),
                ]);
            }
            Message::Loaded(Err(ref e)) => {
                error!("Failed to load state file: {e}");
                self.screen = Screen::Unauthed(LoginScreen::new());
            }
            _ => {}
        }

        match &mut self.screen {
            Screen::Loading => {}
            Screen::Unauthed(screen) => match message {
                Message::LoginProxy(LoginScreenMessage::Completed {
                    email,
                    api_token,
                }) => {
                    info!("Authenticated successfully.");
                    self.screen = Screen::Loading;
                    self.state.ensure_profile(email.clone(), api_token);
                    self.state.select_profile(email);
                    return self.save_state().chain(self.load_entries());
                }
                Message::LoginProxy(msg) => {
                    return screen
                        .update(msg, &self.state)
                        .map(Message::LoginProxy)
                }
                _ => {}
            },
            Screen::Loaded(temp_state) => match message {
                Message::TimeEntryProxy(TimeEntryMessage::Edit(e)) => {
                    self.begin_edit(e);
                }
                Message::TimeEntryProxy(TimeEntryMessage::Duplicate(e)) => {
                    let token = self.state.api_token();
                    return Command::future(async move {
                        let client = Client::from_api_token(&token);
                        let fut = e.duplicate(&client);
                        match fut.await {
                            Ok(new_entry) => {
                                Message::OptimisticUpdate(EntryEditInfo {
                                    action: EntryEditAction::Create,
                                    entry: new_entry,
                                })
                            }
                            Err(err) => Message::Error(err.to_string()),
                        }
                    });
                }

                Message::RunningEntryProxy(inner) => match inner {
                    RunningEntryMessage::StartEditing(entry) => {
                        self.begin_edit(*entry);
                    }
                    RunningEntryMessage::Error(err) => {
                        return Command::done(Message::Error(err));
                    }
                    RunningEntryMessage::SyncUpdate(change) => {
                        return Command::done(Message::OptimisticUpdate(
                            change,
                        ));
                    }
                    other => {
                        return temp_state
                            .running_entry_widget
                            .update(other, &self.state)
                            .map(Message::RunningEntryProxy);
                    }
                },

                Message::CustomizationProxy(inner) => match inner {
                    CustomizationMessage::Save => {
                        return Command::batch(vec![
                            self.save_state(),
                            self.save_customization(),
                        ]);
                    }
                    other => {
                        return self
                            .state
                            .customization_mut()
                            .update(other)
                            .map(Message::CustomizationProxy);
                    }
                },

                Message::LoadMore => {
                    info!("Loading older entries...");
                    let token = self.state.api_token();
                    let first_start =
                        self.state.current_profile().earliest_entry_time;
                    return Command::future(async move {
                        let client = Client::from_api_token(&token);
                        match TimeEntry::load(first_start, &client).await {
                            Ok(res) => Message::LoadedMore(res),
                            Err(e) => Message::Error(e.to_string()),
                        }
                    });
                }
                Message::LoadedMore(mut entries) => {
                    let already_fetched: HashSet<_> = self
                        .state
                        .current_profile()
                        .time_entries
                        .iter()
                        .map(|e| e.id)
                        .collect();
                    entries.retain(|e| !already_fetched.contains(&e.id));
                    if entries.is_empty() {
                        info!("No older entries found.");
                    } else {
                        info!("Loaded older entries.");
                    }
                    let profile = self.state.current_profile_mut();
                    profile.add_entries(entries.into_iter());
                    let mut steps = vec![self.save_state(), self.update_icon()];
                    if !self.state.current_profile().has_whole_last_week() {
                        steps.push(Command::done(Message::LoadMore));
                    }
                    return Command::batch(steps);
                }
                Message::Reload => {
                    debug!("Syncing with remote...");
                    self.error.clear();
                    *temp_state = TemporaryState::default();
                    return self.load_entries();
                }
                Message::SelectWorkspace(ws_id) => {
                    self.state.current_profile_mut().default_workspace =
                        Some(ws_id);
                    return Command::batch(vec![
                        self.save_state(),
                        self.save_customization(),
                    ])
                    .chain(self.load_entries());
                }
                Message::SelectProject(project_id) => {
                    self.state.current_profile_mut().default_project =
                        project_id;
                    return self.save_state();
                }
                Message::SelectProfile(name) => {
                    self.state.select_profile(name);
                    self.last_feed = None;
                    self.error.clear();
                    return self.save_state().chain(self.update_icon());
                }
                Message::SetUpdateStep(step) => {
                    temp_state.update_step = step;
                    return temp_state
                        .update_step
                        .transition()
                        .map(Message::SetUpdateStep);
                }
                Message::KeyPressed(key, m) => {
                    return temp_state
                        .running_entry_widget
                        .handle_key(key, m)
                        .map_or_else(Command::none, |t| {
                            t.map(Message::RunningEntryProxy)
                        })
                }
                _ => {}
            },
            Screen::EditEntry(screen) => match message {
                Message::EditTimeEntryProxy(
                    EditTimeEntryMessage::Completed(change),
                ) => {
                    self.screen = Screen::Loaded(TemporaryState::default());
                    return Command::done(Message::OptimisticUpdate(change));
                }
                Message::EditTimeEntryProxy(EditTimeEntryMessage::Abort) => {
                    self.screen = Screen::Loaded(TemporaryState::default());
                }
                Message::EditTimeEntryProxy(msg) => {
                    return screen
                        .update(msg, &self.state)
                        .map(Message::EditTimeEntryProxy)
                }
                Message::KeyPressed(key, m) => {
                    return screen
                        .handle_key(key, m)
                        .map_or_else(Command::none, |t| {
                            t.map(Message::EditTimeEntryProxy)
                        })
                }
                _ => {}
            },
            Screen::Legal(screen) => match message {
                Message::LegalProxy(LegalInfoMessage::Close) => {
                    return self.load_entries();
                }
                Message::LegalProxy(msg) => {
                    return screen
                        .update(msg, &self.state)
                        .map(Message::LegalProxy)
                }
                Message::KeyPressed(key, m) => {
                    return screen
                        .handle_key(key, m)
                        .map_or_else(Command::none, |t| {
                            t.map(Message::LegalProxy)
                        })
                }
                _ => {}
            },
        }
        Command::none()
    }

    fn save_state(&self) -> Command<Message> {
        Command::future(self.state.clone().save()).map(|_| Message::Discarded)
    }

    fn save_customization(&self) -> Command<Message> {
        let state = self.state.clone();
        Command::future(async move {
            match state.current_profile().save_customization().await {
                Ok(()) => Message::Discarded,
                Err(e) => Message::Error(e.to_string()),
            }
        })
    }

    fn load_entries(&self) -> Command<Message> {
        Command::future(Self::load_everything(self.state.api_token()))
    }

    fn begin_edit(&mut self, entry: TimeEntry) {
        self.screen = Screen::EditEntry(EditTimeEntry::new(entry, &self.state));
    }

    pub fn view(&self) -> Element<'_, Message> {
        match &self.screen {
            Screen::Loading => loading_message(
                &self.error,
                Message::Logout(self.state.active_profile.clone()),
            ),
            Screen::Unauthed(screen) => {
                screen.view(&self.state).map(Message::LoginProxy)
            }
            Screen::Loaded(temp_state) => {
                let content = column(
                    self.state
                        .current_profile()
                        .time_entries
                        .iter()
                        .chunk_by(|e| e.start.date_naive())
                        .into_iter()
                        .map(|(start, tasks)| self.day_group(start, tasks)),
                )
                .push(
                    row![button("Load more")
                        .on_press_maybe(
                            self.state
                                .current_profile()
                                .has_more_entries
                                .then_some(Message::LoadMore)
                        )
                        .style(button::secondary)]
                    .padding([10, 10]),
                );
                let error_repr = if self.error.is_empty() {
                    None
                } else {
                    Some(
                        row![text(&self.error).style(text::danger)]
                            .padding([4, 8]),
                    )
                };

                container(
                    column![self.menu()]
                        .push(
                            temp_state
                                .running_entry_widget
                                .view(&self.state)
                                .map(Message::RunningEntryProxy),
                        )
                        .push_maybe(error_repr)
                        .push(container(scrollable(content)).style(|_| {
                            container::Style {
                                border: iced::Border {
                                    color: iced::color!(0x0000cd),
                                    width: 0.5,
                                    radius: 0.into(),
                                },
                                ..container::Style::default()
                            }
                        })),
                )
                .center_x(Fill)
                .into()
            }
            Screen::EditEntry(screen) => {
                screen.view(&self.state).map(Message::EditTimeEntryProxy)
            }
            Screen::Legal(screen) => {
                screen.view(&self.state).map(Message::LegalProxy)
            }
        }
    }

    fn menu(&self) -> Element<'_, Message> {
        let profile = self.state.current_profile();
        let selected_ws = profile.default_workspace;
        let ws_menu = menu::Menu::new(
            profile
                .workspaces
                .iter()
                .map(|ws| {
                    menu_select_item(
                        &ws.name.clone(),
                        selected_ws == Some(ws.id),
                        Message::SelectWorkspace(ws.id),
                    )
                })
                .collect(),
        )
        .max_width(200.0);

        let selected_project = profile.default_project;
        let project_menu = menu::Menu::new(
            std::iter::once(menu_select_item(
                &"None",
                selected_project.is_none(),
                Message::SelectProject(None),
            ))
            .chain(profile.projects.iter().map(|p| {
                menu_select_item(
                    &p.name,
                    selected_project == Some(p.id),
                    Message::SelectProject(Some(p.id)),
                )
            }))
            .collect(),
        )
        .max_width(200.0);

        menu::MenuBar::new(vec![
            menu::Item::with_menu(
                top_level_menu_text(&"Info", Message::Discarded),
                menu::Menu::new(vec![
                    menu::Item::new(menu_text(&"Reload", Message::Reload)),
                    menu::Item::with_menu(
                        menu_text(&"Workspaces", Message::Discarded),
                        ws_menu,
                    ),
                    menu::Item::with_menu(
                        menu_text(&"Projects", Message::Discarded),
                        project_menu,
                    ),
                    menu::Item::new(menu_text(
                        &"Legal info",
                        Message::OpenLegalScreen,
                    )),
                    menu::Item::with_menu(
                        menu_text(
                            &format!("Profile: {}", self.state.active_profile),
                            Message::Discarded,
                        ),
                        self.profile_menu(),
                    ),
                    menu::Item::new(
                        menu_text_disabled(&format!(
                            "Version: {}",
                            crate_version!()
                        ))
                        .padding(iced::Padding {
                            left: 4.0,
                            right: 4.0,
                            top: 6.0,
                            bottom: 4.0,
                        }),
                    ),
                    menu::Item::new(
                        if let Screen::Loaded(state) = &self.screen {
                            iced::Element::from(state.update_step.view())
                                .map(Message::SetUpdateStep)
                        } else {
                            unreachable!(
                                "menu is only present at the loaded screen"
                            )
                        },
                    ),
                ])
                .max_width(120.0),
            ),
            self.state
                .customization()
                .view(&Message::CustomizationProxy),
            self.week_total(),
        ])
        .width(iced::Length::Fill)
        .style(|theme: &iced::Theme, status: iced_aw::style::Status| {
            menu::Style {
                path_border: iced::Border {
                    radius: 6.0.into(),
                    ..iced::Border::default()
                },
                ..iced_aw::menu::primary(theme, status)
            }
        })
        .into()
    }

    fn profile_menu(
        &self,
    ) -> menu::Menu<'_, Message, iced::Theme, iced::Renderer> {
        let mut items: Vec<_> = self
            .state
            .profile_names()
            .map(|name| {
                menu::Item::new(
                    row![
                        menu_button(
                            default_button_text(&name),
                            (self.state.active_profile != name)
                                .then(|| Message::SelectProfile(name.clone())),
                        ),
                        menu_icon(Bootstrap::Trash)
                            .style(button::danger)
                            .on_press_with(move || Message::Logout(
                                name.clone()
                            ))
                    ]
                    .spacing(4.0)
                    .align_y(iced::alignment::Vertical::Center),
                )
            })
            .collect();
        items.push(menu::Item::new(
            menu_text(&"Add new profile", Message::NewProfile).padding(
                iced::Padding {
                    left: 4.0,
                    right: 4.0,
                    top: 6.0,
                    bottom: 4.0,
                },
            ),
        ));

        menu::Menu::new(items).max_width(200.0)
    }

    fn week_total(
        &self,
    ) -> menu::Item<'_, Message, iced::Theme, iced::Renderer> {
        let duration =
            duration_to_hm(&self.state.current_profile().week_total());
        menu::Item::new(
            menu_button(
                // Not `text.align_x`, see `MaybeProject::project_badge`
                container(default_button_text(&format!(
                    "Week total: {duration}",
                )))
                .align_right(iced::Length::Fill),
                None,
            )
            .style(|theme, _| button::text(theme, button::Status::Active)),
        )
    }

    fn day_group<'a>(
        &self,
        start: chrono::NaiveDate,
        tasks: impl Iterator<Item = &'a TimeEntry>,
    ) -> Element<'a, Message> {
        const V_PADDING: f32 = 4.0;

        let mut total = 0i64;
        let entries =
            tasks.inspect(|task| total += task.duration).map(|task| {
                task.view(&self.state.current_profile().projects)
                    .map(Message::TimeEntryProxy)
            });
        // Only between entries: the next day header needs no rule above it
        let tasks_rendered: Vec<_> =
            itertools::Itertools::intersperse_with(entries, || {
                horizontal_rule(0.5).style(entry_separator_style).into()
            })
            .collect();
        column(
            std::iter::once(
                container(row!(
                    container(text(
                        self.state.customization().format_date(start)
                    ))
                    .align_left(iced::Length::Shrink)
                    .padding(Padding {
                        left: 10.0,
                        top: V_PADDING,
                        bottom: V_PADDING,
                        ..Padding::default()
                    })
                    .style(day_summary_style),
                    container(text(duration_to_hms(
                        &chrono::Duration::seconds(total)
                    )))
                    .align_right(iced::Length::Fill)
                    .padding(Padding {
                        right: 20.0,
                        top: V_PADDING,
                        bottom: V_PADDING,
                        ..Padding::default()
                    })
                    .style(day_summary_style)
                ))
                .style(move |_| repaint_marker(start).into())
                .into(),
            )
            .chain(tasks_rendered),
        )
        .into()
    }

    async fn load_everything(api_token: String) -> Message {
        let client = Client::from_api_token(&api_token);
        match tokio::try_join!(
            Preferences::load(&client),
            ExtendedMe::load(&client),
        ) {
            Ok((prefs, mut me)) => {
                me.preferences = prefs;
                Message::DataFetched(me)
            }
            Err(e) => Message::Error(e.to_string()),
        }
    }

    fn is_syncing(&self) -> bool {
        matches!(self.screen, Screen::Loaded(_))
            && self
                .state
                .current_profile()
                .sync_url
                .as_deref()
                .is_some_and(|url| !url.is_empty())
    }

    pub fn subscription(&self) -> iced::Subscription<Message> {
        use iced::keyboard::{on_key_press, Key};
        iced::Subscription::batch(vec![
            iced::time::every(std::time::Duration::from_secs(1))
                .map(|_| Message::Tick),
            iced::Subscription::batch(self.is_syncing().then(|| {
                iced::time::every(std::time::Duration::from_secs(5))
                    .map(|_| Message::SyncTick)
            })),
            iced::event::listen_with(|event, _status, _window| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    ..
                }) if is_select_all_on_foreign_layout(
                    &key,
                    physical_key,
                    modifiers,
                ) =>
                {
                    Some(Message::SelectAllFocused)
                }
                _ => None,
            }),
            // A focused text input captures Esc, so `on_key_press` below
            // never sees it
            iced::event::listen_with(|event, status, _window| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(NamedKey::Escape),
                    ..
                }) if status == iced::event::Status::Captured => {
                    Some(Message::RunningEntryProxy(
                        RunningEntryMessage::CancelDuration,
                    ))
                }
                _ => None,
            }),
            on_key_press(|key, modifiers| {
                let Key::Named(key) = key else {
                    return None;
                };
                match (key, modifiers) {
                    (NamedKey::Enter | NamedKey::Tab, m) => {
                        Some(Message::KeyPressed(key, m))
                    }
                    (
                        NamedKey::Escape
                        | NamedKey::ArrowUp
                        | NamedKey::ArrowDown,
                        m,
                    ) if m.is_empty() => Some(Message::KeyPressed(key, m)),
                    _ => None,
                }
            }),
            tray::clicks().map(Message::TrayClicked),
            iced::event::listen_with(|event, _status, _window| match event {
                iced::Event::Window(window::Event::Focused) => {
                    Some(Message::WindowFocused(true))
                }
                iced::Event::Window(window::Event::Unfocused) => {
                    Some(Message::WindowFocused(false))
                }
                _ => None,
            }),
            iced::Subscription::run_with_id(
                0,
                try_channel(1, run_lock::listener).map(|r| match r {
                    Ok(run_lock::ListenerMessage::AnotherStarted) => {
                        // Prevented launching another window, bring this to front
                        Message::Focus
                    }
                    Err(run_lock::ListenerStartError::AlreadyExists) => {
                        // Another instance has started after our initial ping
                        Message::Quit
                    }
                    _ => Message::Discarded,
                }),
            ),
        ])
    }

    pub fn theme(&self) -> iced::Theme {
        if self.state.customization().dark_mode {
            iced::Theme::Dracula
        } else {
            iced::Theme::Light
        }
    }
}

fn loading_message(error: &str, on_logout: Message) -> Element<'_, Message> {
    if error.is_empty() {
        center(text("Loading...").width(Fill).align_x(Center).size(48)).into()
    } else {
        center(
            column![
                text(format!("Error: {error}"))
                    .width(Fill)
                    .align_x(Center)
                    .size(24),
                button("Log Out")
                    .on_press(on_logout)
                    .style(button::secondary),
            ]
            .align_x(iced::Center)
            .spacing(16.0),
        )
        .into()
    }
}

#[cfg(test)]
mod sync_poll_test {
    // Not `test`: that name is taken by `src/test.rs`
    use super::{App, LoginScreen, Message, Screen, TemporaryState, TimeEntry};
    use crate::entities::{ExtendedMe, Preferences, WorkspaceId};

    const PROFILE: &str = "default";

    fn app() -> App {
        let mut app = App::default();
        app.state.current_profile_mut().default_workspace =
            Some(WorkspaceId::default());
        app.screen = Screen::Loaded(TemporaryState::default());
        app
    }

    fn body(stop: &str) -> String {
        format!(
            r#"{{"entries": [{{"id": 1, "workspace_id": 0, "user_id": 5,
            "project_id": null, "description": "a", "tags": [],
            "start": "2026-01-01T10:00:00Z", "stop": {stop}, "duration": -1,
            "at": "2026-01-01T10:00:01Z"}}]}}"#
        )
    }

    fn fetched(app: &mut App, profile: &str, result: Result<String, String>) {
        let _task = app.update(Message::SyncFetched {
            profile: profile.to_owned(),
            result,
        });
    }

    #[test]
    fn feed_is_applied_without_leaving_the_screen() {
        let mut app = app();
        app.screen = Screen::Legal(crate::LegalInfo::new());
        fetched(&mut app, PROFILE, Ok(body("null")));
        let running = &app.state.current_profile().running_entry;
        assert_eq!(running.as_ref().map(|e| e.id), Some(1));
        assert!(matches!(app.screen, Screen::Legal(_)));
    }

    #[test]
    fn feed_after_logout_does_not_bring_the_profile_back() {
        let mut app = app();
        app.screen = Screen::Unauthed(LoginScreen::new());
        fetched(&mut app, PROFILE, Ok(body("null")));
        assert_eq!(app.state.current_profile().running_entry, None);
        assert_eq!(app.last_feed, None);
    }

    #[test]
    fn feed_of_another_profile_is_ignored() {
        let mut app = app();
        fetched(&mut app, "other", Ok(body("null")));
        assert_eq!(app.state.current_profile().running_entry, None);
        assert_eq!(app.last_feed, None);
    }

    #[test]
    fn failed_poll_keeps_state_and_error_line() {
        let mut app = app();
        let profile = app.state.current_profile_mut();
        profile.running_entry = Some(TimeEntry {
            id: 7,
            ..TimeEntry::default()
        });
        profile.time_entries = vec![TimeEntry {
            id: 8,
            ..TimeEntry::default()
        }];
        let (running, history) =
            (profile.running_entry.clone(), profile.time_entries.clone());
        fetched(&mut app, PROFILE, Err("x".to_owned()));
        assert_eq!(app.error, "");
        assert!(app.sync_failed);
        // The server answered with something else than a feed
        fetched(&mut app, PROFILE, Ok("<html>".to_owned()));
        assert_eq!(app.error, "");
        assert!(app.sync_failed);
        assert_eq!(app.last_feed, None);
        let after = app.state.current_profile();
        assert_eq!(after.running_entry, running);
        assert_eq!(after.time_entries, history);
        fetched(&mut app, PROFILE, Ok(body("null")));
        assert!(!app.sync_failed);
        assert_eq!(app.error, "");
    }

    #[test]
    fn same_response_is_not_applied_twice() {
        let mut app = app();
        fetched(&mut app, PROFILE, Ok(body("null")));
        // Stopped here, and the next poll still brings the old answer
        app.state.current_profile_mut().running_entry = None;
        fetched(&mut app, PROFILE, Ok(body("null")));
        assert_eq!(app.state.current_profile().running_entry, None);
    }

    #[test]
    fn full_load_forgets_the_feed() {
        let mut app = app();
        fetched(&mut app, PROFILE, Ok(body("null")));
        assert!(app.last_feed.is_some());
        let _task = app.update(Message::DataFetched(ExtendedMe {
            projects: vec![],
            workspaces: vec![],
            tags: vec![],
            time_entries: vec![],
            beginning_of_week: 0,
            default_workspace_id: None,
            preferences: Preferences::default(),
        }));
        assert_eq!(app.last_feed, None);
    }
}
