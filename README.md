# Toggl Track client

[![Licence](https://img.shields.io/github/license/Ileriayo/markdown-badges)](./LICENSE)
[![Build](https://github.com/sterliakov/toggl/actions/workflows/ci.yaml/badge.svg?event=push)](https://github.com/sterliakov/toggl/actions/workflows/ci.yaml?query=event%3Apush)
[![Renovate enabled](https://img.shields.io/badge/renovate-enabled-brightgreen.svg)](https://renovatebot.com/)
[![GitHub Release](https://img.shields.io/github/v/release/sterliakov/toggl)](https://github.com/sterliakov/toggl/releases/latest)
[![Crates.io Version](https://img.shields.io/crates/v/toggl-tracker)](https://crates.io/crates/toggl-tracker)
[![NPM Version](https://img.shields.io/npm/v/%40sterliakov%2Ftoggl-tracker)](https://www.npmjs.com/package/@sterliakov/toggl-tracker)

<img src="./assets/icon.png" alt="logo" width="300" height="300" />

## Disclaimer

This project is built solely by me with no affiliation with Toggl OÜ whatsoever.

It was developed as a response to company's decision to discontinue the native
tracker app for Linux and is mostly driven by my allergy to browser extensions.

I started by patching the [old c++ app](https://github.com/sterliakov/toggldesktop)
(link to my fork that should work somehow) to work with the new API,
but 100 KLOC is beyond my ability to comprehend in a few hours.

## Features

Well, this is a time tracker. It supports creating, reading, updating and
deleting time entries.

Here's what it can do:

* Login: only with email and password.
* Running entry: start; load; modify description, time and project; stop.
* Previous entries: load; update description, time and project; delete.
* Workspace: select active
* Project: select default (not mandatory)

This app is built with [iced](https://github.com/iced-rs/iced) framework.

### Sync with other clients

By default the app reads Toggl at start, on Reload and when the workspace
changes. If you also use other Toggl clients, it can show their changes
(started, stopped, edited or deleted entries) by itself, without a single
extra request to Toggl, which has a low hourly limit shared by all your tools.

For that you need a small service of your own that receives
Toggl webhooks and
serves the latest state of the recently changed entries. Set its address as
`sync_url` in your profile in `toggl.json` (in the app's data directory),
while the app is closed:

```json
"sync_url": "https://example.com/toggl/feed.php?token=..."
```

Without `sync_url` nothing is polled. With it, the app asks the address every
5 seconds (without your Toggl credentials) and merges the answer. The address
usually holds a secret, so it is never logged or shown. Protect it, for
example with a token. The answer is JSON like this:

```json
{"entries": [
  {"id": 1, "workspace_id": 10, "user_id": 5, "project_id": null,
   "description": "a", "tags": ["x"], "start": "2026-01-01T10:00:00Z",
   "stop": null, "duration": -1767261600,
   "at": "2026-01-01T10:00:01.5Z", "deleted": false}
]}
```

Entries have the fields of the Toggl API. `deleted: true` means the entry is
gone, it may be missing otherwise. `at` is the time of the last change: an
entry is not overwritten if the app already has a copy that is not older.
At most one entry has `stop: null`. A few dozen of the most recently changed
entries are enough. Projects, tags and settings are not synced: use Reload.

The answer must stay byte-for-byte the same while nothing changes, so do not
add fields like the time of the response: a changed body is applied and the
state is saved again every 5 seconds. It must also hold only your own
entries: the server filters them by user id, the app does not.

## Installation

### NPM

This app is packaged on `npm` under umbrella package that should resolve
itself for all supported platforms:

```bash
npm i -g @sterliakov/toggl-tracker
```

### Cargo

This app is also published at [crates.io](https://crates.io/crates/toggl-tracker),
so you can build with cargo:

```bash
cargo install toggl-tracker
```

Or get a pre-built binary with amazing [`cargo-binstall`](https://github.com/cargo-bins/cargo-binstall):

```bash
cargo binstall toggl-tracker
```

### Just get a binary

If you are fine with grabbing random binaries from the internet, just go to the
[Releases] page, take the binary for your arch & platform and copy to whatever
location is on your `PATH`. Here's an example:

```bash
wget https://github.com/sterliakov/toggl/releases/latest/download/toggl-tracker-x86_64-unknown-linux-gnu.tar.gz
tar xzf toggl-tracker-x86_64-unknown-linux-gnu.tar.gz
./toggl-tracker
```

### Build from source

```bash
cd "$(mktemp -d)"
git clone https://github.com/sterliakov/toggl
cd toggl
cargo install --path .
```

To build the Windows installer, run `cargo build --release` and then
`iscc installer\toggl-tracker.iss` ([Inno Setup 6](https://jrsoftware.org/isinfo.php))
from the repository root; the result is in `target\installer`.

## TODO

A few more things would be nice to implement:

* Login with SSO
* Ability to minimize to tray

## Reporting issues

Almost any feedback is welcome, with the only exception being UI "design".
I don't care how stylish and lightweight the UI looks. It should work, and
that's it. However, this does not include quality of life improvements: e.g.
"this field is too small to read" or "text overflows here" aren't examples
of unimportant design problems.

Please use GitHub issues to contact me about any problems you may have with
this app.

Make sure to include your OS and relevant system details in your report.

I'm ready to accept pull requests. Make sure to explain what the PR is doing
and why it is necessary, link to relevant issues if any. Try to include tests
that prevent a similar regression in future.

## Windows users note

If you're experiencing a bug on Windows that does not reproduce on other
platforms, you're left on your own, sorry. I don't have a Windows machine
by hand and don't want to acquire one. However, if you can fix the problem
yourself, a PR is welcome!

## Developers

Our pre-commit config assumes that the your system is configured to use
`nightly` as default Rust. It is is not,

```bash
$ rustup default nightly
```
