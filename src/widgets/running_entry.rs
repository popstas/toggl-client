use chrono::Local;
use iced::alignment::{Horizontal, Vertical};
use iced::keyboard::key::Named;
use iced::keyboard::Modifiers;
use iced::widget::{button, column, container, row, text, text_input};
use iced::{Border, Color, Length, Task as Command};
use iced_aw::{drop_down, DropDown};
use log::{info, warn};

use super::CustomWidget;
use crate::state::{EntryEditAction, EntryEditInfo, State};
use crate::time_entry::TimeEntry;
use crate::utils::{parse_duration, Client};
use crate::widgets::icon_button;

const DURATION_INPUT: &str = "running-duration";

#[derive(Clone, Debug, Default)]
pub struct RunningEntry {
    /// Id of the entry whose duration is being typed, and the text so far.
    duration_edit: Option<(u64, String)>,
    /// What that text was when the field opened.
    duration_opened_with: String,
    draft_description: String,
    /// Index into the current suggestions; `None` means free text.
    highlighted: Option<usize>,
    /// The list was closed by Esc or a click away, until the next input.
    dismissed: bool,
    /// Number of suggestions for the current draft, for key handling
    /// (`handle_key` has no access to the state).
    visible_count: usize,
}

#[derive(Clone, Debug)]
pub enum RunningEntryMessage {
    // Private
    Create,
    EditDraft(String),
    StartSuggestion(Box<TimeEntry>),
    Dismiss,
    Stop,
    SubmitOk(Box<TimeEntry>),
    EditDuration,
    DurationDraft(String),
    SubmitDuration,
    // Public
    CancelDuration,
    StartEditing(Box<TimeEntry>),
    Error(String),
    SyncUpdate(EntryEditInfo),
}

impl CustomWidget<RunningEntryMessage> for RunningEntry {
    fn view(&self, state: &State) -> iced::Element<'_, RunningEntryMessage> {
        let profile = state.current_profile();
        let Some(entry) = profile.running_entry.clone() else {
            return self.new_entry_input(state);
        };

