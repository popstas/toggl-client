use chrono::{DateTime, Duration, Local};
use iced::alignment::Vertical;
use iced::widget::{
    button, column, container, horizontal_space, hover, row, text,
};
use iced::{Element, Length};
use log::debug;
use serde::{Deserialize, Serialize, Serializer};

use crate::entities::{MaybeProject, Project, ProjectId, WorkspaceId};
use crate::utils::{duration_to_hms, maybe_vec_deserialize, Client, NetResult};
use crate::widgets::{icon_button, play_button, repaint_marker};

fn datetime_serialize_utc<S: Serializer>(
    x: &DateTime<Local>,
    s: S,
) -> Result<S::Ok, S::Error> {
    x.to_utc().serialize(s)
}

#[expect(clippy::ref_option)]
fn maybe_datetime_serialize_utc<S: Serializer>(
    x: &Option<DateTime<Local>>,
    s: S,
) -> Result<S::Ok, S::Error> {
    x.map(|d| d.to_utc()).serialize(s)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(Default))]
pub struct TimeEntry {
    pub description: Option<String>,
    pub duration: i64,
    pub id: u64,
    pub project_id: Option<ProjectId>,
    #[serde(serialize_with = "datetime_serialize_utc")]
    pub start: DateTime<Local>,
    #[serde(serialize_with = "maybe_datetime_serialize_utc")]
    pub stop: Option<DateTime<Local>>,
    #[serde(deserialize_with = "maybe_vec_deserialize")]
    pub tags: Vec<String>,
    pub user_id: u64,
    pub workspace_id: WorkspaceId,
    /// When the server last changed the entry. Read only: never sent back
    /// and not persisted, so entries from a state file have none.
    #[serde(default, skip_serializing)]
    pub at: Option<DateTime<Local>>,
}

impl TimeEntry {
    pub async fn load(
        before: Option<DateTime<Local>>,
        client: &Client,
    ) -> NetResult<Vec<Self>> {
        #[derive(Serialize)]
        struct QueryParams {
            #[serde(serialize_with = "maybe_datetime_serialize_utc")]
            before: Option<DateTime<Local>>,
        }

        let entries: Vec<Self> = client
            .get(format!("{}/api/v9/me/time_entries", Client::BASE_URL))
            .query(&QueryParams { before })
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(entries)
    }

    /// The running entry need not come first: the API sorts by start, which
    /// can be edited to precede finished entries.
    pub fn split_running(
        mut all_entries: Vec<Self>,
    ) -> (Option<Self>, Vec<Self>) {
        let running = all_entries
            .iter()
            .position(|e| e.duration < 0)
            .map(|i| all_entries.remove(i));
        (running, all_entries)
    }

    pub async fn save(&self, client: &Client) -> NetResult<Self> {
        #[derive(Serialize)]
        struct UpdateRequest<'a> {
            #[serde(flatten)]
            entry: &'a TimeEntry,
            tag_action: &'a str,
        }

        debug!("Updating a time entry {}...", self.id);
        client
            .put(format!(
                "{}/api/v9/workspaces/{}/time_entries/{}",
                Client::BASE_URL,
                self.workspace_id,
                self.id
            ))
            .json(&UpdateRequest {
                entry: self,
                tag_action: "delete",
            })
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    /// This running entry moved so that it has lasted `elapsed` by `now`.
    pub fn restarted(&self, elapsed: Duration, now: DateTime<Local>) -> Self {
        Self {
            start: now - elapsed,
            // The API's marker of a running entry, along with a null `stop`
            duration: -1,
            ..self.clone()
        }
    }

