use crate::form::{
    browsed_value, filter_field, matching_apps, Browse, Field, Form, FormKind, Motion,
};
use crate::theme::{self, alpha, c};
use gpui::prelude::*;
use gpui::{
    canvas, div, fill, point, px, size, svg, AnyElement, Bounds, BoxShadow, ClipboardItem,
    ContentMask, Context, CursorStyle, Decorations, Div, ElementInputHandler, EntityInputHandler,
    FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathBuilder, PathPromptOptions, Pixels, Point, ResizeEdge, ScrollDelta, ScrollEvent,
    ScrollHandle, ShapedLine, SharedString, Stateful, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, WindowControlArea,
};
use quickdev::adapters::emulator_installed;
use quickdev::apps::discover_apps;
use quickdev::config::SUPPORTED_EMULATORS;
use quickdev::graph::{self, Graph, ItemRef, NodeKind, NODE_H, NODE_W};
use quickdev::models::{AppEntry, TerminalEntry};
use quickdev::parse::parse_shell_args;
use quickdev::workspace::{self, ProjectView, Snapshot};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;

const PICKER_FIELD: usize = usize::MAX;
const MIN_ZOOM: f32 = 0.6;
const MAX_ZOOM: f32 = 1.4;

struct TextLayout {
    line: ShapedLine,
    bounds: Bounds<Pixels>,
    scroll: Pixels,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Canvas,
    Items,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Info,
    Ok,
    Warn,
    Err,
}

struct Line {
    level: Level,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Deregister,
    DeregisterDelete,
}

enum Pending {
    Prune(Vec<String>),
    RemoveSelected(Vec<String>),
}

/// Running apps offered by Capture, with the ones ticked for adding.
struct Capture {
    apps: Vec<AppEntry>,
    picked: HashSet<usize>,
}

pub struct QuickDevApp {
    global_path: PathBuf,
    snapshot: Snapshot,
    selected: Option<String>,
    tab: Tab,
    checked: HashSet<ItemRef>,
    graph: Graph,
    pan: Point<Pixels>,
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    form: Option<Form>,
    confirm: Option<Confirm>,
    pending: Option<Pending>,
    emulator_menu: Option<Vec<bool>>,
    capture: Option<Capture>,
    log: Vec<Line>,
    busy: bool,
    log_filter: Option<Level>,
    zoom: f32,
    layouts: HashMap<usize, TextLayout>,
    selecting: Option<usize>,
    installed: Option<Vec<AppEntry>>,
    project_scroll: ScrollHandle,
    font: Option<SharedString>,
    mono: Option<SharedString>,
    focus: FocusHandle,
}

impl QuickDevApp {
    pub fn new(
        global_path: PathBuf,
        font: Option<String>,
        mono: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut app = Self {
            global_path,
            snapshot: Snapshot {
                emulator: None,
                projects: vec![],
            },
            selected: None,
            tab: Tab::Canvas,
            checked: HashSet::new(),
            graph: Graph::default(),
            pan: point(px(0.), px(0.)),
            drag: None,
            form: None,
            confirm: None,
            pending: None,
            emulator_menu: None,
            capture: None,
            log: vec![],
            busy: false,
            log_filter: None,
            zoom: 1.0,
            layouts: HashMap::new(),
            selecting: None,
            installed: None,
            project_scroll: ScrollHandle::new(),
            font: font.map(SharedString::from),
            mono: mono.map(SharedString::from),
            focus,
        };
        app.reload();
        if app.snapshot.projects.is_empty() {
            app.say(
                Level::Info,
                "No projects registered yet. Use “Add project” to register a directory.",
            );
        }
        app
    }

