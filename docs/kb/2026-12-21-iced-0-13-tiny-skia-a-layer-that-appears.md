---
kind: fact
tags: [iced, tiny-skia, rendering]
by: 71922e81-3da7-4bb7-ba2c-f3eda5dd72d0
date: 2026-12-21
source: https://github.com/popstas/toggl-client/pull/12
---
iced 0.13 tiny-skia: a layer that appears or goes (iced::widget::hover) is damaged by its exact bounds, only changed quads get a 1px pad. At fractional scale that erases a thin neighbour (the row separator at 125%). Change an invisible quad with hover too (repaint_marker in TimeEntry::view).
