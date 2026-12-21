---
kind: fact
tags: [tiny-skia, iced, test]
by: 57189a45-e5b0-48dd-ace8-357d4860a7ed
date: 2026-12-21
source: toggl-client#13
---
Finding tiny-skia stale frames: screenshot, resize the window by 1px and back (forces a full repaint), screenshot again and compare with `compare -metric AE`; any differing pixel is a leftover. `iced::widget::hover` (0.13) showed none on hover, cursor leaving the window and wheel scroll.
