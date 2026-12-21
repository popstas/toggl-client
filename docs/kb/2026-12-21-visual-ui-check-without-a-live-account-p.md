---
kind: fact
tags: [test, xvfb, gui]
by: 57189a45-e5b0-48dd-ace8-357d4860a7ed
date: 2026-12-21
source: toggl-client#13
---
Visual UI check without a live account (pc-virt): run target/release/toggl-tracker under Xvfb with XDG_DATA_HOME=<tmp> holding a fake toggl-tracker/toggl.json and https_proxy=http://127.0.0.1:9 (cached entries are shown, requests fail). Needs libxkbcommon-x11-0 and libxcb-xkb1: not installed, `apt-get download` + `dpkg-deb -x` + LD_LIBRARY_PATH (plus a libxkbcommon-x11.so symlink). No xdotool: move the pointer with python-xlib XTEST.