    fn say(&mut self, level: Level, text: impl Into<String>) {
        self.log.push(Line {
            level,
            text: text.into(),
        });
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn fail(&mut self, e: String) {
        self.say(Level::Err, e);
    }

    fn reload(&mut self) -> bool {
        let mut loaded = true;
        match workspace::load_snapshot(&self.global_path) {
            Ok(snapshot) => self.snapshot = snapshot,
            Err(e) => {
                loaded = false;
                self.snapshot = Snapshot {
                    emulator: None,
                    projects: vec![],
                };
                self.fail(e);
            }
        }
        let keep = self
            .selected
            .as_ref()
            .filter(|n| self.snapshot.projects.iter().any(|p| &p.status.name == *n))
            .cloned();
        self.selected = keep.or_else(|| {
            self.snapshot
                .projects
                .first()
                .map(|p| p.status.name.clone())
        });
        self.rebuild_graph();
        loaded
    }

    fn refresh(&mut self) -> bool {
        self.checked.clear();
        self.confirm = None;
        self.reload()
    }

    fn refresh_projects(&mut self) {
        if self.refresh() {
            self.say(Level::Ok, "Project list refreshed");
        }
    }

    fn reload_selected(&mut self) {
        if !self.refresh() {
            return;
        }
        let Some(view) = self.current().cloned() else {
            return;
        };
        match view.load_error {
            Some(e) => self.fail(e),
            None => self.say(Level::Ok, format!("Reloaded {}", view.status.name)),
        }
    }

    fn rebuild_graph(&mut self) {
        self.graph = self
            .current()
            .and_then(|p| p.config.as_ref())
            .map(graph::build)
            .unwrap_or_default();
        let item_count = self.graph.nodes.iter().filter(|n| n.item.is_some()).count();
        self.checked
            .retain(|r| self.graph.nodes.iter().any(|n| n.item == Some(*r)) && item_count > 0);
    }

    fn current(&self) -> Option<&ProjectView> {
        let name = self.selected.as_ref()?;
        self.snapshot
            .projects
            .iter()
            .find(|p| &p.status.name == name)
    }

    fn select(&mut self, name: String) {
        self.selected = Some(name);
        self.checked.clear();
        self.confirm = None;
        self.pan = point(px(0.), px(0.));
        self.zoom = 1.0;
        self.rebuild_graph();
    }

    fn step_project(&mut self, back: bool) {
        let projects = &self.snapshot.projects;
        let at = projects
            .iter()
            .position(|p| Some(&p.status.name) == self.selected.as_ref())
            .unwrap_or(0);
        let next = if back {
            at.saturating_sub(1)
        } else {
            (at + 1).min(projects.len().saturating_sub(1))
        };
        let Some(name) = projects.get(next).map(|p| p.status.name.clone()) else {
            return;
        };
        if next != at {
            self.select(name);
            self.project_scroll.scroll_to_item(next);
        }
    }

    fn zoom_to(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    fn step_zoom(&mut self, step: f32) {
        self.zoom_to(((self.zoom + step) * 10.0).round() / 10.0);
    }

    fn toggle(&mut self, item: ItemRef) {
        if !self.checked.remove(&item) {
            self.checked.insert(item);
        }
    }

    fn toggle_node(&mut self, index: usize) {
        let targets = self.graph.items_under(index);
        if targets.is_empty() {
            return;
        }
        if targets.iter().all(|t| self.checked.contains(t)) {
            for t in &targets {
                self.checked.remove(t);
            }
        } else {
            self.checked.extend(targets);
        }
    }

    fn run_launch(&mut self, picked_only: bool, dry_run: bool, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else {
            return;
        };
        if workspace::config_changed(&view) {
            self.refresh();
            self.say(
                Level::Warn,
                format!(
                    "{}: .quickdev.toml changed on disk and was reloaded. Nothing was launched; check it and try again.",
                    view.status.name
                ),
            );
            cx.notify();
            return;
        }
        let picked: Option<Vec<ItemRef>> =
            picked_only.then(|| self.checked.iter().copied().collect());
        let path = self.global_path.clone();
        let label = if dry_run { "Dry run" } else { "Launch" };
        self.say(Level::Info, format!("{label}: {}…", view.status.name));
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { workspace::launch(&path, &view, picked.as_deref(), dry_run) })
                .await;
            this.update(cx, |app, cx| {
                app.busy = false;
                match result {
                    Ok(workspace::Launched { results, warning }) => {
                        let ok = results.iter().filter(|r| r.success).count();
                        app.say(
                            if ok == results.len() {
                                Level::Ok
                            } else {
                                Level::Warn
                            },
                            format!("{label}: {ok}/{} items", results.len()),
                        );
                        for r in &results {
                            let detail = r.detail.clone().unwrap_or_default();
                            match &r.error {
                                None => {
                                    app.say(Level::Ok, format!("  done    {} {detail}", r.label))
                                }
                                Some(e) => {
                                    app.say(Level::Err, format!("  failed  {}: {e}", r.label))
                                }
                            }
                        }
                        if let Some(warning) = warning {
                            app.say(Level::Warn, warning);
                        }
                        if !dry_run {
                            app.reload();
                        }
                    }
                    Err(e) => app.fail(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn run_capture(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else {
            return;
        };
        self.say(Level::Info, "Capture: looking for running apps…");
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let path = view.config_path();
            let result = cx
                .background_executor()
                .spawn(async move { workspace::capture_candidates(&path) })
                .await;
            this.update(cx, |app, cx| {
                app.busy = false;
                match result {
                    Ok(apps) if apps.is_empty() => app.say(
                        Level::Info,
                        "Nothing new to capture (no running apps, or all already configured).",
                    ),
                    Ok(apps) => {
                        let picked = (0..apps.len()).collect();
                        app.capture = Some(Capture { apps, picked });
                    }
                    Err(e) => app.fail(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn submit_capture(&mut self) {
        let Some(capture) = self.capture.take() else {
            return;
        };
        let Some(view) = self.current().cloned() else {
            return;
        };
        let apps: Vec<AppEntry> = capture
            .apps
            .iter()
            .enumerate()
            .filter(|(i, _)| capture.picked.contains(i))
            .map(|(_, a)| a.clone())
            .collect();
        if apps.is_empty() {
            return;
        }
        match workspace::add_captured(&view.config_path(), apps) {
            Ok(n) => {
                self.say(Level::Ok, format!("Captured {}", count(n, "app")));
                self.reload();
            }
            Err(e) => self.fail(e),
        }
    }

    fn run_validate(&mut self) {
        let Some(view) = self.current().cloned() else {
            return;
        };
        match workspace::validate(&view) {
            None => self.fail(
                view.load_error
                    .unwrap_or_else(|| format!("{} has no .quickdev.toml", view.status.name)),
            ),
            Some(report) => {
                if report.is_ok() && report.warnings.is_empty() {
                    self.say(Level::Ok, format!("{}: config is valid", view.status.name));
                }
                for e in report.errors {
                    self.say(Level::Err, e);
                }
                for w in report.warnings {
                    self.say(Level::Warn, w);
                }
            }
        }
    }

    fn run_doctor(&mut self) {
        let unhealthy: Vec<_> = self
            .snapshot
            .projects
            .iter()
            .filter(|p| !p.status.is_healthy() || p.load_error.is_some())
            .map(|p| {
                format!(
                    "{} ({})",
                    p.status.name,
                    p.status.issue().unwrap_or("config error")
                )
            })
            .collect();
        let fzf = quickdev::fzf::check_fzf();
        self.say(
            if fzf { Level::Ok } else { Level::Warn },
            if fzf {
                "fzf available".to_string()
            } else {
                "fzf not found (only the CLI's interactive pickers need it)".to_string()
            },
        );
        if unhealthy.is_empty() {
            self.say(
                Level::Ok,
                format!(
                    "all {} registered projects healthy",
                    self.snapshot.projects.len()
                ),
            );
        } else {
            for u in unhealthy {
                self.say(Level::Err, u);
            }
        }
    }

    fn ask_prune(&mut self) {
        if !self.reload() {
            return;
        }
        let names: Vec<String> = self
            .snapshot
            .projects
            .iter()
            .filter(|p| !p.status.is_healthy())
            .map(|p| p.status.name.clone())
            .collect();
        if names.is_empty() {
            self.say(Level::Ok, "Nothing to prune");
        } else {
            self.pending = Some(Pending::Prune(names));
        }
    }

    fn ask_remove(&mut self) {
        let Some(config) = self.current().and_then(|v| v.config.as_ref()) else {
            return;
        };
        let names = config
            .terminals
            .iter()
            .enumerate()
            .filter(|(i, _)| self.checked.contains(&ItemRef::Terminal(*i)))
            .map(|(_, t)| t.name.clone())
            .chain(
                config
                    .applications
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.checked.contains(&ItemRef::App(*i)))
                    .map(|(_, a)| a.name.clone()),
            )
            .collect();
        self.pending = Some(Pending::RemoveSelected(names));
    }

    fn confirm_pending(&mut self) {
        match self.pending.take() {
            Some(Pending::Prune(_)) => self.run_prune(),
            Some(Pending::RemoveSelected(_)) => self.remove_checked(),
            None => {}
        }
    }

    fn run_prune(&mut self) {
        match workspace::prune(&self.global_path) {
            Ok(removed) if removed.is_empty() => self.say(Level::Ok, "Nothing to prune"),
            Ok(removed) => {
                self.say(
                    Level::Ok,
                    format!("Pruned {}: {}", removed.len(), removed.join(", ")),
                );
                self.reload();
            }
            Err(e) => self.fail(e),
        }
    }

    fn open_emulator_menu(&mut self) {
        self.emulator_menu = Some(
            SUPPORTED_EMULATORS
                .iter()
                .map(|e| emulator_installed(e))
                .collect(),
        );
    }

    fn set_emulator(&mut self, emulator: Option<&str>) {
        self.emulator_menu = None;
        match workspace::set_emulator(&self.global_path, emulator) {
            Ok(()) => {
                self.say(
                    Level::Ok,
                    format!("emulator = {}", emulator.unwrap_or("auto-detect")),
                );
                self.reload();
            }
            Err(e) => self.fail(e),
        }
    }

    fn remove_checked(&mut self) {
        let Some(view) = self.current().cloned() else {
            return;
        };
        let mut items: Vec<ItemRef> = self.checked.iter().copied().collect();
        // Highest index first within each list, so a removal never shifts a pending one.
        items.sort_by_key(|i| match i {
            ItemRef::Terminal(n) => (0, usize::MAX - n),
            ItemRef::App(n) => (1, usize::MAX - n),
        });
        let Some(config) = view.config.as_ref() else {
            return;
        };
        for item in items {
            let expected = match item {
                ItemRef::Terminal(i) => config.terminals.get(i).map(|t| t.name.as_str()),
                ItemRef::App(i) => config.applications.get(i).map(|a| a.name.as_str()),
            }
            .unwrap_or_default();
            match workspace::remove_item(&view.config_path(), item, expected) {
                Ok(name) => self.say(Level::Ok, format!("Removed {name}")),
                Err(e) => {
                    self.fail(e);
                    break;
                }
            }
        }
        self.checked.clear();
        self.reload();
    }

    fn edit_item(&mut self, item: ItemRef) {
        let Some(config) = self.current().and_then(|v| v.config.clone()) else {
            return;
        };
        self.form = match item {
            ItemRef::Terminal(i) => config.terminals.get(i).map(|t| Form::edit_terminal(i, t)),
            ItemRef::App(i) => config.applications.get(i).map(|a| Form::edit_app(i, a)),
        };
    }

    fn deregister(&mut self, delete: bool) {
        let Some(view) = self.current().cloned() else {
            return;
        };
        match workspace::deregister_project(&self.global_path, &view.root(), delete) {
            Ok(name) => {
                let suffix = if delete {
                    " and deleted its .quickdev.toml"
                } else {
                    ""
                };
                self.say(Level::Ok, format!("Deregistered {name}{suffix}"));
                self.selected = None;
                self.reload();
            }
            Err(e) => self.fail(e),
        }
        self.confirm = None;
    }

    fn submit_form(&mut self) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let result = match form.kind {
            FormKind::Project => {
                let dir = PathBuf::from(form.value(0));
                workspace::init_project(&self.global_path, &dir, form.optional(1).as_deref()).map(
                    |name| {
                        self.selected = Some(name.clone());
                        format!("Registered project {name}")
                    },
                )
            }
            FormKind::Terminal => match self.current().cloned() {
                None => Err("select a project first".to_string()),
                Some(view) => {
                    let entry = TerminalEntry {
                        name: form.value(0).to_string(),
                        path: if form.value(1).is_empty() {
                            ".".into()
                        } else {
                            form.value(1).to_string()
                        },
                        command: form.optional(2),
                        emulator: form.optional(3),
                    };
                    let name = entry.name.clone();
                    match &form.editing {
                        Some((ItemRef::Terminal(i), expected)) => workspace::edit_terminal(
                            &view.config_path(),
                            &view.root(),
                            *i,
                            expected,
                            entry,
                        )
                        .map(|_| format!("Updated terminal {name}")),
                        _ => workspace::add_terminal(&view.config_path(), &view.root(), entry)
                            .map(|_| format!("Added terminal {name}")),
                    }
                }
            },
            FormKind::App => match self.current().cloned() {
                None => Err("select a project first".to_string()),
                Some(view) => parse_shell_args(form.value(2)).and_then(|args| {
                    let entry = AppEntry {
                        name: form.value(0).to_string(),
                        path: form.value(1).to_string(),
                        args: (!args.is_empty()).then_some(args),
                    };
                    let name = entry.name.clone();
                    match &form.editing {
                        Some((ItemRef::App(i), expected)) => {
                            workspace::edit_app(&view.config_path(), *i, expected, entry)
                                .map(|_| format!("Updated application {name}"))
                        }
                        _ => workspace::add_app(&view.config_path(), entry)
                            .map(|_| format!("Added application {name}")),
                    }
                }),
            },
        };
        match result {
            Ok(msg) => {
                self.say(Level::Ok, msg);
                self.reload();
            }
            Err(e) => {
                self.fail(e.clone());
                form.error = Some(e);
                self.form = Some(form);
            }
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let command = (ks.modifiers.control || ks.modifiers.platform) && !ks.modifiers.alt;
        if ks.key == "escape" {
            self.dismiss();
        } else if self.pending.is_some() || self.emulator_menu.is_some() {
            return;
        } else if self.capture.is_some() {
            if ks.key != "enter" {
                return;
            }
            self.submit_capture();
        } else if self.form.is_some() {
            if !self.form_key(ev, command, cx) {
                return;
            }
            window.notify_text_input_changed(&self.focus);
        } else {
            match ks.key.as_str() {
                "up" if !command => self.step_project(true),
                "down" if !command => self.step_project(false),
                "r" if command => self.refresh_projects(),
                "enter" if command => {
                    if !self.busy && self.current().is_some_and(|v| v.config.is_some()) {
                        self.run_launch(false, false, cx);
                    }
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn dismiss(&mut self) {
        if self.emulator_menu.take().is_some() {
            return;
        }
        if let Some(form) = self.form.as_mut() {
            if form.picker.take().is_some() || std::mem::take(&mut form.open) {
                return;
            }
        }
        self.pending = None;
        self.form = None;
        self.confirm = None;
        self.capture = None;
    }

    fn form_key(&mut self, ev: &KeyDownEvent, command: bool, cx: &mut Context<Self>) -> bool {
        let ks = &ev.keystroke;
        let Some(form) = self.form.as_mut() else {
            return false;
        };
        if ks.key == "enter" {
            if let Some(filter) = &form.picker {
                let first = self.installed.as_deref().and_then(|apps| {
                    matching_apps(apps, &filter.value)
                        .first()
                        .map(|a| (*a).clone())
                });
                if let Some(app) = first {
                    form.use_app(&app);
                }
            } else if !std::mem::take(&mut form.open) {
                self.submit_form();
            }
            return true;
        }
        if ks.key == "tab" {
            form.error = None;
            if form.picker.is_none() {
                form.next(ks.modifiers.shift);
            }
            return true;
        }
        if matches!(ks.key.as_str(), "up" | "down") {
            if form.picker.is_none() {
                form.cycle(ks.key == "up");
            }
            return true;
        }
        let Some(field) = form.focused_mut() else {
            return false;
        };
        let extend = ks.modifiers.shift;
        match ks.key.as_str() {
            "backspace" => field.delete(true),
            "delete" => field.delete(false),
            "left" if ks.modifiers.platform => field.move_by(Motion::Home, extend),
            "right" if ks.modifiers.platform => field.move_by(Motion::End, extend),
            "left" => field.move_by(Motion::Left, extend),
            "right" => field.move_by(Motion::Right, extend),
            "home" => field.move_by(Motion::Home, extend),
            "end" => field.move_by(Motion::End, extend),
            "a" if command => field.select_all(),
            "c" | "x" if command => {
                if !field.selected().is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(field.selected().to_string()));
                    if ks.key == "x" {
                        field.delete(true);
                    }
                }
            }
            "v" if command => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    field.replace(None, &text);
                }
            }
            _ => return false,
        }
        form.error = None;
        true
    }

    fn focused_field(&self) -> Option<&Field> {
        self.form.as_ref()?.focused()
    }

    fn edit_field(&mut self) -> Option<&mut Field> {
        let form = self.form.as_mut()?;
        form.error = None;
        form.focused_mut()
    }

    fn focused_layout(&self) -> Option<&TextLayout> {
        let form = self.form.as_ref()?;
        let id = if form.picker.is_some() {
            PICKER_FIELD
        } else {
            form.active
        };
        self.layouts.get(&id)
    }

    fn point_at(&mut self, id: usize, position: Point<Pixels>, extend: bool) {
        let Some(layout) = self.layouts.get(&id) else {
            return;
        };
        let index = layout
            .line
            .closest_index_for_x(position.x - layout.bounds.left() + layout.scroll);
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if id != PICKER_FIELD {
            form.active = id;
            form.open = false;
        }
        if let Some(field) = form.focused_mut() {
            field.place(index, extend);
        }
    }

    fn open_app_picker(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        form.picker = Some(filter_field());
        form.error = None;
        cx.spawn(async move |this, cx| {
            let apps = cx
                .background_executor()
                .spawn(async move { discover_apps() })
                .await;
            this.update(cx, |app, cx| {
                app.installed = Some(apps);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn copy_log(&self, cx: &mut Context<Self>) {
        let text: Vec<&str> = self.log.iter().map(|l| l.text.as_str()).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(text.join("\n")));
    }
}

fn icon(name: &'static str, size: f32, color: u32) -> impl IntoElement {
    svg()
        .path(format!("icons/{name}.svg"))
        .flex_none()
        .size(px(size))
        .text_color(c(color))
}

/// An edge's start and end anchors in graph coordinates, and whether it is highlighted.
type EdgeLine = ((f32, f32), (f32, f32), bool);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Primary,
    Secondary,
    Danger,
}

fn button(
    id: impl Into<SharedString>,
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
    look: Look,
) -> Stateful<Div> {
    let (bg, border, fg, hover) = match look {
        Look::Primary => (theme::OLIVE, theme::OLIVE, theme::PAPER, theme::INK_SOFT),
        Look::Secondary => (theme::PAPER, theme::SAGE_LINE, theme::INK, theme::SAND),
        Look::Danger => (theme::PAPER, theme::ERR, theme::INK, theme::SAND),
    };
    div()
        .id(id.into())
        .h(px(34.))
        .px(px(14.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded(px(8.))
        .border_1()
        .border_color(c(border))
        .bg(c(bg))
        .text_size(px(13.))
        .font_weight(if look == Look::Primary {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(c(fg))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)))
        .when_some(glyph, |d, g| d.child(icon(g, 16., fg)))
        .child(label.into())
}

/// Full-window dim layer for a modal. `occlude` stops clicks and scrolls from
/// reaching the UI underneath, including through the modal's non-input areas.
fn modal_backdrop() -> Div {
    div()
        .absolute()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(theme::INK, 0.55))
        .occlude()
}

fn disabled(b: Stateful<Div>) -> Stateful<Div> {
    b.opacity(0.45).cursor_default()
}

fn disabled_if(b: Stateful<Div>, off: bool) -> Stateful<Div> {
    if off {
        disabled(b)
    } else {
        b
    }
}

fn ring(color: u32, spread: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: c(color).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset: false,
    }]
}

fn lift(a: f32, y: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: alpha(0x0F1A12, a),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

fn text_action(
    id: &'static str,
    glyph: Option<&'static str>,
    label: &'static str,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(5.))
        .text_size(px(12.))
        .text_color(c(theme::INK_SOFT))
        .cursor_pointer()
        .hover(|s| s.bg(c(theme::SAND)))
        .when_some(glyph, |d, g| d.child(icon(g, 13., theme::INK_SOFT)))
        .child(label)
}

fn resize_handles(window: &Window) -> Vec<AnyElement> {
    if !cfg!(target_os = "linux")
        || !matches!(window.window_decorations(), Decorations::Client { .. })
        || window.is_maximized()
        || window.is_fullscreen()
    {
        return vec![];
    }
    const SIDE: f32 = 5.;
    const CORNER: f32 = 10.;
    let handle = |id: &'static str, edge: ResizeEdge, cursor: CursorStyle| {
        div()
            .id(id)
            .absolute()
            .occlude()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    };
    let corner = |id, edge, cursor| handle(id, edge, cursor).size(px(CORNER));
    use CursorStyle::{
        ResizeLeftRight, ResizeUpDown, ResizeUpLeftDownRight, ResizeUpRightDownLeft,
    };
    [
        handle("resize-top", ResizeEdge::Top, ResizeUpDown)
            .top_0()
            .left(px(CORNER))
            .right(px(CORNER))
            .h(px(SIDE)),
        handle("resize-bottom", ResizeEdge::Bottom, ResizeUpDown)
            .bottom_0()
            .left(px(CORNER))
            .right(px(CORNER))
            .h(px(SIDE)),
        handle("resize-left", ResizeEdge::Left, ResizeLeftRight)
            .left_0()
            .top(px(CORNER))
            .bottom(px(CORNER))
            .w(px(SIDE)),
        handle("resize-right", ResizeEdge::Right, ResizeLeftRight)
            .right_0()
            .top(px(CORNER))
            .bottom(px(CORNER))
            .w(px(SIDE)),
        corner("resize-tl", ResizeEdge::TopLeft, ResizeUpLeftDownRight)
            .top_0()
            .left_0(),
        corner("resize-tr", ResizeEdge::TopRight, ResizeUpRightDownLeft)
            .top_0()
            .right_0(),
        corner("resize-bl", ResizeEdge::BottomLeft, ResizeUpRightDownLeft)
            .bottom_0()
            .left_0(),
        corner("resize-br", ResizeEdge::BottomRight, ResizeUpLeftDownRight)
            .bottom_0()
            .right_0(),
    ]
    .into_iter()
    .map(IntoElement::into_any_element)
    .collect()
}

fn menu_panel() -> Div {
    div()
        .flex()
        .flex_col()
        .p(px(4.))
        .gap(px(2.))
        .rounded(px(8.))
        .border_1()
        .border_color(c(theme::SAGE_LINE))
        .bg(c(theme::PAPER))
        .shadow(lift(0.25, 4., 12.))
}

fn menu_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    note: &'static str,
    selected: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .px(px(10.))
        .py(px(5.))
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .rounded(px(6.))
        .cursor_pointer()
        .when(selected, |d| d.bg(c(theme::SAGE)))
        .when(!selected, |d| d.hover(|s| s.bg(c(theme::SAND))))
        .child(div().min_w_0().truncate().child(label.into()))
        .child(div().flex_none().text_size(px(11.)).child(note))
}

fn field_box(id: SharedString, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(px(36.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(c(if active { theme::OLIVE } else { theme::CONTROL }))
        .when(active, |d| d.shadow(ring(theme::SAGE, 2.)))
        .bg(c(theme::PAPER))
}

fn kind_icon(kind: NodeKind) -> (&'static str, u32, u32) {
    match kind {
        NodeKind::Project => ("zap", theme::INK, theme::PAPER),
        NodeKind::Dir => ("folder", theme::STONE, theme::INK),
        NodeKind::Terminal => ("terminal", theme::OLIVE, theme::PAPER),
        NodeKind::App => ("code", theme::GOLD, theme::INK),
    }
}

fn level_badge(level: Level) -> (&'static str, u32) {
    match level {
        Level::Info => ("INFO", theme::SAND),
        Level::Ok => ("OK", theme::SAGE),
        Level::Warn => ("WARN", theme::WARN_BG),
        Level::Err => ("ERROR", theme::ERR),
    }
}

fn summary(view: &ProjectView) -> String {
    if let Some(issue) = view.status.issue() {
        return match issue {
            "path missing" => "Directory not found".to_string(),
            other => other.to_string(),
        };
    }
    match &view.config {
        Some(cfg) => format!(
            "{} · {}",
            count(cfg.terminals.len(), "terminal"),
            count(cfg.applications.len(), "app")
        ),
        None => "Config could not be read".to_string(),
    }
}

fn count(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

impl Render for QuickDevApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let overlay = if let Some(f) = &self.form {
            Some(self.form_overlay(f, cx).into_any_element())
        } else if let Some(cap) = &self.capture {
            Some(self.capture_overlay(cap, cx).into_any_element())
        } else if let Some(pending) = &self.pending {
            Some(self.pending_overlay(pending, cx).into_any_element())
        } else {
            self.emulator_menu
                .as_ref()
                .map(|installed| self.emulator_overlay(installed, cx).into_any_element())
        };
        div()
            .id("root")
            .track_focus(&self.focus)
            .on_key_down(
                cx.listener(|this, ev: &KeyDownEvent, window, cx| this.on_key(ev, window, cx)),
            )
            .size_full()
            .flex()
            .flex_col()
            .bg(c(theme::PAPER))
            .text_color(c(theme::INK))
            .text_size(px(13.))
            .when_some(self.font.clone(), |d, font| d.font_family(font))
            .child(self.titlebar(window))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(self.sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(self.main_panel(cx))
                            .child(self.log_panel(cx)),
                    ),
            )
            .children(overlay)
            .children(resize_handles(window))
    }
}

impl QuickDevApp {
    fn mono_text(&self, text: impl Into<SharedString>) -> Div {
        div()
            .when_some(self.mono.clone(), |d, f| d.font_family(f))
            .child(text.into())
    }

    fn node_checked(&self, index: usize) -> bool {
        let items = self.graph.items_under(index);
        !items.is_empty() && items.iter().all(|i| self.checked.contains(i))
    }

    fn titlebar(&self, window: &Window) -> impl IntoElement {
        let controls = window.window_controls();
        // On Windows the control areas map to native caption buttons, which act on
        // their own; a click handler as well would toggle maximise twice.
        let native_controls = cfg!(target_os = "windows");
        let control = |id: &'static str, area: WindowControlArea, glyph: &'static str| {
            let close = area == WindowControlArea::Close;
            div()
                .id(id)
                .w(px(30.))
                .h(px(26.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .window_control_area(area)
                .text_color(c(theme::INK_SOFT))
                .hover(move |s| {
                    if close {
                        s.bg(c(theme::OLIVE))
                    } else {
                        s.bg(c(theme::STONE))
                    }
                })
                .child(
                    svg()
                        .path(format!("icons/{glyph}.svg"))
                        .size(px(14.))
                        .text_color(c(theme::INK_SOFT))
                        .when(close, |s| {
                            s.group_hover("", |s| s.text_color(c(theme::PAPER)))
                        }),
                )
        };
        let project = self.selected.clone().unwrap_or_default();
        div()
            .id("titlebar")
            .h(px(40.))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .bg(c(theme::LINEN))
            .border_b_1()
            .border_color(c(theme::STONE))
            .window_control_area(WindowControlArea::Drag)
            // Windows handles drag and double-click natively through the
            // `Drag` hit-test area; handling them here too would maximise twice.
            .when(!cfg!(target_os = "windows"), |d| {
                d.on_mouse_down(MouseButton::Left, |ev: &MouseDownEvent, window, _| {
                    if ev.click_count != 2 {
                        window.start_window_move();
                    } else if cfg!(target_os = "macos") {
                        // Honours the system "double-click a title bar" setting.
                        window.titlebar_double_click();
                    } else {
                        window.zoom_window();
                    }
                })
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .when(cfg!(target_os = "macos"), |d| d.pl(px(80.)))
                    .when(!cfg!(target_os = "macos"), |d| d.pl(px(16.)))
                    .child(icon("zap", 16., theme::OLIVE))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("QuickDev"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c(theme::INK_SOFT))
                            .child(project),
                    ),
            )
            .when(!cfg!(target_os = "macos"), |d| {
                d.child(
                    div()
                        .pr(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .when(controls.minimize, |d| {
                            d.child(
                                control("win-min", WindowControlArea::Min, "minus")
                                    .when(!native_controls, |b| {
                                        b.on_click(|_, window, _| window.minimize_window())
                                    }),
                            )
                        })
                        .when(controls.maximize, |d| {
                            d.child(
                                control("win-max", WindowControlArea::Max, "maximize")
                                    .when(!native_controls, |b| {
                                        b.on_click(|_, window, _| window.zoom_window())
                                    }),
                            )
                        })
                        .child(
                            control("win-close", WindowControlArea::Close, "x")
                                .when(!native_controls, |b| {
                                    b.on_click(|_, window, _| window.remove_window())
                                }),
                        ),
                )
            })
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.snapshot.projects.iter().map(|p| {
            let name = p.status.name.clone();
            let active = self.selected.as_deref() == Some(name.as_str());
            let healthy = p.status.is_healthy();
            div()
                .id(SharedString::from(format!("project-{name}")))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(9.))
                .cursor_pointer()
                .when(active, |d| d.bg(c(theme::SAGE)))
                .when(!active, |d| d.hover(|s| s.bg(c(theme::SAND))))
                .on_click(cx.listener({
                    let name = name.clone();
                    move |this, _, _, cx| {
                        this.select(name.clone());
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .flex_none()
                        .size(px(8.))
                        .rounded_full()
                        .bg(c(if healthy { theme::HEALTHY } else { theme::ERR }))
                        .when(!healthy, |d| d.shadow(ring(theme::INK, 1.))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(name),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(c(theme::INK_SOFT))
                                .truncate()
                                .child(summary(p)),
                        ),
                )
        });

        let tool = |id: &'static str, glyph: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex_1()
                .h(px(56.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .rounded(px(8.))
                .border_1()
                .border_color(c(theme::SAGE_LINE))
                .bg(c(theme::PAPER))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|s| s.bg(c(theme::SAND)))
                .child(icon(glyph, 16., theme::INK))
                .child(label)
        };

        div()
            .w(px(244.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .pt(px(16.))
            .px(px(14.))
            .pb(px(14.))
            .bg(c(theme::LINEN))
            .border_r_1()
            .border_color(c(theme::STONE))
            .child(
                button("add-project", Some("plus"), "Add project", Look::Primary)
                    .w_full()
                    .h(px(38.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cwd = std::env::current_dir()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_default();
                        let projects = this
                            .snapshot
                            .projects
                            .iter()
                            .map(|p| p.status.name.clone())
                            .collect();
                        this.form = Some(Form::add_project(&cwd, projects));
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(theme::INK_SOFT))
                    .child(format!("Projects ({})", self.snapshot.projects.len()))
                    .child(
                        text_action("refresh-projects", None, "Refresh").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.refresh_projects();
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .id("project-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.project_scroll)
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .when(self.snapshot.projects.is_empty(), |d| {
                        d.child(
                            div()
                                .px(px(4.))
                                .text_size(px(12.))
                                .text_color(c(theme::INK_SOFT))
                                .child("No projects yet. Add a project directory to begin."),
                        )
                    })
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(tool("prune", "scissors", "Prune").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.ask_prune();
                                    cx.notify();
                                },
                            )))
                            .child(tool("doctor", "activity", "Doctor").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.run_doctor();
                                    cx.notify();
                                },
                            ))),
                    )
                    .child(
                        div()
                            .id("emulator")
                            .h(px(34.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(c(theme::SAGE_LINE))
                            .bg(c(theme::PAPER))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .hover(|s| s.bg(c(theme::SAND)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_emulator_menu();
                                cx.notify();
                            }))
                            .child(icon("monitor", 16., theme::INK))
                            .child(div().flex_1().child(format!(
                                "Emulator: {}",
                                self.snapshot.emulator.as_deref().unwrap_or("auto")
                            )))
                            .child(icon("chevron-down", 14., theme::INK_SOFT)),
                    ),
            )
    }

    fn main_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.current() else {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .bg(c(theme::LINEN))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("No project selected"),
                )
                .child(
                    div()
                        .text_color(c(theme::INK_SOFT))
                        .child("Pick a project on the left, or add one."),
                )
                .into_any_element();
        };

        let picked = self.checked.len();
        let can_launch = !self.busy && view.config.is_some();
        let launch_all = {
            let b = button("launch-all", Some("play"), "Launch all", Look::Primary).h(px(36.));
            if can_launch {
                b.on_click(cx.listener(|this, _, _, cx| this.run_launch(false, false, cx)))
            } else {
                disabled(b)
            }
        };
        let launch_sel = {
            let b = button(
                "launch-sel",
                Some("check-square"),
                format!("Launch selected ({picked})"),
                Look::Secondary,
            )
            .h(px(36.));
            if can_launch && picked > 0 {
                b.on_click(cx.listener(|this, _, _, cx| this.run_launch(true, false, cx)))
            } else {
                disabled(b)
            }
        };
        let dry = {
            let b = button("dry-run", Some("flask"), "Dry run", Look::Secondary).h(px(36.));
            if can_launch {
                b.on_click(cx.listener(|this, _, _, cx| {
                    let picked_only = !this.checked.is_empty();
                    this.run_launch(picked_only, true, cx)
                }))
            } else {
                disabled(b)
            }
        };

        let header = div()
            .pt(px(18.))
            .px(px(28.))
            .pb(px(14.))
            .flex()
            .items_end()
            .justify_between()
            .gap(px(16.))
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::BOLD)
                                    .truncate()
                                    .child(view.status.name.clone()),
                            )
                            .child(text_action("reload-project", None, "Reload").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.reload_selected();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(c(match (&view.load_error, view.status.issue()) {
                                (None, None) => theme::INK_SOFT,
                                _ => theme::INK,
                            }))
                            .child(icon("folder", 13., theme::INK_SOFT))
                            .child(div().truncate().child(
                                match (&view.load_error, view.status.issue()) {
                                    (Some(e), _) => format!("Config error: {e}"),
                                    (None, Some(issue)) => {
                                        format!("{issue} · {}", view.status.path)
                                    }
                                    (None, None) => quickdev::ui::tilde(&view.status.path),
                                },
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(launch_all)
                    .child(launch_sel)
                    .child(dry)
                    .child(
                        button(
                            "validate",
                            Some("circle-check"),
                            "Validate",
                            Look::Secondary,
                        )
                        .h(px(36.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.run_validate();
                            cx.notify();
                        })),
                    ),
            );

        let actions = match self.confirm {
            Some(confirm) => {
                let delete = confirm == Confirm::DeregisterDelete;
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .child(if delete {
                                "Deregister and delete .quickdev.toml?"
                            } else {
                                "Remove this project from QuickDev?"
                            }),
                    )
                    .child(
                        button("confirm-no", None, "Cancel", Look::Secondary)
                            .h(px(32.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm = None;
                                cx.notify();
                            })),
                    )
                    .when(!delete, |d| {
                        d.child(
                            button("confirm-delete", None, "Also delete config", Look::Danger)
                                .h(px(32.))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirm = Some(Confirm::DeregisterDelete);
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        button("confirm-yes", Some("trash"), "Deregister", Look::Danger)
                            .h(px(32.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.deregister(delete);
                                cx.notify();
                            })),
                    )
            }
            None => div()
                .flex()
                .gap(px(8.))
                .child(
                    button("add-terminal", Some("plus"), "Terminal", Look::Secondary)
                        .h(px(32.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.form = Some(Form::add_terminal());
                            cx.notify();
                        })),
                )
                .child(
                    button("add-app", Some("plus"), "App", Look::Secondary)
                        .h(px(32.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.form = Some(Form::add_app());
                            cx.notify();
                        })),
                )
                .when(cfg!(target_os = "macos"), |d| {
                    d.child(
                        disabled_if(
                            button("capture", Some("monitor"), "Capture", Look::Secondary)
                                .h(px(32.)),
                            self.busy,
                        )
                        .when(!self.busy, |b| {
                            b.on_click(cx.listener(|this, _, _, cx| this.run_capture(cx)))
                        }),
                    )
                })
                .child(
                    button("deregister", Some("trash"), "Deregister", Look::Danger)
                        .h(px(32.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm = Some(Confirm::Deregister);
                            cx.notify();
                        })),
                ),
        };

        let tabs = div()
            .px(px(28.))
            .pb(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .p(px(3.))
                    .rounded(px(9.))
                    .bg(c(theme::SAND))
                    .child(self.tab_button("tab-canvas", "Canvas", Tab::Canvas, cx))
                    .child(self.tab_button("tab-items", "Items", Tab::Items, cx)),
            )
            .child(actions);

        let body = if view.config.is_none() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .bg(c(theme::LINEN))
                .border_t_1()
                .border_color(c(theme::STONE))
                .text_color(c(theme::INK_SOFT))
                .child("No readable .quickdev.toml for this project. Prune or deregister it.")
                .into_any_element()
        } else {
            match self.tab {
                Tab::Canvas => self.canvas_view(cx).into_any_element(),
                Tab::Items => self.items_view(view, cx).into_any_element(),
            }
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(tabs)
            .child(body)
            .into_any_element()
    }

    fn tab_button(
        &self,
        id: &'static str,
        label: &'static str,
        tab: Tab,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.tab == tab;
        div()
            .id(id)
            .px(px(18.))
            .py(px(6.))
            .rounded(px(7.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .text_color(c(if active { theme::INK } else { theme::INK_SOFT }))
            .when(active, |d| d.bg(c(theme::PAPER)).shadow(lift(0.25, 1., 2.)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab = tab;
                cx.notify();
            }))
            .child(label)
    }

    fn canvas_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pan = self.pan;
        let zoom = self.zoom;
        let edges: Vec<EdgeLine> = self
            .graph
            .edges
            .iter()
            .map(|e| {
                (
                    self.graph.nodes[e.from].right_anchor(),
                    self.graph.nodes[e.to].left_anchor(),
                    self.node_checked(e.to),
                )
            })
            .collect();

        let nodes = self.graph.nodes.iter().enumerate().map(|(i, node)| {
            let checked = self.node_checked(i);
            let (glyph, chip, chip_fg) = kind_icon(node.kind);
            let mono = matches!(node.kind, NodeKind::Terminal | NodeKind::App);
            let subtitle = if mono {
                self.mono_text(node.subtitle.clone())
            } else {
                div().child(node.subtitle.clone())
            };
            div()
                .id(SharedString::from(format!("node-{i}")))
                .absolute()
                .left(px(node.x * zoom) + pan.x)
                .top(px(node.y * zoom) + pan.y)
                .w(px(NODE_W * zoom))
                .h(px(NODE_H * zoom))
                .pl(px(10.))
                .pr(px(14.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(12.))
                .border_1()
                .border_color(c(if checked {
                    theme::OLIVE
                } else {
                    theme::SAGE_LINE
                }))
                .bg(c(if checked { theme::SAGE } else { theme::PAPER }))
                .shadow(if checked {
                    ring(theme::OLIVE, 1.5)
                } else {
                    lift(0.12, 1., 2.)
                })
                .cursor_pointer()
                .when(!checked, |d| d.hover(|s| s.border_color(c(theme::OLIVE))))
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_node(i);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_none()
                        .size(px(32.))
                        .rounded(px(8.))
                        .bg(c(chip))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(glyph, 16., chip_fg)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(node.title.clone()),
                        )
                        .child(
                            subtitle
                                .text_size(px(11.5))
                                .text_color(c(if checked { theme::INK } else { theme::INK_SOFT }))
                                .truncate(),
                        ),
                )
                .when(checked, |d| d.child(icon("check", 16., theme::INK)))
        });

        let zoom_button = |id: &'static str, glyph: &'static str| {
            div()
                .id(id)
                .w(px(30.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c(theme::SAND)))
                .child(icon(glyph, 14., theme::INK))
        };

        div()
            .id("canvas")
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .bg(c(theme::LINEN))
            .border_t_1()
            .border_b_1()
            .border_color(c(theme::STONE))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let step = match ev.delta {
                    ScrollDelta::Lines(d) if d.y != 0. => 0.1 * d.y.signum(),
                    ScrollDelta::Lines(_) => 0.,
                    ScrollDelta::Pixels(d) => f32::from(d.y) / 500.,
                };
                this.zoom_to(this.zoom + step);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, _| {
                    this.drag = Some((ev.position, this.pan));
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some((start, origin)) = this.drag {
                    if ev.dragging() {
                        this.pan = point(
                            origin.x + (ev.position.x - start.x),
                            origin.y + (ev.position.y - start.y),
                        );
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let (ox, oy): (f32, f32) = (bounds.origin.x.into(), bounds.origin.y.into());
                        let (w, h): (f32, f32) =
                            (bounds.size.width.into(), bounds.size.height.into());
                        let (px_, py_): (f32, f32) = (pan.x.into(), pan.y.into());
                        let step = 32.0 * zoom;
                        let line = |a: (f32, f32),
                                    b: (f32, f32),
                                    width: f32,
                                    color: u32,
                                    window: &mut Window| {
                            let mut builder = PathBuilder::stroke(px(width));
                            builder.move_to(point(px(a.0), px(a.1)));
                            builder.line_to(point(px(b.0), px(b.1)));
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, c(color));
                            }
                        };
                        let mut x = ox + px_.rem_euclid(step);
                        while x < ox + w {
                            line((x, oy), (x, oy + h), 1.0, theme::SAND, window);
                            x += step;
                        }
                        let mut y = oy + py_.rem_euclid(step);
                        while y < oy + h {
                            line((ox, y), (ox + w, y), 1.0, theme::SAND, window);
                            y += step;
                        }
                        let mut ordered = edges.clone();
                        ordered.sort_by_key(|e| e.2);
                        for ((sx, sy), (ex, ey), hot) in ordered {
                            let ax = ox + sx * zoom + px_;
                            let ay = oy + sy * zoom + py_;
                            let bx = ox + ex * zoom + px_;
                            let by = oy + ey * zoom + py_;
                            let mid = (ax + bx) / 2.0;
                            let mut builder =
                                PathBuilder::stroke(px(if hot { 2.25 } else { 1.75 }));
                            builder.move_to(point(px(ax), px(ay)));
                            const STEPS: usize = 28;
                            for step in 1..=STEPS {
                                let t = step as f32 / STEPS as f32;
                                let u = 1.0 - t;
                                let x = u * u * u * ax
                                    + 3.0 * u * u * t * mid
                                    + 3.0 * u * t * t * mid
                                    + t * t * t * bx;
                                let y = u * u * u * ay
                                    + 3.0 * u * u * t * ay
                                    + 3.0 * u * t * t * by
                                    + t * t * t * by;
                                builder.line_to(point(px(x), px(y)));
                            }
                            if let Ok(path) = builder.build() {
                                window.paint_path(
                                    path,
                                    c(if hot { theme::OLIVE } else { theme::EDGE }),
                                );
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(nodes)
            .child(
                div()
                    .absolute()
                    .right(px(20.))
                    .bottom(px(14.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c(theme::SAGE_LINE))
                    .bg(c(theme::PAPER))
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(zoom_button("zoom-out", "minus").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.step_zoom(-0.1);
                            cx.notify();
                        },
                    )))
                    .child(
                        div()
                            .px(px(10.))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .border_l_1()
                            .border_r_1()
                            .border_color(c(theme::STONE))
                            .text_size(px(11.5))
                            .text_color(c(theme::INK_SOFT))
                            .child(format!("{:.0}%", self.zoom * 100.0)),
                    )
                    .child(zoom_button("zoom-in", "plus").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.step_zoom(0.1);
                            cx.notify();
                        },
                    )))
                    .child(zoom_button("zoom-fit", "fit").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.zoom = 1.0;
                            this.pan = point(px(0.), px(0.));
                            cx.notify();
                        },
                    ))),
            )
    }

    fn items_view(&self, view: &ProjectView, cx: &mut Context<Self>) -> impl IntoElement {
        let config = view.config.as_ref().expect("checked by caller");
        let mut rows: Vec<AnyElement> = Vec::new();
        let entries = config
            .terminals
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let detail = match (&t.command, &t.emulator) {
                    (Some(cmd), Some(e)) => format!("{} · {cmd} · {e}", t.path),
                    (Some(cmd), None) => format!("{} · {cmd}", t.path),
                    (None, Some(e)) => format!("{} · {e}", t.path),
                    (None, None) => t.path.clone(),
                };
                (
                    ItemRef::Terminal(i),
                    NodeKind::Terminal,
                    t.name.clone(),
                    detail,
                )
            })
            .chain(config.applications.iter().enumerate().map(|(i, a)| {
                let detail = match &a.args {
                    Some(args) if !args.is_empty() => format!("{} {}", a.path, args.join(" ")),
                    _ => a.path.clone(),
                };
                (ItemRef::App(i), NodeKind::App, a.name.clone(), detail)
            }));
        for (item, kind, title, detail) in entries {
            let on = self.checked.contains(&item);
            let (glyph, chip, chip_fg) = kind_icon(kind);
            let id = match item {
                ItemRef::Terminal(i) => format!("t-{i}"),
                ItemRef::App(i) => format!("a-{i}"),
            };
            rows.push(
                div()
                    .id(SharedString::from(id.clone()))
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(c(theme::SAGE)))
                    .when(!on, |d| d.hover(|s| s.bg(c(theme::SAND))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle(item);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_none()
                            .size(px(18.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(c(if on { theme::OLIVE } else { theme::CONTROL }))
                            .bg(c(if on { theme::OLIVE } else { theme::PAPER }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(on, |d| d.child(icon("check", 12., theme::PAPER))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .size(px(28.))
                            .rounded(px(7.))
                            .bg(c(chip))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(glyph, 14., chip_fg)),
                    )
                    .child(
                        div()
                            .w(px(180.))
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        self.mono_text(detail)
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(c(if on { theme::INK } else { theme::INK_SOFT }))
                            .truncate(),
                    )
                    .child(
                        div()
                            .flex_none()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                button(
                                    SharedString::from(format!("edit-{id}")),
                                    Some("code"),
                                    "Edit",
                                    Look::Secondary,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.edit_item(item);
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let empty = rows.is_empty();
        let picked = self.checked.len();

        div()
            .id("items")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .bg(c(theme::LINEN))
            .border_t_1()
            .border_b_1()
            .border_color(c(theme::STONE))
            .px(px(20.))
            .py(px(12.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(empty, |d| {
                d.child(
                    div()
                        .p(px(16.))
                        .text_color(c(theme::INK_SOFT))
                        .child("Nothing configured yet. Add a terminal or an app above."),
                )
            })
            .children(rows)
            .when(picked > 0, |d| {
                d.child(
                    div().pt(px(10.)).child(
                        button(
                            "remove-checked",
                            Some("trash"),
                            format!("Remove selected ({picked})"),
                            Look::Danger,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ask_remove();
                            cx.notify();
                        })),
                    ),
                )
            })
    }

    fn log_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.log.len();
        let warnings = self.log.iter().filter(|l| l.level == Level::Warn).count();
        let errors = self.log.iter().filter(|l| l.level == Level::Err).count();
        let filter = self.log_filter;
        let chip =
            |id: &'static str, label: String, value: Option<Level>, cx: &mut Context<Self>| {
                let on = filter == value;
                div()
                    .id(id)
                    .h(px(22.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(11.))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .bg(c(if on { theme::INK } else { theme::SAND }))
                    .text_color(c(if on { theme::PAPER } else { theme::INK }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.log_filter = value;
                        cx.notify();
                    }))
                    .child(label)
            };
        let lines = self
            .log
            .iter()
            .rev()
            .filter(|l| filter.is_none_or(|f| f == l.level))
            .take(80)
            .enumerate()
            .map(|(i, l)| {
                let (label, bg) = level_badge(l.level);
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .py(px(2.))
                    .when(i > 0, |d| d.border_t_1().border_color(c(theme::SAND)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(46.))
                            .h(px(18.))
                            .rounded(px(5.))
                            .bg(c(bg))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .child(label),
                    )
                    .child(
                        self.mono_text(l.text.clone())
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .truncate(),
                    )
            })
            .collect::<Vec<_>>();
        div()
            .h(px(198.))
            .flex_none()
            .flex()
            .flex_col()
            .bg(c(theme::PAPER))
            .child(
                div()
                    .h(px(38.))
                    .px(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if self.busy {
                        "Activity · working…"
                    } else {
                        "Activity"
                    }))
                    .child(
                        div()
                            .ml(px(8.))
                            .flex()
                            .gap(px(6.))
                            .child(chip("log-all", format!("All {total}"), None, cx))
                            .child(chip(
                                "log-warn",
                                format!("Warnings {warnings}"),
                                Some(Level::Warn),
                                cx,
                            ))
                            .child(chip(
                                "log-err",
                                format!("Errors {errors}"),
                                Some(Level::Err),
                                cx,
                            )),
                    )
                    .child(div().flex_1())
                    .child(
                        text_action("copy-log", Some("copy"), "Copy")
                            .on_click(cx.listener(|this, _, _, cx| this.copy_log(cx))),
                    )
                    .child(
                        text_action("clear-log", Some("x"), "Clear").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.log.clear();
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .id("log")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(28.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .when(lines.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(theme::INK_SOFT))
                                .child(
                                    "Nothing here yet. Launches, checks and errors show up here.",
                                ),
                        )
                    })
                    .children(lines),
            )
    }

    fn text_input(
        &self,
        id: usize,
        field: &Field,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let value = SharedString::from(field.value.replace(['\n', '\r'], " "));
        let hint = field.hint;
        let (cursor, selection, marked) = (field.cursor, field.selection(), field.marked.clone());
        let previous = self.layouts.get(&id).map_or(px(0.), |l| l.scroll);
        let entity = cx.entity();
        let focus = self.focus.clone();
        let line = canvas(
            move |bounds, window, _| {
                let style = window.text_style();
                let (text, color) = if value.is_empty() {
                    (SharedString::from(hint), theme::INK_SOFT)
                } else {
                    (value, theme::INK)
                };
                let run = TextRun {
                    len: text.len(),
                    font: style.font(),
                    color: c(color).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let runs: Vec<TextRun> = match marked {
                    Some(marked) => [
                        (marked.start, false),
                        (marked.len(), true),
                        (text.len() - marked.end, false),
                    ]
                    .into_iter()
                    .filter(|(len, _)| *len > 0)
                    .map(|(len, underlined)| TextRun {
                        len,
                        underline: underlined.then(|| UnderlineStyle {
                            color: Some(run.color),
                            thickness: px(1.),
                            wavy: false,
                        }),
                        ..run.clone()
                    })
                    .collect(),
                    None => vec![run],
                };
                let font_size = style.font_size.to_pixels(window.rem_size());
                let end = text.len();
                let line = window
                    .text_system()
                    .shape_line(text, font_size, &runs, None);
                let scroll = if active {
                    let room = bounds.size.width - px(2.);
                    let caret = line.x_for_index(cursor);
                    previous
                        .min(line.x_for_index(end) - room)
                        .min(caret)
                        .max(caret - room)
                        .max(px(0.))
                } else {
                    px(0.)
                };
                (line, scroll)
            },
            move |bounds, (line, scroll), window, cx| {
                if active {
                    window.handle_input(
                        &focus,
                        ElementInputHandler::new(bounds, entity.clone()),
                        cx,
                    );
                }
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let origin = point(bounds.left() - scroll, bounds.top());
                    let x = |index| origin.x + line.x_for_index(index);
                    if active && !selection.is_empty() {
                        window.paint_quad(fill(
                            Bounds::from_corners(
                                point(x(selection.start), bounds.top()),
                                point(x(selection.end), bounds.bottom()),
                            ),
                            c(theme::SAGE),
                        ));
                    }
                    line.paint(
                        origin,
                        bounds.size.height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    )
                    .ok();
                    if active && selection.is_empty() {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(x(cursor), bounds.top()),
                                size(px(1.5), bounds.size.height),
                            ),
                            c(theme::OLIVE),
                        ));
                    }
                });
                entity.update(cx, |app, _| {
                    app.layouts.insert(
                        id,
                        TextLayout {
                            line,
                            bounds,
                            scroll,
                        },
                    );
                });
            },
        )
        .w_full()
        .h(px(20.));