    pub async fn stop(&self, client: &Client) -> NetResult<Self> {
        debug!("Stopping a time entry {}...", self.id);
        assert!(
            self.stop.is_none(),
            "Attempted to stop an already stopped entry"
        );
        client
            .patch(format!(
                "{}/api/v9/workspaces/{}/time_entries/{}/stop",
                Client::BASE_URL,
                self.workspace_id,
                self.id
            ))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    pub async fn delete(&self, client: &Client) -> NetResult<()> {
        debug!("Deleting a time entry {}...", self.id);
        client
            .delete(format!(
                "{}/api/v9/workspaces/{}/time_entries/{}",
                Client::BASE_URL,
                self.workspace_id,
                self.id
            ))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn create_running(
        description: Option<String>,
        workspace_id: WorkspaceId,
        project_id: Option<ProjectId>,
        tags: Vec<String>,
        client: &Client,
    ) -> NetResult<Self> {
        debug!("Creating a time entry...");
        let entry = CreateTimeEntry {
            created_with: "ST-Toggl-Client".to_owned(),
            description,
            duration: -1,
            start: Local::now(),
            workspace_id,
            project_id,
            tags,
        };
        client
            .post(format!(
                "{}/api/v9/workspaces/{}/time_entries",
                Client::BASE_URL,
                entry.workspace_id
            ))
            .json(&entry)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    pub async fn duplicate(self, client: &Client) -> NetResult<Self> {
        Self::create_running(
            self.description,
            self.workspace_id,
            self.project_id,
            self.tags,
            client,
        )
        .await
    }
}

#[derive(Clone, Debug, Serialize)]
struct CreateTimeEntry {
    created_with: String,
    description: Option<String>,
    duration: i64,
    #[serde(serialize_with = "datetime_serialize_utc")]
    start: DateTime<Local>,
    workspace_id: WorkspaceId,
    project_id: Option<ProjectId>,
    tags: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum TimeEntryMessage {
    Edit(TimeEntry),
    Duplicate(TimeEntry),
}

impl TimeEntry {
    pub fn get_duration(&self) -> Duration {
        self.stop.unwrap_or_else(|| {
            Local::now().with_timezone(&self.start.timezone())
        }) - self.start
    }

    pub fn duration_string(&self) -> String {
        duration_to_hms(&self.get_duration())
    }

    pub fn project(&self, projects: &[Project]) -> MaybeProject {
        projects
            .iter()
            .find(|p| Some(p.id) == self.project_id)
            .cloned()
            .into()
    }

    pub fn description_text(&self) -> String {
        self.description
            .clone()
            .unwrap_or_else(|| "<NO DESCRIPTION>".to_owned())
    }

    pub fn view(&self, projects: &[Project]) -> Element<'_, TimeEntryMessage> {
        const PLAY_WIDTH: u16 = 28;
        // 50 is too narrow for 10+ hours.
        const DURATION_WIDTH: u16 = 60;
        const GAP: u16 = 10;
        // `button`'s own side padding, which iced does not export
        const BUTTON_PADDING: u16 = 10;

        let project = self.project(projects);
        let name = self.description_text();
        let entry = button(
            row![
                column![
                    text(name)
                        .width(Length::Fill)
                        .wrapping(text::Wrapping::None),
                    project.project_badge(None)
                ],
                // Kept free for the play button shown on hover
                horizontal_space().width(PLAY_WIDTH),
                // The right edge matches the day total, see `day_group`.
                container(text(self.duration_string()))
                    .align_right(DURATION_WIDTH)
            ]
            .spacing(GAP)
            .padding(iced::Padding {
                right: GAP.into(),
                ..iced::Padding::default()
            })
            .align_y(Vertical::Center),
        )
        .on_press_with(|| TimeEntryMessage::Edit(self.clone()))
        .clip(true)
        .style(|theme, status| {
            // The marker changes with hover too: tiny-skia pads the damage of
            // a changed quad, but not of the play button's layer, which at
            // some scale factors erases the separator below the row
            let idle = status == button::Status::Active;
            button::text(theme, status)
                .with_background(repaint_marker((self.id, idle)))
        });
        let play = icon_button(iced_fonts::Bootstrap::PlayFill)
            .style(play_button)
            .on_press_with(|| TimeEntryMessage::Duplicate(self.clone()))
            .width(PLAY_WIDTH);
        // `hover` lays this over the whole row, so it shows with the cursor
        // anywhere on the entry; the padding puts it over the free space
        hover(
            entry,
            container(play)
                .align_right(Length::Fill)
                .center_y(Length::Fill)
                .padding(iced::Padding {
                    right: (BUTTON_PADDING + GAP + DURATION_WIDTH + GAP).into(),
                    ..iced::Padding::default()
                }),
        )
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::shadow_unrelated)]

    use std::collections::HashSet;
    use std::fmt::Debug;
    use std::hash::Hash;

    use iced::advanced::layout::{Layout, Limits};
    use iced::advanced::widget::Tree;
    use iced::advanced::{clipboard, renderer, Shell};
    use iced::{mouse, Element, Event, Point, Rectangle, Size, Theme};
    use iced_tiny_skia::graphics::damage;
    use iced_tiny_skia::Layer;

    use super::{TimeEntry, TimeEntryMessage};
    use crate::test::test_client;
    use crate::ExtendedMe;

    #[test]
    fn at_is_never_sent() {
        let entry = TimeEntry {
            at: Some(chrono::Local::now()),
            ..TimeEntry::default()
        };
        let json = serde_json::to_value(&entry).expect("serializes");
        assert!(json.get("at").is_none());
    }

    fn child(layout: Layout<'_>, i: usize) -> Layout<'_> {
        layout.children().nth(i).expect("child")
    }

    const SIZE: Size = Size::new(500.0, 500.0);

    fn test_renderer() -> iced::Renderer {
        iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(
            iced::Font::DEFAULT,
            16.into(),
        ))
    }

    fn lay_out(
        view: &Element<'_, TimeEntryMessage>,
    ) -> (Tree, iced::advanced::layout::Node) {
        let mut tree = Tree::new(view);
        let node = view.as_widget().layout(
            &mut tree,
            &test_renderer(),
            &Limits::new(Size::ZERO, SIZE),
        );
        (tree, node)
    }

    #[test]
    fn hover_damages_past_the_row_edges() {
        let entry = TimeEntry::default();
        let view = entry.view(&[]);
        let (tree, node) = lay_out(&view);
        let layers = |cursor| {
            let mut renderer = test_renderer();
            view.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dracula,
                &renderer::Style::default(),
                Layout::new(&node),
                cursor,
                &Rectangle::with_size(SIZE),
            );
            let iced::Renderer::Secondary(mut renderer) = renderer else {
                unreachable!("built as tiny-skia")
            };
            renderer.layers().to_vec()
        };

        let over = mouse::Cursor::Available(Point::new(5.0, 5.0));
        let damage = damage::diff(
            &layers(mouse::Cursor::Unavailable),
            &layers(over),
            |layer| vec![layer.bounds],
            Layer::damage,
        );
        // Else the separator below the row is erased at some scale factors
        let bottom = node.bounds().height;
        assert!(damage.iter().any(|r| r.y + r.height > bottom));
    }

    #[test]
    fn play_button_covers_the_space_kept_for_it() {
        let entry = TimeEntry::default();
        let mut view = entry.view(&[]);
        let renderer = test_renderer();
        let (mut tree, node) = lay_out(&view);
        let layout = Layout::new(&node);

        // hover: [row button, container of the play button]
        let space = child(child(child(layout, 0), 0), 1).bounds();
        let play = child(child(layout, 1), 0).bounds();
        assert_eq!(
            (play.x, play.width, play.center_y()),
            (space.x, space.width, space.center_y())
        );

        let mut click = |at: Point| {
            let mut messages = Vec::new();
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                view.as_widget_mut().on_event(
                    &mut tree,
                    Event::Mouse(event),
                    layout,
                    mouse::Cursor::Available(at),
                    &renderer,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &Rectangle::with_size(SIZE),
                );
            }
            messages
        };
        assert!(matches!(
            click(play.center())[..],
            [TimeEntryMessage::Duplicate(_)]
        ));
        assert!(matches!(
            click(Point::new(play.x - 1.0, play.center_y()))[..],
            [TimeEntryMessage::Edit(_)]
        ));
    }