        let project = entry.project(&profile.projects);
        let name = entry.description_text();
        let duration = match &self.duration_edit {
            Some((id, draft)) if *id == entry.id => duration_input(draft),
            _ => button(text(entry.duration_string()))
                .padding(0)
                .style(|_, _| button::Style {
                    text_color: Color::WHITE,
                    ..button::Style::default()
                })
                .on_press(RunningEntryMessage::EditDuration)
                .into(),
        };
        container(
            row![
                button(text(name).wrapping(text::Wrapping::None))
                    .width(Length::Fill)
                    .style(|_, _| button::Style {
                        text_color: Color::WHITE,
                        ..button::Style::default()
                    })
                    .on_press_with(move || RunningEntryMessage::StartEditing(
                        Box::new(entry.clone())
                    ))
                    .clip(true),
                column![
                    // 50 is too narrow for 10+ hours
                    container(duration).align_right(60),
                    project.project_badge(Some(iced::color!(0x161616))),
                ]
                .align_x(Horizontal::Right)
                .padding([4, 0]),
                icon_button(iced_fonts::Bootstrap::Pause)
                    .style(button::primary)
                    .on_press(RunningEntryMessage::Stop)
                    .width(Length::Fixed(28.0)),
            ]
            .spacing(10)
            .padding(iced::Padding {
                right: 10.0,
                top: 4.0,
                bottom: 4.0,
                left: 0.0,
            })
            .align_y(Vertical::Center),
        )
        .style(|_| container::Style {
            background: Some(iced::color!(0x161616).into()),
            text_color: Some(Color::WHITE),
            ..container::Style::default()
        })
        .into()
    }

    #[expect(clippy::too_many_lines)]
    fn update(
        &mut self,
        message: RunningEntryMessage,
        state: &State,
    ) -> Command<RunningEntryMessage> {
        use RunningEntryMessage::*;
        let profile = state.current_profile();
        match message {
            Create => {
                let picked = self.highlighted.and_then(|i| {
                    suggestions(
                        &profile.time_entries,
                        &self.draft_description,
                        SUGGESTION_LIMIT,
                    )
                    .get(i)
                    .map(|e| (*e).clone())
                });
                if let Some(entry) = picked {
                    return Command::done(StartSuggestion(Box::new(entry)));
                }
                let token = state.api_token();
                let description = self.draft_description.clone();
                let Some(workspace_id) = profile.default_workspace else {
                    return Command::done(Error(
                        "No workspace selected!".to_owned(),
                    ));
                };
                let project_id = profile.default_project;
                Command::future(async move {
                    let client = Client::from_api_token(&token);
                    let fut = TimeEntry::create_running(
                        Some(description),
                        workspace_id,
                        project_id,
                        vec![],
                        &client,
                    );
                    match fut.await {
                        Err(e) => Error(e.to_string()),
                        Ok(entry) => SubmitOk(Box::new(entry)),
                    }
                })
            }
            StartSuggestion(entry) => {
                let token = state.api_token();
                Command::future(async move {
                    let client = Client::from_api_token(&token);
                    match entry.duplicate(&client).await {
                        Err(e) => Error(e.to_string()),
                        Ok(entry) => SubmitOk(Box::new(entry)),
                    }
                })
            }
            SubmitOk(entry) => {
                self.draft_description = String::new();
                self.highlighted = None;
                self.dismissed = false;
                self.visible_count = 0;
                Command::done(SyncUpdate(EntryEditInfo {
                    action: EntryEditAction::Create,
                    entry: *entry,
                }))
            }
            EditDraft(text) => {
                self.on_draft_changed(text, &profile.time_entries);
                Command::none()
            }
            Dismiss => {
                self.dismissed = true;
                self.highlighted = None;
                Command::none()
            }
            Stop => {
                if let Some(entry) = profile.running_entry.clone() {
                    info!("Stopping running entry {}...", entry.id);
                    let token = state.api_token();
                    Command::future(async move {
                        let client = Client::from_api_token(&token);
                        match entry.stop(&client).await {
                            Err(e) => Error(e.to_string()),
                            Ok(entry) => SyncUpdate(EntryEditInfo {
                                action: EntryEditAction::Update,
                                entry,
                            }),
                        }
                    })
                } else {
                    warn!("Requested to stop a nonexistent running entry.");
                    Command::none()
                }
            }
            EditDuration => self.edit_duration(state),
            DurationDraft(text) => {
                if let Some((_, draft)) = &mut self.duration_edit {
                    *draft = text;
                }
                Command::none()
            }
            SubmitDuration => self.submit_duration(state),
            CancelDuration => {
                self.duration_edit = None;
                Command::none()
            }
            _ => Command::none(),
        }
    }

    fn handle_key(
        &mut self,
        key: Named,
        _modifiers: Modifiers,
    ) -> Option<Command<RunningEntryMessage>> {
        if key == Named::Escape && self.duration_edit.take().is_some() {
            return Some(Command::none());
        }
        let n = self.visible_count;
        if n == 0 || self.dismissed {
            return None;
        }
        match key {
            Named::ArrowDown => {
                self.highlighted =
                    Some(self.highlighted.map_or(0, |i| (i + 1) % n));
            }
            Named::ArrowUp => {
                self.highlighted =
                    Some(self.highlighted.map_or(n - 1, |i| (i + n - 1) % n));
            }
            Named::Escape => {
                self.dismissed = true;
                self.highlighted = None;
            }
            _ => return None,
        }
        Some(Command::none())
    }
}

fn duration_input(draft: &str) -> iced::Element<'static, RunningEntryMessage> {
    let valid = parse_duration(draft).is_some();
    text_input("h:mm", draft)
        .id(DURATION_INPUT)
        .on_input(RunningEntryMessage::DurationDraft)
        .on_submit(RunningEntryMessage::SubmitDuration)
        .align_x(Horizontal::Right)
        .padding(0)
        .width(Length::Fixed(60.0))
        .style(move |theme: &iced::Theme, status| {
            let mut style = text_input::default(theme, status);
            if !valid {
                style.border.color = theme.palette().danger;
                style.value = theme.palette().danger;
            }
            style
        })
        .into()
}

impl RunningEntry {
    fn edit_duration(&mut self, state: &State) -> Command<RunningEntryMessage> {
        let Some(entry) = &state.current_profile().running_entry else {
            return Command::none();
        };
        self.duration_opened_with = entry.duration_string();
        self.duration_edit =
            Some((entry.id, self.duration_opened_with.clone()));
        text_input::focus(DURATION_INPUT)
            .chain(text_input::select_all(DURATION_INPUT))
    }

