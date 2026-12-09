# New entry autocomplete Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** При вводе в «Create new entry...» показывать прошлые записи; выбор сразу запускает запись с тем же описанием, проектом и тегами.

**Architecture:** Чистая функция подбора подсказок по `profile.time_entries`; список рисуется в `iced_aw::DropDown` под строкой ввода внутри `RunningEntry`; ↑/↓/Esc приходят через подписку `main.rs` в новый `RunningEntry::handle_key`. Создание записи учится передавать теги.

**Tech Stack:** Rust 2021, iced 0.13, iced_aw 0.12 (`drop_down` уже включён), reqwest, Toggl API v9.

**Spec:** `docs/superpowers/specs/2026-12-09-new-entry-autocomplete-design.md`

## Global Constraints

- Лимит подсказок: 7. Фильтр: подстрока описания без учёта регистра через Unicode `to_lowercase` (кириллица обязана работать). Пустой (после `trim`) запрос — ноль подсказок. Записи без описания не предлагаются.
- Дедуп по ключу `(description, project_id, tags)`, порядок — как в `time_entries` (свежие первыми), выживает первая встреченная.
- Enter без подсветки — прежнее поведение `Create` (свободный текст).
- Новых запросов к API для подсказок нет.
- Код проходит `cargo clippy --all --tests` (в `main.rs` deny `clippy::all, pedantic, nursery`) и `cargo +nightly fmt` (`.rustfmt.toml` с unstable-опциями, max_width 80).
- Тесты, которым нужен `TEST_EMAIL`/`TEST_PASSWORD` (`test_crud_cycle`), локально не запускаются; новые тесты — чистые, без сети.

## Review Focus

- Запрос только из пробелов → подсказок нет, Enter создаёт запись как раньше (тест `empty_or_blank_query_gives_nothing` в Task 2).
- Подсветка указывает за конец списка после того, как ввод сузил подсказки → Enter не паникует и не запускает чужую запись: индекс сбрасывается в `None` на каждом `EditDraft` (тест `edit_draft_resets_highlight` в Task 3).
- Одинаковое описание с разными проектами → две отдельные подсказки (тест `same_description_different_project_kept` в Task 2).
- Запущена запись (есть `running_entry`) → строки ввода нет, ↑/↓ ничего не делают и не паникуют (`handle_key` возвращает `None`, если `profile.running_entry.is_some()`; покрыто в Task 3 тестом `keys_ignored_while_running`).
- Регистр кириллицы: «Обед» находится по «обе» и по «ОБЕ» (тест `cyrillic_case_insensitive` в Task 2).

---

### Task 1: Теги при создании записи

**Files:**
- Modify: `src/time_entry.rs` (`create_running`, `duplicate`, `CreateTimeEntry`, тест `test_crud_cycle`)
- Modify: `src/widgets/running_entry.rs` (вызов `create_running` в `Create`)

**Interfaces:**
- Produces: `TimeEntry::create_running(description: Option<String>, workspace_id: WorkspaceId, project_id: Option<ProjectId>, tags: Vec<String>, client: &Client) -> NetResult<Self>`; `duplicate(self, client)` передаёт `self.tags`.

- [ ] **Step 1: Write the failing test** в `mod test` файла `src/time_entry.rs`:

```rust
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
```

(Если у `WorkspaceId` нет `Default` вне `cfg(test)` — взять конструктор, которым пользуются тесты в `state.rs`.)

- [ ] **Step 2:** `cargo test create_request_carries_tags` → FAIL (нет поля `tags`).
- [ ] **Step 3:** Добавить `tags: Vec<String>` в `CreateTimeEntry` и параметр `tags` в `create_running` (после `project_id`); `duplicate` передаёт `self.tags`; `Create` в `running_entry.rs` передаёт `vec![]`; `test_crud_cycle` — `vec![]`.
- [ ] **Step 4:** `cargo test create_request_carries_tags` → PASS; `cargo clippy --all --tests` без ошибок.
- [ ] **Step 5: Commit** `fix: send tags when creating entries (Copy keeps tags)`.

### Task 2: Подбор подсказок

**Files:**
- Modify: `src/widgets/running_entry.rs` (новая функция + `#[cfg(test)] mod test`)

**Interfaces:**
- Produces: `pub fn suggestions<'a>(entries: &'a [TimeEntry], query: &str, limit: usize) -> Vec<&'a TimeEntry>` и `pub const SUGGESTION_LIMIT: usize = 7;`

