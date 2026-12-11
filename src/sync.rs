//! Changes made in other clients, served as JSON by the user's own webhook
//! receiver (see README, "Sync with other clients").

use serde::Deserialize;

use crate::time_entry::TimeEntry;

#[derive(Clone, Debug, Deserialize)]
pub struct FeedEntry {
    #[serde(flatten)]
    pub entry: TimeEntry,
    /// A tombstone: the entry no longer exists.
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Deserialize)]
struct Feed {
    entries: Vec<FeedEntry>,
}

pub fn parse(body: &str) -> serde_json::Result<Vec<FeedEntry>> {
    serde_json::from_str::<Feed>(body).map(|feed| feed.entries)
}

#[cfg(test)]
mod test {
    use super::parse;

    const FEED: &str = r#"{"entries": [
      {"id": 1, "workspace_id": 10, "user_id": 5, "project_id": null,
       "description": "a", "tags": ["x"], "start": "2026-01-01T10:00:00Z",
       "stop": null, "duration": -1767261600,
       "at": "2026-01-01T10:00:01.5Z", "deleted": false, "extra": 1}
    ]}"#;

    #[test]
    fn parses_a_feed() {
        let feed = parse(FEED).expect("valid feed");
        assert_eq!(feed.len(), 1);
        let item = &feed[0];
        assert_eq!(item.entry.id, 1);
        assert_eq!(item.entry.tags, ["x"]);
        assert_eq!(item.entry.stop, None);
        assert!(item.entry.at.is_some());
        assert!(!item.deleted);
    }

    #[test]
    fn tombstone_and_null_tags() {
        let body = FEED
            .replace(r#""tags": ["x"]"#, r#""tags": null"#)
            .replace(r#""deleted": false"#, r#""deleted": true"#);
        let item = parse(&body).expect("valid feed").remove(0);
        assert!(item.deleted);
        assert!(item.entry.tags.is_empty());
    }

    #[test]
    fn missing_deleted_means_false() {
        let body = FEED.replace(r#""deleted": false,"#, "");
        assert!(!parse(&body).expect("valid feed")[0].deleted);
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(parse("<html>").is_err());
        assert!(parse("{}").is_err());
    }
}