    #[tokio::test]
    async fn test_crud_cycle() {
        let client = test_client();
        let me = ExtendedMe::load(&client).await.expect("get self");
        let ws = me.workspaces.first().expect("no workspace").id;
        let initial_count = me.time_entries.len();

        TimeEntry::create_running(
            Some("Test".to_owned()),
            ws,
            None,
            vec![],
            &client,
        )
        .await
        .expect("create");
        let entries =
            TimeEntry::load(None, &client).await.expect("get entries");
        assert_eq!(entries.len(), initial_count + 1);
        assert_eq!(entries[0].description, Some("Test".to_owned()));
        let (running, _) = TimeEntry::split_running(entries);
        assert!(running.is_some());

        let mut last = {
            running.unwrap().stop(&client).await.expect("stop");
            let entries =
                TimeEntry::load(None, &client).await.expect("get entries");
            assert_eq!(entries.len(), initial_count + 1);
            assert_eq!(entries[0].description, Some("Test".to_owned()));
            let (running, entries) = TimeEntry::split_running(entries);
            assert!(running.is_none());
            entries[0].clone()
        };

        // Respect API limits
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let mut last = {
            last.description = Some("Other".to_owned());
            last.save(&client).await.expect("update");
            let entries =
                TimeEntry::load(None, &client).await.expect("get entries");
            assert_eq!(entries.len(), initial_count + 1);
            assert_eq!(entries[0].description, Some("Other".to_owned()));
            entries[0].clone()
        };

        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let mut last = {
            last.tags = vec!["foo".to_owned(), "bar".to_owned()];
            last.save(&client).await.expect("update");
            let entries =
                TimeEntry::load(None, &client).await.expect("get entries");
            assert_ignore_order(
                entries[0].tags.clone(),
                vec!["foo".to_owned(), "bar".to_owned()],
            );
            entries[0].clone()
        };

        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let last = {
            last.tags = vec!["foo".to_owned(), "baz".to_owned()];
            last.save(&client).await.expect("update");
            let entries =
                TimeEntry::load(None, &client).await.expect("get entries");
            assert_ignore_order(
                entries[0].tags.clone(),
                vec!["foo".to_owned(), "baz".to_owned()],
            );
            entries[0].clone()
        };

        let last = {
            // delete
            last.delete(&client).await.expect("delete");
            let entries =
                TimeEntry::load(None, &client).await.expect("get entries");
            assert_eq!(entries.len(), initial_count);
            entries.last().cloned()
        };

        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        TimeEntry::load(last.map(|e| e.start), &client)
            .await
            .expect("get older");
    }