- [ ] **Step 1: Write the failing tests** (хелпер `fn e(id: u64, desc: Option<&str>, project: Option<u64>, tags: &[&str]) -> TimeEntry` на `TimeEntry { ..Default::default() }` — `Default` есть под `cfg(test)`; `ProjectId` собрать так же, как тесты в `state.rs`):

```rust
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
    assert!(suggestions(&es, "", 7).is_empty());
    assert!(suggestions(&es, "   ", 7).is_empty());
}
#[test]
fn dedup_keeps_newest_first() {
    let es = [
        e(3, Some("a"), Some(1), &["t"]),
        e(2, Some("a"), Some(1), &["t"]),
        e(1, Some("ab"), None, &[]),
    ];
    let ids: Vec<u64> = suggestions(&es, "a", 7).iter().map(|x| x.id).collect();
    assert_eq!(ids, [3, 1]);
}
#[test]
fn same_description_different_project_kept() {
    let es = [e(2, Some("a"), Some(1), &[]), e(1, Some("a"), Some(2), &[])];
    assert_eq!(suggestions(&es, "a", 7).len(), 2);
}
#[test]
fn skips_entries_without_description_and_respects_limit() {
    let mut es: Vec<TimeEntry> =
        (0..10).map(|i| e(i, Some(&format!("x{i}")), None, &[])).collect();
    es.push(e(99, None, None, &[]));
    assert_eq!(suggestions(&es, "x", 7).len(), 7);
}
```

- [ ] **Step 2:** `cargo test suggestions` (имена тестов содержат модуль) → FAIL (нет функции).
- [ ] **Step 3:** Реализовать `suggestions`: `query.trim().to_lowercase()`, пустой → `vec![]`; итерация по `entries`, фильтр `description.to_lowercase().contains(&q)`, дедуп через `HashSet<(&str, Option<ProjectId>, &[String])>` (или `Vec` + `contains`, если `ProjectId` не `Hash` — не добавлять derive ради этого, достаточно `Vec`), `take(limit)`.
- [ ] **Step 4:** `cargo test` по этим тестам → PASS; clippy чисто.
- [ ] **Step 5: Commit** `feat: suggestion matcher for new entry input`.

### Task 3: Выпадашка, клавиатура, запуск подсказки

**Files:**
- Modify: `src/widgets/running_entry.rs` (состояние, сообщения, `new_entry_input`, `handle_key`)
- Modify: `src/main.rs` (подписка: ArrowUp/ArrowDown; Esc со статусом Captured; маршрут `Message::KeyPressed` в `Screen::Loaded` к `running_entry_widget.handle_key`)

**Interfaces:**
- Consumes: `suggestions`, `SUGGESTION_LIMIT` (Task 2); `TimeEntry::duplicate` с тегами (Task 1).
- Produces: в `RunningEntry` поля `highlighted: Option<usize>`, `dismissed: bool`; сообщения `RunningEntryMessage::StartSuggestion(Box<TimeEntry>)`, `Dismiss`; `impl CustomWidget::handle_key` для `RunningEntry`. Сигнатура `handle_key` трейта (`&mut self, key, modifiers`) не даёт `&State`, поэтому число видимых подсказок хранить в поле `visible_count: usize`, пересчитываемом в `update` на `EditDraft` (через `suggestions(&profile.time_entries, &text, SUGGESTION_LIMIT).len()`).