    fn submit_duration(
        &mut self,
        state: &State,
    ) -> Command<RunningEntryMessage> {
        let Some(entry) = self.take_duration_change(state) else {
            return Command::none();
        };
        let token = state.api_token();
        Command::future(async move {
            let client = Client::from_api_token(&token);
            match entry.save(&client).await {
                Err(e) => RunningEntryMessage::Error(e.to_string()),
                Ok(entry) => RunningEntryMessage::SyncUpdate(EntryEditInfo {
                    action: EntryEditAction::Update,
                    entry,
                }),
            }
        })
    }

    /// The running entry to save for the typed duration, closing the field.
    fn take_duration_change(&mut self, state: &State) -> Option<TimeEntry> {
        let (id, draft) = self.duration_edit.as_ref()?;
        // Same as Esc: saving it would roll the running timer back
        if *draft == self.duration_opened_with {
            self.duration_edit = None;
            return None;
        }
        // Invalid input: stay in the field
        let elapsed = parse_duration(draft)?;
        let changed = state
            .current_profile()
            .running_entry
            .as_ref()
            .filter(|e| e.id == *id)
            .map(|e| e.restarted(elapsed, Local::now()));
        self.duration_edit = None;
        changed
    }

    /// Close the duration field once its entry is no longer the running one.
    pub fn drop_stale_edit(&mut self, running_id: Option<u64>) {
        if self
            .duration_edit
            .as_ref()
            .is_some_and(|(id, _)| Some(*id) != running_id)
        {
            self.duration_edit = None;
        }
    }

    fn on_draft_changed(&mut self, text: String, entries: &[TimeEntry]) {
        self.visible_count =
            suggestions(entries, &text, SUGGESTION_LIMIT).len();
        self.draft_description = text;
        self.highlighted = None;
        self.dismissed = false;
    }

    fn new_entry_input(
        &self,
        state: &State,
    ) -> iced::Element<'_, RunningEntryMessage> {
        let profile = state.current_profile();
        let list = suggestions(
            &profile.time_entries,
            &self.draft_description,
            SUGGESTION_LIMIT,
        );
        let expanded = !self.dismissed && !list.is_empty();
        let items: Vec<iced::Element<'_, RunningEntryMessage>> = list
            .into_iter()
            .enumerate()
            .map(|(i, entry)| {
                let highlighted = self.highlighted == Some(i);
                let mut meta = row![entry
                    .project(&profile.projects)
                    .project_badge(Some(SUGGESTION_HIGHLIGHT))]
                .spacing(6)
                .align_y(Vertical::Center);
                if !entry.tags.is_empty() {
                    meta = meta.push(
                        text(entry.tags.join(", "))
                            .size(12)
                            .color(iced::color!(0xd8d8d8)),
                    );
                }
                button(column![
                    text(entry.description_text())
                        .wrapping(text::Wrapping::None),
                    meta
                ])
                .style(move |_, status| {
                    let background = if highlighted {
                        SUGGESTION_HIGHLIGHT
                    } else if matches!(
                        status,
                        button::Status::Hovered | button::Status::Pressed
                    ) {
                        iced::color!(0x2a2a2a)
                    } else {
                        iced::color!(0x161616)
                    };
                    button::Style {
                        background: Some(background.into()),
                        text_color: Color::WHITE,
                        ..button::Style::default()
                    }
                })
                .on_press(RunningEntryMessage::StartSuggestion(Box::new(
                    entry.clone(),
                )))
                .width(Length::Fill)
                .clip(true)
                .into()
            })
            .collect();
        let overlay = container(iced::widget::Column::with_children(items))
            .style(|_| container::Style {
                background: Some(iced::color!(0x161616).into()),
                text_color: Some(Color::WHITE),
                border: Border {
                    color: iced::color!(0x444444),
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..container::Style::default()
            });
        let input = row![
            text_input("Create new entry...", &self.draft_description)
                .id("running-entry-input")
                .style(|_, _| text_input::Style {
                    background: iced::color!(0x161616).into(),
                    border: iced::Border::default(),
                    icon: Color::WHITE,
                    placeholder: iced::color!(0xd8d8d8),
                    value: Color::WHITE,
                    selection: Color::WHITE,
                })
                .on_input(RunningEntryMessage::EditDraft)
                .on_submit(RunningEntryMessage::Create),
            button("Create").on_press(RunningEntryMessage::Create)
        ];
        // The overlay is as wide as the input row (the `DropDown` default),
        // so unlike `TagEditor` it needs no width/height restrictions.
        DropDown::new(input, overlay, expanded)
            .on_dismiss(RunningEntryMessage::Dismiss)
            .alignment(drop_down::Alignment::Bottom)
            .offset(drop_down::Offset { x: 0.0, y: 2.0 })
            .into()
    }
}