        field_box(SharedString::from(format!("field-{id}")), active)
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.point_at(id, ev.position, ev.modifiers.shift);
                    this.selecting = Some(id);
                    window.notify_text_input_changed(&this.focus);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if this.selecting == Some(id) && ev.dragging() {
                    this.point_at(id, ev.position, true);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = None),
            )
            .child(line)
    }

    fn choice_input(
        &self,
        index: usize,
        field: &Field,
        active: bool,
        open: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let none = field.hint;
        let label = if field.value.is_empty() {
            none.to_string()
        } else {
            field.value.clone()
        };
        let trigger = field_box(SharedString::from(format!("choice-{index}")), active)
            .cursor_pointer()
            .gap(px(8.))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = this.form.as_mut() {
                    form.open = !(form.open && form.active == index);
                    form.active = index;
                }
                cx.notify();
            }))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(icon("chevron-down", 14., theme::INK_SOFT));
        let options = std::iter::once(String::new()).chain(field.choices.iter().flatten().cloned());
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().child(trigger))
            .when(open, |d| {
                let rows = options.enumerate().map(|(n, option)| {
                    let selected = option == field.value;
                    let shown = if option.is_empty() {
                        none.to_string()
                    } else {
                        option.clone()
                    };
                    menu_row(
                        SharedString::from(format!("choice-{index}-{n}")),
                        shown,
                        "",
                        selected,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(form) = this.form.as_mut() {
                            form.fields[index].set(option.clone());
                            form.open = false;
                            form.error = None;
                        }
                        cx.notify();
                    }))
                });
                d.child(
                    menu_panel()
                        .id("choices")
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .children(rows),
                )
            })
    }

    fn app_picker(&self, filter: &Field, cx: &mut Context<Self>) -> Div {
        let input = self.text_input(PICKER_FIELD, filter, true, cx);
        let found = self
            .installed
            .as_deref()
            .map(|apps| matching_apps(apps, &filter.value));
        let note = match &found {
            None => Some("Looking for applications…"),
            Some(found) if found.is_empty() => Some("No installed application matches."),
            Some(_) => None,
        };
        let rows = found
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(i, a)| {
                let app = a.clone();
                div()
                    .id(SharedString::from(format!("installed-{i}")))
                    .px(px(10.))
                    .py(px(6.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(i == 0, |d| d.bg(c(theme::SAGE)))
                    .when(i > 0, |d| d.hover(|s| s.bg(c(theme::SAND))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(form) = this.form.as_mut() {
                            form.use_app(&app);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(170.))
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(a.name.clone()),
                    )
                    .child(
                        self.mono_text(quickdev::ui::tilde(&a.path))
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .truncate(),
                    )
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().child(input))
            .children(note.map(|n| div().text_color(c(theme::INK_SOFT)).child(n)))
            .child(
                div()
                    .id("installed-list")
                    .h(px(240.))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn form_fields(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let fields = form.fields.iter().enumerate().map(|(i, f)| {
            let active = i == form.active;
            let input = if f.choices.is_some() {
                self.choice_input(i, f, active, active && form.open, cx)
                    .into_any_element()
            } else {
                self.text_input(i, f, active, cx).into_any_element()
            };
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(f.label),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(input)
                        .when(f.browse.is_some(), |d| {
                            d.child(
                                button(
                                    format!("browse-{i}"),
                                    Some("folder-open"),
                                    "Browse…",
                                    Look::Secondary,
                                )
                                .h(px(36.))
                                .on_click(cx.listener(move |this, _, _, cx| this.browse(i, cx))),
                            )
                        }),
                )
        });
        div().flex().flex_col().gap(px(16.)).children(fields).when(
            form.kind == FormKind::App,
            |d| {
                d.child(
                    div().flex().child(
                        button(
                            "pick-app",
                            Some("monitor"),
                            "Choose installed app…",
                            Look::Secondary,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_app_picker(cx);
                            cx.notify();
                        })),
                    ),
                )
            },
        )
    }

    fn form_overlay(&self, form: &Form, cx: &mut Context<Self>) -> impl IntoElement {
        let picking = form.picker.is_some();
        let save_label = match (form.kind, form.editing.is_some()) {
            (FormKind::Project, _) => "Register",
            (_, true) => "Save",
            (_, false) => "Add",
        };

        modal_backdrop().child(
            div()
                .w(px(560.))
                .p(px(26.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .rounded(px(14.))
                .bg(c(theme::PAPER))
                .shadow(lift(0.4, 24., 48.))
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .child(if picking {
                            "Installed applications"
                        } else {
                            form.title
                        }),
                )
                .child(match &form.picker {
                    Some(filter) => self.app_picker(filter, cx),
                    None => self.form_fields(form, cx),
                })
                .children(form.error.clone().map(|error| {
                    div()
                        .id("form-error")
                        .w_full()
                        .max_h(px(96.))
                        .overflow_y_scroll()
                        .p(px(10.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(c(theme::ERR))
                        .text_size(px(12.5))
                        .child(error)
                }))
                .child(
                    div()
                        .pt(px(4.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(theme::INK_SOFT))
                                .child(if picking {
                                    "Enter choose first match · Esc back"
                                } else {
                                    "Tab next field · Enter save · Esc cancel"
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(
                                    button(
                                        "form-cancel",
                                        None,
                                        if picking { "Back" } else { "Cancel" },
                                        Look::Secondary,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            if let Some(form) = this.form.as_mut() {
                                                form.open = false;
                                            }
                                            this.dismiss();
                                            cx.notify();
                                        },
                                    )),
                                )
                                .when(!picking, |d| {
                                    d.child(
                                        button("form-save", None, save_label, Look::Primary)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.submit_form();
                                                cx.notify();
                                            })),
                                    )
                                }),
                        ),
                ),
        )
    }

    fn emulator_overlay(&self, installed: &[bool], cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.snapshot.emulator.as_deref();
        let options = std::iter::once((None, "")).chain(
            SUPPORTED_EMULATORS
                .iter()
                .zip(installed)
                .map(|(e, found)| (Some(*e), if *found { "installed" } else { "not found" })),
        );
        let rows = options.map(|(value, note)| {
            menu_row(
                SharedString::from(format!("emulator-{}", value.unwrap_or("auto"))),
                value.unwrap_or("auto"),
                note,
                value == current,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_emulator(value);
                cx.notify();
            }))
        });
        div()
            .id("emulator-scrim")
            .absolute()
            .size_full()
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                this.emulator_menu = None;
                cx.notify();
            }))
            .child(
                menu_panel()
                    .absolute()
                    .left(px(14.))
                    .bottom(px(52.))
                    .w(px(216.))
                    .children(rows),
            )
    }

    fn pending_overlay(&self, pending: &Pending, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, action, names) = match pending {
            Pending::Prune(names) => (
                format!(
                    "Prune {} with a missing directory or config?",
                    count(names.len(), "project")
                ),
                "Prune",
                names,
            ),
            Pending::RemoveSelected(names) => (
                format!("Remove {} from this project?", count(names.len(), "item")),
                "Remove",
                names,
            ),
        };
        modal_backdrop().child(
            div()
                .w(px(460.))
                .p(px(26.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .rounded(px(14.))
                .bg(c(theme::PAPER))
                .shadow(lift(0.4, 24., 48.))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(
                    div()
                        .id("pending-names")
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .children(names.iter().map(|n| div().child(n.clone()))),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            button("pending-cancel", None, "Cancel", Look::Secondary).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.pending = None;
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            button("pending-yes", Some("trash"), action, Look::Danger).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.confirm_pending();
                                    cx.notify();
                                }),
                            ),
                        ),
                ),
        )
    }

    fn capture_overlay(&self, capture: &Capture, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = capture.apps.iter().enumerate().map(|(i, a)| {
            let on = capture.picked.contains(&i);
            div()
                .id(SharedString::from(format!("cap-{i}")))
                .px(px(12.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(9.))
                .cursor_pointer()
                .when(on, |d| d.bg(c(theme::SAGE)))
                .when(!on, |d| d.hover(|s| s.bg(c(theme::SAND))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(cap) = this.capture.as_mut() {
                        if !cap.picked.remove(&i) {
                            cap.picked.insert(i);
                        }
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_none()
                        .size(px(18.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(c(if on { theme::OLIVE } else { theme::CONTROL }))
                        .bg(c(if on { theme::OLIVE } else { theme::PAPER }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| d.child(icon("check", 12., theme::PAPER))),
                )
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(a.name.clone()),
                )
                .child(
                    self.mono_text(quickdev::ui::tilde(&a.path))
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(c(theme::INK_SOFT))
                        .truncate(),
                )
        });
        let n = capture.picked.len();

        modal_backdrop().child(
            div()
                .w(px(620.))
                .max_h(px(620.))
                .p(px(26.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .rounded(px(14.))
                .bg(c(theme::PAPER))
                .shadow(lift(0.4, 24., 48.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .child("Capture running apps"),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(c(theme::INK_SOFT))
                                .child("Apps open right now that this project doesn’t list yet."),
                        ),
                )
                .child(
                    div()
                        .id("capture-list")
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(rows),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(theme::INK_SOFT))
                                .child("Enter add · Esc cancel"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(
                                    button("capture-cancel", None, "Cancel", Look::Secondary)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.capture = None;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    disabled_if(
                                        button(
                                            "capture-add",
                                            None,
                                            format!("Add {}", count(n, "app")),
                                            Look::Primary,
                                        ),
                                        n == 0,
                                    )
                                    .when(n > 0, |b| {
                                        b.on_click(cx.listener(|this, _, _, cx| {
                                            this.submit_capture();
                                            cx.notify();
                                        }))
                                    }),
                                ),
                        ),
                ),
        )
    }

    fn browse(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(kind) = self
            .form
            .as_ref()
            .and_then(|f| f.fields.get(index))
            .and_then(|f| f.browse)
        else {
            return;
        };
        let root = self.current().map(|p| p.root());
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: kind == Browse::Application,
            directories: kind != Browse::Application,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let outcome = match picked.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => browsed_value(kind, &path, root.as_deref()).map(Some),
                    None => Ok(None),
                },
                Ok(Ok(None)) | Err(_) => Ok(None),
                Ok(Err(e)) => Err(format!("could not open the file picker: {e}")),
            };
            this.update(cx, |app, cx| {
                match outcome {
                    Ok(Some(value)) => {
                        if let Some(field) = app.form.as_mut().and_then(|f| f.fields.get_mut(index))
                        {
                            field.set(value);
                        }
                        if let Some(form) = app.form.as_mut() {
                            form.error = None;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        if let Some(form) = app.form.as_mut() {
                            form.error = Some(e.clone());
                        }
                        app.fail(e);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl EntityInputHandler for QuickDevApp {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let field = self.focused_field()?;
        let bytes = field.byte_offset(range.start)..field.byte_offset(range.end);
        adjusted.replace(field.utf16_offset(bytes.start)..field.utf16_offset(bytes.end));
        field.value.get(bytes).map(str::to_string)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let field = self.focused_field()?;
        let selection = field.selection();
        Some(UTF16Selection {
            range: field.utf16_offset(selection.start)..field.utf16_offset(selection.end),
            reversed: field.cursor < field.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let field = self.focused_field()?;
        let marked = field.marked.as_ref()?;
        Some(field.utf16_offset(marked.start)..field.utf16_offset(marked.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.form.as_mut().and_then(Form::focused_mut) {
            field.marked = None;
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.edit_field() {
            let range = range.map(|r| field.byte_offset(r.start)..field.byte_offset(r.end));
            field.replace(range, text);
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.edit_field() {
            let range = range.map(|r| field.byte_offset(r.start)..field.byte_offset(r.end));
            field.mark(range, text, selected);
            cx.notify();
        }
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.edit_field() {
            let bytes = field.byte_offset(range.start)..field.byte_offset(range.end);
            field.select(bytes);
            cx.notify();
        }
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let field = self.focused_field()?;
        Some(field.utf16_offset(field.value.len()))
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let field = self.focused_field()?;
        let layout = self.focused_layout()?;
        let x = |units| {
            bounds.left() - layout.scroll + layout.line.x_for_index(field.byte_offset(units))
        };
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let field = self.focused_field()?;
        let layout = self.focused_layout()?;
        let index = layout
            .line
            .closest_index_for_x(position.x - layout.bounds.left() + layout.scroll);
        Some(field.utf16_offset(index))
    }
}