Поведение:
- `EditDraft(text)`: сохранить текст, `highlighted = None`, `dismissed = false`, пересчитать `visible_count`.
- `handle_key`: если `visible_count == 0` или `dismissed` → `None`. ArrowDown: `None→0`, иначе `(i+1) % n`; ArrowUp: `None→n-1`, иначе `(i+n-1) % n`. Escape: `dismissed = true`, `highlighted = None`. Возвращает `Some(Command::none())` при обработке. Если запись уже запущена, список не показывается — `visible_count` обнуляется в `SubmitOk`, а `view` выпадашку не рисует при `running_entry.is_some()`.
- `Create`: если `highlighted == Some(i)` и `i < ` текущего списка из `suggestions(...)` → вести себя как `StartSuggestion(entry)`; иначе прежний код.
- `StartSuggestion(entry)`: `entry.duplicate(&client)` → `SubmitOk` / `Error`. `SubmitOk` дополнительно сбрасывает `highlighted`, `visible_count = 0`.
- `Dismiss` (из `DropDown::on_dismiss`): `dismissed = true`.
- `view`: `DropDown::new(input_row, overlay, expanded)` с `expanded = !dismissed && !list.is_empty()`; `overlay` — `column` кнопок (`button::text`, подсвеченная — `button::secondary` или фон `0x2a2a2a`), в каждой `column![text(description), row![project_badge, text(tags.join(", "))]]`, `on_press(StartSuggestion)`. Выравнивание `drop_down::Alignment::Bottom`, ширина `Fill`, `max_height` ~ 7 строк. Учесть FIXME из `tag_editor.rs` про позиционирование: если оверлей уезжает — ограничить `max_width` шириной окна/строки и зафиксировать это комментарием `shortcut:`.
- `main.rs`: в `on_key_press` добавить `NamedKey::ArrowUp | NamedKey::ArrowDown` (без модификаторов) → `KeyPressed`; добавить `iced::event::listen_with(|ev, status, _| …)`, отдающий `KeyPressed(Escape, m)` только при `status == event::Status::Captured` (неперехваченный Esc уже идёт через `on_key_press` — без дублей); в `Screen::Loaded` ветка `Message::KeyPressed(key, m)` → `temp_state.running_entry_widget.handle_key(key, m).map_or_else(Command::none, |t| t.map(Message::RunningEntryProxy))`.

- [ ] **Step 1: Write the failing tests** в `mod test` `running_entry.rs` (на голом `RunningEntry`, без `State` — выставлять `visible_count` руками):

```rust
use iced::keyboard::key::Named;
use iced::keyboard::Modifiers;

#[test]
fn arrows_cycle_highlight() {
    let mut w = RunningEntry { visible_count: 3, ..Default::default() };
    w.handle_key(Named::ArrowDown, Modifiers::empty());
    assert_eq!(w.highlighted, Some(0));
    w.handle_key(Named::ArrowUp, Modifiers::empty());
    assert_eq!(w.highlighted, Some(2));
}
#[test]
fn escape_dismisses() {
    let mut w = RunningEntry { visible_count: 3, highlighted: Some(1), ..Default::default() };
    w.handle_key(Named::Escape, Modifiers::empty());
    assert!(w.dismissed);
    assert_eq!(w.highlighted, None);
}
#[test]
fn keys_ignored_while_running() {
    let mut w = RunningEntry::default(); // visible_count == 0
    assert!(w.handle_key(Named::ArrowDown, Modifiers::empty()).is_none());
}
```

и `edit_draft_resets_highlight`: вынести сброс в `fn on_draft_changed(&mut self, text: String, entries: &[TimeEntry])`, тест вызывает его с `highlighted: Some(5)` и проверяет `highlighted == None`, `dismissed == false`, `visible_count` = число совпадений.

- [ ] **Step 2:** `cargo test running_entry` → FAIL.
- [ ] **Step 3:** Реализовать поведение выше в `running_entry.rs`.
- [ ] **Step 4:** `cargo test running_entry` → PASS.
- [ ] **Step 5:** Изменения `main.rs` (подписка + маршрут); `cargo clippy --all --tests` и `cargo +nightly fmt --check` чисто; `cargo build --release` проходит.
- [ ] **Step 6: Commit** `feat: autocomplete new entry from history`.

### Task 4: Проверка вживую на nb

**Files:** нет (сборка и запуск).

- [ ] **Step 1:** Запушить ветку в `popstas/toggl-client`. Собрать на nb: `ssh nb.popstas.pro`, `git clone`/`git pull` в `%USERPROFILE%\projects\toggl-client`, `cargo build --release` (PowerShell-скриптом через scp). Если сборка падает на vendored openssl (нет perl) — взять Windows-артефакт из CI форка (`.github/workflows`, job build) вместо локальной сборки.
- [ ] **Step 2:** Остановить запущенный `toggl-tracker`, скопировать `target\release\toggl-tracker.exe` в `%LOCALAPPDATA%\Programs\toggl-tracker\`, запустить задачей планировщика с `ICED_BACKEND=tiny-skia` (как при установке).
- [ ] **Step 3:** Попросить Стаса проверить: ввод «кириллица» показывает подсказки; ↑/↓ + Enter и клик запускают запись с проектом и тегами; Enter без подсветки создаёт запись из текста; Esc и клик мимо закрывают список; Copy в истории сохраняет теги. Замерить RAM (`WorkingSet64`) после.
