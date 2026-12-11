# Remote Changes Sync Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Changes made in another Toggl client show up here by themselves, without any extra request to Toggl.

**Architecture:** The user's own webhook receiver serves the latest state of recently changed entries as JSON. The client polls that URL every 5 seconds and merges the entries into the active profile. The receiver is not part of this repository; only the response format below is.

**Tech Stack:** Rust, iced 0.13, reqwest, serde. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-11-remote-changes-sync-design.md`

## Global Constraints

- No request to Toggl is made because of syncing.
- `sync_url` is optional, per profile, in `toggl.json`; no GUI field. Unset means no polling at all.
- This repository is public: no real host names, tokens or workspace ids in code, docs, tests or commits.
- The request to `sync_url` must not carry the Toggl `Authorization` header, so `utils::Client` is not usable for it. Timeout 3 seconds, poll interval 5 seconds.
- `sync_url` contains a token: never log it or show it. `reqwest::Error` prints the URL unless `.without_url()` is called.
- Applying a feed must not change `App::screen` or `TemporaryState`.
- Lints are strict (`clippy::pedantic`, `nursery`, no `unwrap`-style shortcuts outside tests): `cargo clippy --all --tests` and `cargo fmt --check` stay clean.
- Run tests without network: `cargo test -- --exact --skip screens::login::test::test_load --skip state::test::test_crud --skip time_entry::test::test_crud_cycle`.

Response format:

```json
{"entries": [
  {"id": 1, "workspace_id": 10, "user_id": 5, "project_id": null, "description": "a",
   "tags": ["x"], "start": "2026-01-01T10:00:00Z", "stop": null, "duration": -1767261600,
   "at": "2026-01-01T10:00:01.5Z", "deleted": false}
]}
```

`deleted` may be missing (false). `tags` may be null. Unknown fields are ignored. At most one entry has a null `stop`.

## Review Focus

- The user stops or edits an entry here and a feed older than that edit arrives: the edit stays (Task 1, `feed_does_not_revert_a_newer_local_edit`).
- A full load that started before a remote change finishes after the feed was applied: the change comes back on the next poll (Task 2, step 3: the remembered response is dropped).
- An entry started here reaches the client through the feed before the create response: no forced Reload that would wipe typed text (Task 1, `creating_an_entry_the_feed_already_brought_is_fine`).
- The laptop is away from the network for hours: no error on screen, no log line every 5 seconds (Task 2, step 4).
- The URL answers with an HTML login page or 403: state is untouched (Task 1, `garbage_is_an_error`; `error_for_status` in `fetch`).

---

### Task 1: Feed parsing and merging

**Files:**
- Create: `src/sync.rs`
- Modify: `src/main.rs` (only `mod sync;`), `src/time_entry.rs` (struct `TimeEntry`), `src/state.rs` (struct `Profile`, `Profile::apply_change`, new `Profile::apply_feed`)
- Test: `mod test` in `src/sync.rs`, `mod test_updates` in `src/state.rs`

**Interfaces:**
- Produces:
  - `TimeEntry::at: Option<DateTime<Local>>`, `#[serde(default, skip_serializing)]`
  - `Profile::sync_url: Option<String>`, `#[serde(default)]`, `pub`
  - `sync::FeedEntry { pub entry: TimeEntry, pub deleted: bool }` (`entry` is `#[serde(flatten)]`, `deleted` is `#[serde(default)]`), derives `Clone, Debug, Deserialize`
  - `sync::parse(body: &str) -> serde_json::Result<Vec<FeedEntry>>`
  - `Profile::apply_feed(&mut self, feed: Vec<FeedEntry>)`

- [ ] **Step 1: Write the failing tests for parsing in `src/sync.rs`**

  - `parses_a_feed`: the JSON above gives one entry with `id == 1`, `tags == ["x"]`, `stop == None`, `at.is_some()`, `deleted == false`.
  - `tombstone_and_null_tags`: `"deleted": true, "tags": null` gives `deleted == true` and empty `tags`.
  - `garbage_is_an_error`: `parse("<html>")` and `parse("{}")` are `Err`.

- [ ] **Step 2: Write the failing tests for merging in `src/state.rs`, `mod test_updates`**

  Reuse the `entry(now, start, duration, id)` helper. Build the feed with a helper `feed(entry, at_minute, deleted) -> FeedEntry` that sets `entry.at`. Profiles use `default_workspace: Some(WorkspaceId::default())`.

  - `feed_starts_an_entry`: nothing running, feed has running 2 → `running_entry` id is 2, history unchanged.
  - `feed_switches_the_timer`: 1 is running; feed has 1 stopped and 2 running → running is 2, history contains 1 exactly once. Same result with the feed order reversed.
  - `feed_replaces_running_even_if_its_stop_was_lost`: 1 is running; feed has only running 2 → running is 2, 1 is not in history.
  - `feed_stops_and_edits`: 1 is running; feed has 1 stopped with another description → `running_entry == None`, history has 1 with the new description, sorted by `start` descending.
  - `feed_deletes`: tombstones for the running entry and for one in history remove both, although their `at` equals the local one.
  - `feed_does_not_revert_a_newer_local_edit`: local 1 has `at` 10, feed has 1 with `at` 5 and another description → unchanged; the same with equal `at`.
  - `feed_ignores_other_workspaces`: an entry with `WorkspaceId::new(1)` changes nothing.
  - `feed_does_not_insert_entries_older_than_loaded_history`: `earliest_entry_time` is 60 minutes ago, feed has an unknown finished entry started 100 minutes ago → not inserted; a known id with that start is updated.
  - `creating_an_entry_the_feed_already_brought_is_fine`: running is 2; `apply_change(Create, running 2)` is `Ok` and running stays 2.
  - `old_state_file_has_no_sync_url`: serialize `Profile::default()` to a `serde_json::Value`, remove `sync_url`, deserialize → `sync_url == None`.

  In `src/time_entry.rs`, `at_is_never_sent`: `serde_json::to_value` of an entry with `at: Some(..)` has no `at` key.