    #[test]
    fn running_entry_is_found_anywhere_in_the_list() {
        // The API sorts by start, and an edit can move the running entry's
        // start behind finished entries
        let e = |id, duration| TimeEntry {
            duration,
            id,
            ..Default::default()
        };
        let ids = |v: &[TimeEntry]| v.iter().map(|e| e.id).collect::<Vec<_>>();
        for list in [
            vec![e(1, -1), e(2, 60), e(3, 60)],
            vec![e(2, 60), e(1, -1), e(3, 60)],
            vec![e(2, 60), e(3, 60), e(1, -1)],
        ] {
            let (running, rest) = TimeEntry::split_running(list);
            assert_eq!(running.map(|e| e.id), Some(1));
            assert_eq!(ids(&rest), [2, 3]);
        }
        let (running, rest) =
            TimeEntry::split_running(vec![e(2, 60), e(3, 60)]);
        assert!(running.is_none());
        assert_eq!(ids(&rest), [2, 3]);
    }

    #[test]
    fn restarted_entry_stays_running() {
        let now = chrono::Local::now();
        let entry = TimeEntry {
            id: 7,
            duration: -1700000000,
            ..Default::default()
        };
        let changed = entry.restarted(chrono::Duration::minutes(83), now);
        assert_eq!(changed.id, 7);
        assert_eq!(changed.start, now - chrono::Duration::minutes(83));
        let v = serde_json::to_value(&changed).expect("serialize");
        assert_eq!(v["duration"], -1);
        assert_eq!(v["stop"], serde_json::Value::Null);
    }

    #[test]
    fn create_request_carries_tags() {
        let req = super::CreateTimeEntry {
            created_with: "x".to_owned(),
            description: None,
            duration: -1,
            start: chrono::Local::now(),
            workspace_id: crate::entities::WorkspaceId::default(),
            project_id: None,
            tags: vec!["a".to_owned(), "b".to_owned()],
        };
        let v = serde_json::to_value(&req).expect("serialize");
        assert_eq!(v["tags"], serde_json::json!(["a", "b"]));
    }

    fn assert_ignore_order<T: Eq + Hash + Debug>(
        got: impl IntoIterator<Item = T>,
        expected: impl IntoIterator<Item = T>,
    ) {
        let got: HashSet<_> = got.into_iter().collect();
        let expected: HashSet<_> = expected.into_iter().collect();
        assert_eq!(got, expected);
    }
}