pub const SUGGESTION_LIMIT: usize = 7;
/// The lightest suggestion background, so text readable on it is readable on
/// the others too.
const SUGGESTION_HIGHLIGHT: iced::Color = iced::color!(0x333333);

/// Past entries whose description contains `query`, newest first,
/// deduplicated by (description, project, tags).
pub fn suggestions<'a>(
    entries: &'a [TimeEntry],
    query: &str,
    limit: usize,
) -> Vec<&'a TimeEntry> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return vec![];
    }
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for entry in entries {
        let Some(desc) = entry.description.as_deref() else {
            continue;
        };
        // `ProjectId` is not `Hash`, so dedup with a `Vec`: at most a few
        // hundred entries are loaded.
        let key = (desc, entry.project_id, &entry.tags);
        if desc.to_lowercase().contains(&query) && !seen.contains(&key) {
            seen.push(key);
            out.push(entry);
            if out.len() == limit {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod test {
    use iced::keyboard::key::Named;
    use iced::keyboard::Modifiers;

    use super::{
        suggestions, CustomWidget as _, RunningEntry, RunningEntryMessage,
    };
    use crate::entities::ProjectId;
    use crate::state::State;
    use crate::time_entry::TimeEntry;

    fn running(id: u64) -> State {
        let mut state = State::default();
        state.current_profile_mut().running_entry = Some(TimeEntry {
            id,
            start: chrono::Local::now() - chrono::Duration::seconds(330),
            duration: -1,
            ..Default::default()
        });
        state
    }

    /// Widget with the duration field open on entry 1.
    fn editing() -> (RunningEntry, State) {
        let state = running(1);
        let mut widget = RunningEntry::default();
        let _ = widget.update(RunningEntryMessage::EditDuration, &state);
        (widget, state)
    }

    fn draft(widget: &RunningEntry) -> Option<&str> {
        widget.duration_edit.as_ref().map(|(_, s)| s.as_str())
    }

    #[test]
    fn duration_edit_starts_with_the_current_value() {
        assert_eq!(draft(&editing().0), Some("0:05:30"));
    }

    #[test]
    fn invalid_duration_keeps_the_field_open() {
        let (mut w, state) = editing();
        let _ = w.update(
            RunningEntryMessage::DurationDraft("abc".to_owned()),
            &state,
        );
        let _ = w.update(RunningEntryMessage::SubmitDuration, &state);
        assert_eq!(draft(&w), Some("abc"));
    }

    #[test]
    fn valid_duration_closes_the_field() {
        let (mut w, state) = editing();
        let _ = w.update(
            RunningEntryMessage::DurationDraft("123".to_owned()),
            &state,
        );
        let _ = w.update(RunningEntryMessage::SubmitDuration, &state);
        assert_eq!(draft(&w), None);
    }

    #[test]
    fn enter_on_unchanged_text_leaves_without_saving() {
        // Saving it would roll the timer back by the time the field was open
        let (mut untouched, state) = editing();
        assert_eq!(untouched.take_duration_change(&state), None);
        assert_eq!(draft(&untouched), None);

        let (mut retyped, same) = editing();
        for text in ["0:05:3", "0:05:30"] {
            let _ = retyped.update(
                RunningEntryMessage::DurationDraft(text.to_owned()),
                &same,
            );
        }
        assert_eq!(retyped.take_duration_change(&same), None);
        assert_eq!(draft(&retyped), None);
    }

    #[test]
    fn enter_on_changed_text_saves() {
        let (mut w, state) = editing();
        let _ = w.update(
            RunningEntryMessage::DurationDraft("123".to_owned()),
            &state,
        );
        assert_eq!(w.take_duration_change(&state).map(|e| e.id), Some(1));
    }

    #[test]
    fn escape_closes_the_duration_field() {
        // Unfocused field: the key arrives through `handle_key`
        let (mut w, _) = editing();
        assert!(w.handle_key(Named::Escape, Modifiers::empty()).is_some());
        assert_eq!(draft(&w), None);
        // Focused field: iced captures the key, `main` sends a message
        let (mut focused, state) = editing();
        let _ = focused.update(RunningEntryMessage::CancelDuration, &state);
        assert_eq!(draft(&focused), None);
    }

    #[test]
    fn duration_field_closes_only_when_the_entry_goes_away() {
        let (mut w, _) = editing();
        w.drop_stale_edit(Some(1));
        assert!(draft(&w).is_some());
        w.drop_stale_edit(Some(2));
        assert_eq!(draft(&w), None);

        let (mut stopped, _) = editing();
        stopped.drop_stale_edit(None);
        assert_eq!(draft(&stopped), None);
    }

    fn e(
        id: u64,
        desc: Option<&str>,
        project: Option<u64>,
        tags: &[&str],
    ) -> TimeEntry {
        TimeEntry {
            id,
            description: desc.map(str::to_owned),
            project_id: project.map(ProjectId::new),
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn cyrillic_case_insensitive() {
        let es = [e(1, Some("Обед"), None, &[])];
        assert_eq!(suggestions(&es, "обе", 7).len(), 1);
        assert_eq!(suggestions(&es, "ОБЕ", 7).len(), 1);
    }

    #[test]
    fn substring_anywhere() {
        let es = [e(1, Some("ревью кода"), None, &[])];
        assert_eq!(suggestions(&es, "код", 7).len(), 1);
    }

    #[test]
    fn empty_or_blank_query_gives_nothing() {
        let es = [e(1, Some("a"), None, &[])];
        assert_eq!(suggestions(&es, "", 7).len(), 0);
        assert_eq!(suggestions(&es, "   ", 7).len(), 0);
    }

    #[test]
    fn dedup_keeps_newest_first() {
        let es = [
            e(3, Some("a"), Some(1), &["t"]),
            e(2, Some("a"), Some(1), &["t"]),
            e(1, Some("ab"), None, &[]),
        ];
        let ids: Vec<u64> =
            suggestions(&es, "a", 7).iter().map(|x| x.id).collect();
        assert_eq!(ids, [3, 1]);
    }

    #[test]
    fn same_description_different_project_kept() {
        let es = [e(2, Some("a"), Some(1), &[]), e(1, Some("a"), Some(2), &[])];
        assert_eq!(suggestions(&es, "a", 7).len(), 2);
    }

    #[test]
    fn skips_entries_without_description_and_respects_limit() {
        let mut es: Vec<TimeEntry> = (0..10)
            .map(|i| e(i, Some(&format!("x{i}")), None, &[]))
            .collect();
        es.push(e(99, None, None, &[]));
        assert_eq!(suggestions(&es, "x", 7).len(), 7);
    }

    #[test]
    fn arrows_cycle_highlight() {
        let mut w = RunningEntry {
            visible_count: 3,
            ..Default::default()
        };
        w.handle_key(Named::ArrowDown, Modifiers::empty());
        assert_eq!(w.highlighted, Some(0));
        w.handle_key(Named::ArrowUp, Modifiers::empty());
        assert_eq!(w.highlighted, Some(2));
        w.handle_key(Named::ArrowDown, Modifiers::empty());
        assert_eq!(w.highlighted, Some(0));
    }

    #[test]
    fn up_from_nothing_goes_to_last() {
        let mut w = RunningEntry {
            visible_count: 3,
            ..Default::default()
        };
        w.handle_key(Named::ArrowUp, Modifiers::empty());
        assert_eq!(w.highlighted, Some(2));
    }

    #[test]
    fn escape_dismisses() {
        let mut w = RunningEntry {
            visible_count: 3,
            highlighted: Some(1),
            ..Default::default()
        };
        w.handle_key(Named::Escape, Modifiers::empty());
        assert!(w.dismissed);
        assert_eq!(w.highlighted, None);
    }

    #[test]
    fn keys_ignored_while_running() {
        let mut w = RunningEntry::default(); // visible_count == 0
        assert!(w.handle_key(Named::ArrowDown, Modifiers::empty()).is_none());
        assert_eq!(w.highlighted, None);
    }

    #[test]
    fn keys_ignored_when_dismissed() {
        let mut w = RunningEntry {
            visible_count: 3,
            dismissed: true,
            ..Default::default()
        };
        assert!(w.handle_key(Named::ArrowDown, Modifiers::empty()).is_none());
    }

    #[test]
    fn edit_draft_resets_highlight() {
        let es = [e(1, Some("abc"), None, &[]), e(2, Some("abz"), None, &[])];
        let mut w = RunningEntry {
            highlighted: Some(5),
            dismissed: true,
            visible_count: 9,
            ..Default::default()
        };
        w.on_draft_changed("ab".to_owned(), &es);
        assert_eq!(w.highlighted, None);
        assert!(!w.dismissed);
        assert_eq!(w.visible_count, 2);
        assert_eq!(w.draft_description, "ab");
    }
}