- [ ] **Step 3: Run the tests, expect a compile failure**

  Run: `cargo test sync:: ; cargo test test_updates`

- [ ] **Step 4: Implement**

  `parse` deserializes a private `struct Feed { entries: Vec<FeedEntry> }`.

  `apply_feed`, for every feed entry of `default_workspace`:
  1. `deleted` → remove the id from `running_entry` and `time_entries`, next.
  2. The local copy (running or history) has `at >= feed at`, both known → next.
  3. Not known locally, finished, and `start < earliest_entry_time` → next.
  4. Remove the id from both places. `stop` is null → it becomes `running_entry`; otherwise push it to `time_entries`.

  `sort_entries()` once at the end.

  `apply_change`, `Create` branch: the conflict is only with a running entry of a *different* id.

- [ ] **Step 5: Run all offline tests, clippy and fmt**

  Expected: all pass, no warnings. An unused `apply_feed`/`parse` warning is acceptable only until Task 2; do not add `allow`.

- [ ] **Step 6: Commit**

  `git commit -m "feat: merge recently changed entries into the profile"`

### Task 2: Polling

**Files:**
- Modify: `src/sync.rs` (add `fetch`), `src/main.rs` (`App`, `Message`, `App::update`, `App::subscription`), `README.md`, `CHANGELOG.md`

**Interfaces:**
- Consumes: everything from Task 1.
- Produces:
  - `sync::fetch(url: String) -> Result<String, String>` (async): the body, or an error text without the URL
  - `Message::SyncTick`, `Message::SyncFetched { profile: String, result: Result<String, String> }`
  - `App::last_feed: Option<String>`, `App::sync_failed: bool`

- [ ] **Step 1: Write the failing tests in `src/main.rs`, new `#[cfg(test)] mod test`**

  Build `App::default()` with a `State` whose active profile has `default_workspace` set. Call `update` and drop the returned `Command`. `tray::Tray` already has a non-Windows stub.

  - `feed_is_applied_without_leaving_the_screen`: `screen` is `Screen::Legal(LegalInfo::new())`; `SyncFetched` with a running entry → `running_entry` is set and `screen` still matches `Screen::Legal(_)`.
  - `feed_of_another_profile_is_ignored`: `profile: "other"` → state unchanged, `last_feed == None`.
  - `failed_poll_keeps_state_and_error_line`: `Err("x")` → `error` is empty, `sync_failed == true`; a following `Ok` sets it to `false`.
  - `full_load_forgets_the_feed`: `last_feed` is `Some`; after `Message::DataFetched(me)` it is `None`.

- [ ] **Step 2: Run them, expect a compile failure**

  Run: `cargo test --bin toggl-tracker test::feed_is_applied`

- [ ] **Step 3: Implement `fetch` and the messages**

  - `fetch`: one `LazyLock<reqwest::Client>` with a 3 second timeout and no default headers; `error_for_status()`; errors go through `.without_url().to_string()`.
  - Subscription: add `iced::time::every(5 s)` → `SyncTick` only when the active profile has a non-empty `sync_url` and the screen is `Screen::Loaded`. The method currently ignores its argument `_self`.
  - `SyncTick` → `fetch`, carrying the name of the active profile. `SyncFetched` is handled in the first `match` of `update`, next to `OptimisticUpdate`, so that it works on any screen.
  - `SyncFetched` with `Ok(body)`: other profile → ignore. Same as `last_feed` → nothing. Otherwise parse, remember the body, `apply_feed`, then `update_icon()` and `save_state()` in one batch. A parse error counts as a failed poll.
  - Set `last_feed = None` in `DataFetched`, `Loaded(Ok(_))` and `SelectProfile`.

- [ ] **Step 4: Log only transitions**

  First failure: `log::warn!("Sync failed: {e}")`, `sync_failed = true`. First success after it: `log::info!("Sync restored")`. Never set `self.error`.

- [ ] **Step 5: Document**

  - `README.md`, section `### Sync with other clients`: what it does; that `sync_url` goes into the profile in `toggl.json`, edited while the app is closed; the response format from this plan; that the URL should be protected, for example with a token.
  - `CHANGELOG.md`, 0.3.5: `* feature: changes made in other Toggl clients show up by themselves if `sync_url` is set (see README)`

- [ ] **Step 6: Run all offline tests, clippy and fmt; commit**

  `git commit -m "feat: poll sync_url for changes made in other clients"`

- [ ] **Step 7: Check live on Linux without a Toggl account change**

  Serve a hand-written feed with `python3 -m http.server` from a temporary directory and point `sync_url` of a throwaway state file at it (a separate `XDG_DATA_HOME`). Check that a running entry appears and disappears when the file is edited, and that stopping the server adds no new error to the window (the line about the fake Toggl token is expected). The state file needs `default_workspace` and a matching `workspace_id` in the feed.
