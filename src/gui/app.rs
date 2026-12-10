use crate::form::{browsed_value, Browse, Form, FormKind};
use crate::theme::{self, c};
use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, AnyElement, ClipboardItem, Context, Div, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder, PathPromptOptions, Pixels, Point,
    SharedString, Stateful, Window, WindowControlArea,
};
use quickdev::config::SUPPORTED_EMULATORS;
use quickdev::graph::{self, Graph, ItemRef, NodeKind, NODE_H, NODE_W};
use quickdev::models::{AppEntry, TerminalEntry};
use quickdev::parse::parse_shell_args;
use quickdev::workspace::{self, ProjectView, Snapshot};
use std::collections::HashSet;
use std::path::PathBuf;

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
    log: Vec<Line>,
    busy: bool,
    font: Option<SharedString>,
    focus: FocusHandle,
}

impl QuickDevApp {
    pub fn new(
        global_path: PathBuf,
        font: Option<String>,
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
            log: vec![],
            busy: false,
            font: font.map(SharedString::from),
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

    fn reload(&mut self) {
        match workspace::load_snapshot(&self.global_path) {
            Ok(snapshot) => self.snapshot = snapshot,
            Err(e) => {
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
        self.rebuild_graph();
    }

    fn toggle(&mut self, item: ItemRef) {
        if !self.checked.remove(&item) {
            self.checked.insert(item);
        }
    }

    fn toggle_node(&mut self, index: usize) {
        let node = &self.graph.nodes[index];
        let targets: Vec<ItemRef> = match node.item {
            Some(item) => vec![item],
            None => self
                .graph
                .edges
                .iter()
                .filter(|e| e.from == index)
                .filter_map(|e| self.graph.nodes[e.to].item)
                .collect(),
        };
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
                    Ok(results) => {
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
            .filter(|p| !p.status.is_healthy())
            .map(|p| {
                format!(
                    "{} ({})",
                    p.status.name,
                    p.status.issue().unwrap_or("unhealthy")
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

    fn cycle_emulator(&mut self) {
        let mut options: Vec<Option<&str>> = vec![None];
        options.extend(SUPPORTED_EMULATORS.iter().map(|e| Some(*e)));
        let pos = options
            .iter()
            .position(|o| *o == self.snapshot.emulator.as_deref())
            .unwrap_or(0);
        let next = options[(pos + 1) % options.len()];
        match workspace::set_emulator(&self.global_path, next) {
            Ok(()) => {
                self.say(
                    Level::Ok,
                    format!("emulator = {}", next.unwrap_or("auto-detect")),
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
        for item in items {
            match workspace::remove_item(&view.config_path(), item) {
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
        let Some(form) = self.form.take() else {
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
                    workspace::add_terminal(&view.config_path(), &view.root(), entry)
                        .map(|_| format!("Added terminal {name}"))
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
                    workspace::add_app(&view.config_path(), entry)
                        .map(|_| format!("Added application {name}"))
                }),
            },
        };
        match result {
            Ok(msg) => {
                self.say(Level::Ok, msg);
                self.reload();
            }
            Err(e) => {
                self.fail(e);
                self.form = Some(form);
            }
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        if ks.key == "escape" {
            self.form = None;
            self.confirm = None;
            cx.notify();
            return;
        }
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let command = ks.modifiers.control || ks.modifiers.platform;
        match ks.key.as_str() {
            "enter" => self.submit_form(),
            "tab" => form.next(ks.modifiers.shift),
            "backspace" => form.backspace(),
            "v" if command => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    form.push(&text);
                }
            }
            _ if !command => {
                if let Some(text) = &ks.key_char {
                    form.push(text);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn copy_log(&self, cx: &mut Context<Self>) {
        let text: Vec<&str> = self.log.iter().map(|l| l.text.as_str()).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(text.join("\n")));
    }
}

fn styled_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    bg: u32,
    border: u32,
    fg: u32,
    hover: u32,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(c(border))
        .bg(c(bg))
        .text_sm()
        .text_color(c(fg))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)))
        .child(label.into())
}

fn button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
    styled_button(
        id,
        label,
        theme::RAISED,
        theme::BORDER,
        theme::TEXT,
        theme::BORDER,
    )
}

fn primary(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
    styled_button(
        id,
        label,
        theme::ACCENT,
        theme::ACCENT,
        theme::ON_ACCENT,
        theme::ACCENT_HOVER,
    )
}

fn disabled(b: Stateful<Div>) -> Stateful<Div> {
    b.opacity(0.4).cursor_default()
}

fn kind_color(kind: NodeKind) -> u32 {
    match kind {
        NodeKind::Project => theme::TEXT,
        NodeKind::Dir => theme::DIM,
        NodeKind::Terminal => theme::OK,
        NodeKind::App => theme::WARN,
    }
}

fn kind_label(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Project => "PROJECT",
        NodeKind::Dir => "DIRECTORY",
        NodeKind::Terminal => "TERMINAL",
        NodeKind::App => "APP",
    }
}

impl Render for QuickDevApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let overlay = self.form.as_ref().map(|f| self.form_overlay(f, cx));
        div()
            .id("root")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| this.on_key(ev, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(c(theme::BG))
            .text_color(c(theme::TEXT))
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
    }
}

impl QuickDevApp {
    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.snapshot.projects.iter().map(|p| {
            let name = p.status.name.clone();
            let active = self.selected.as_deref() == Some(name.as_str());
            let dot = if p.status.is_healthy() {
                theme::OK
            } else {
                theme::ERR
            };
            div()
                .id(SharedString::from(format!("project-{name}")))
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .when(active, |d| d.bg(c(theme::SELECT)))
                .hover(|s| s.bg(c(theme::RAISED)))
                .on_click(cx.listener({
                    let name = name.clone();
                    move |this, _, _, cx| {
                        this.select(name.clone());
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().size_2().rounded_full().bg(c(dot)))
                        .child(div().text_sm().truncate().child(name)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(theme::DIM))
                        .truncate()
                        .child(quickdev::ui::tilde(&p.status.path)),
                )
        });

        div()
            .w(px(260.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(c(theme::PANEL))
            .border_r_1()
            .border_color(c(theme::BORDER))
            .child(
                div()
                    .px_4()
                    .py_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().font_weight(gpui::FontWeight::BOLD).child("QuickDev"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(theme::DIM))
                            .child(format!("{} projects", self.snapshot.projects.len())),
                    ),
            )
            .child(
                div()
                    .id("project-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(rows),
            )
            .child(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .border_t_1()
                    .border_color(c(theme::BORDER))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(primary("add-project", "Add project").on_click(cx.listener(
                                |this, _, _, cx| {
                                    let cwd = std::env::current_dir()
                                        .map(|p| p.to_string_lossy().to_string())
                                        .unwrap_or_default();
                                    this.form = Some(Form::add_project(&cwd));
                                    cx.notify();
                                },
                            )))
                            .child(button("prune", "Prune").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.run_prune();
                                    cx.notify();
                                },
                            )))
                            .child(button("doctor", "Doctor").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.run_doctor();
                                    cx.notify();
                                },
                            ))),
                    )
                    .child(
                        button(
                            "emulator",
                            format!(
                                "Emulator: {}",
                                self.snapshot.emulator.as_deref().unwrap_or("auto")
                            ),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cycle_emulator();
                            cx.notify();
                        })),
                    ),
            )
    }

    fn main_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.current() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c(theme::DIM))
                .child("Select or add a project")
                .into_any_element();
        };

        let picked = self.checked.len();
        let can_launch = !self.busy && view.config.is_some();
        let launch_all = {
            let b = primary("launch-all", "Launch all");
            if can_launch {
                b.on_click(cx.listener(|this, _, _, cx| this.run_launch(false, false, cx)))
            } else {
                disabled(b)
            }
        };
        let launch_sel = {
            let b = button("launch-sel", format!("Launch selected ({picked})"));
            if can_launch && picked > 0 {
                b.on_click(cx.listener(|this, _, _, cx| this.run_launch(true, false, cx)))
            } else {
                disabled(b)
            }
        };
        let dry = {
            let b = button("dry-run", "Dry run");
            if can_launch {
                b.on_click(cx.listener(|this, _, _, cx| {
                    let picked_only = !this.checked.is_empty();
                    this.run_launch(picked_only, true, cx)
                }))
            } else {
                disabled(b)
            }
        };

        let confirm_row = match self.confirm {
            Some(Confirm::Deregister) => Some(("Deregister this project?", false)),
            Some(Confirm::DeregisterDelete) => {
                Some(("Deregister and delete .quickdev.toml?", true))
            }
            None => None,
        };

        let header = div()
            .px_5()
            .py_3()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(c(theme::BORDER))
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(view.status.name.clone()),
                    )
                    .child(div().text_xs().text_color(c(theme::DIM)).truncate().child(
                        match (&view.load_error, view.status.issue()) {
                            (Some(e), _) => format!("config error: {e}"),
                            (None, Some(issue)) => format!("{issue} · {}", view.status.path),
                            (None, None) => quickdev::ui::tilde(&view.status.path),
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(launch_all)
                    .child(launch_sel)
                    .child(dry)
                    .child(button("validate", "Validate").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.run_validate();
                            cx.notify();
                        },
                    ))),
            );

        let tabs =
            div()
                .px_5()
                .py_2()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(self.tab_button("tab-canvas", "Canvas", Tab::Canvas, cx))
                        .child(self.tab_button("tab-items", "Items", Tab::Items, cx)),
                )
                .child(match confirm_row {
                    Some((text, delete)) => div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(c(theme::WARN)).child(text))
                        .child(button("confirm-yes", "Confirm").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.deregister(delete);
                                cx.notify();
                            },
                        )))
                        .child(button("confirm-no", "Cancel").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.confirm = None;
                                cx.notify();
                            },
                        ))),
                    None => div()
                        .flex()
                        .gap_2()
                        .child(button("add-terminal", "+ Terminal").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.form = Some(Form::add_terminal());
                                cx.notify();
                            },
                        )))
                        .child(button("add-app", "+ App").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.form = Some(Form::add_app());
                                cx.notify();
                            },
                        )))
                        .child(button("deregister", "Deregister").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.confirm = Some(Confirm::Deregister);
                                cx.notify();
                            },
                        )))
                        .child(button("deregister-del", "Deregister + delete").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.confirm = Some(Confirm::DeregisterDelete);
                                cx.notify();
                            }),
                        )),
                });

        let body = if view.config.is_none() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c(theme::DIM))
                .child("No readable .quickdev.toml for this project. Use Prune or Deregister.")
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
        button(id, label)
            .when(active, |b| {
                b.bg(c(theme::SELECT)).border_color(c(theme::ACCENT))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab = tab;
                cx.notify();
            }))
    }

    fn canvas_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pan = self.pan;
        let edges: Vec<((f32, f32), (f32, f32))> = self
            .graph
            .edges
            .iter()
            .map(|e| {
                (
                    self.graph.nodes[e.from].right_anchor(),
                    self.graph.nodes[e.to].left_anchor(),
                )
            })
            .collect();

        let nodes = self.graph.nodes.iter().enumerate().map(|(i, node)| {
            let checked = match node.item {
                Some(item) => self.checked.contains(&item),
                None => {
                    let kids: Vec<_> = self
                        .graph
                        .edges
                        .iter()
                        .filter(|e| e.from == i)
                        .filter_map(|e| self.graph.nodes[e.to].item)
                        .collect();
                    !kids.is_empty() && kids.iter().all(|k| self.checked.contains(k))
                }
            };
            let color = kind_color(node.kind);
            div()
                .id(SharedString::from(format!("node-{i}")))
                .absolute()
                .left(px(node.x) + pan.x)
                .top(px(node.y) + pan.y)
                .w(px(NODE_W))
                .h(px(NODE_H))
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(c(if checked { theme::ACCENT } else { theme::EDGE }))
                .bg(c(if checked { theme::SELECT } else { theme::PANEL }))
                .cursor_pointer()
                .hover(|s| s.border_color(c(color)))
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_node(i);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .truncate()
                                .child(node.title.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(c(if checked { theme::ACCENT } else { color }))
                                .child(if checked {
                                    "SELECTED"
                                } else {
                                    kind_label(node.kind)
                                }),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(theme::DIM))
                        .truncate()
                        .child(node.subtitle.clone()),
                )
        });

        div()
            .id("canvas")
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .bg(c(theme::BG))
            .border_t_1()
            .border_color(c(theme::BORDER))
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
                        for ((sx, sy), (ex, ey)) in &edges {
                            let a = point(
                                bounds.origin.x + px(*sx) + pan.x,
                                bounds.origin.y + px(*sy) + pan.y,
                            );
                            let b = point(
                                bounds.origin.x + px(*ex) + pan.x,
                                bounds.origin.y + px(*ey) + pan.y,
                            );
                            let (ax, ay, bx, by): (f32, f32, f32, f32) =
                                (a.x.into(), a.y.into(), b.x.into(), b.y.into());
                            let mid = (ax + bx) / 2.0;
                            let mut builder = PathBuilder::stroke(px(1.5));
                            builder.move_to(a);
                            const STEPS: usize = 24;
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
                                window.paint_path(path, c(theme::EDGE));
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
                    .right_3()
                    .bottom_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(theme::DIM))
                            .child("Drag to pan · click nodes to select what to launch"),
                    )
                    .child(button("reset-view", "Reset view").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.pan = point(px(0.), px(0.));
                            cx.notify();
                        },
                    ))),
            )
    }

    fn items_view(&self, view: &ProjectView, cx: &mut Context<Self>) -> impl IntoElement {
        let config = view.config.as_ref().expect("checked by caller");
        let row = |id: String,
                   item: ItemRef,
                   tag: &'static str,
                   color: u32,
                   title: String,
                   detail: String,
                   cx: &mut Context<Self>| {
            let on = self.checked.contains(&item);
            div()
                .id(SharedString::from(id))
                .px_3()
                .py_2()
                .flex()
                .items_center()
                .gap_3()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(c(theme::RAISED)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle(item);
                    cx.notify();
                }))
                .child(
                    div()
                        .size_4()
                        .rounded_sm()
                        .border_1()
                        .border_color(c(if on { theme::ACCENT } else { theme::CONTROL }))
                        .when(on, |d| d.bg(c(theme::ACCENT))),
                )
                .child(div().w(px(80.)).text_xs().text_color(c(color)).child(tag))
                .child(div().w(px(180.)).text_sm().truncate().child(title))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(c(theme::DIM))
                        .truncate()
                        .child(detail),
                )
        };

        let terminals: Vec<_> = config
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
                row(
                    format!("t-{i}"),
                    ItemRef::Terminal(i),
                    "TERMINAL",
                    theme::OK,
                    t.name.clone(),
                    detail,
                    cx,
                )
            })
            .collect();
        let apps: Vec<_> = config
            .applications
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let detail = match &a.args {
                    Some(args) if !args.is_empty() => format!("{} {}", a.path, args.join(" ")),
                    _ => a.path.clone(),
                };
                row(
                    format!("a-{i}"),
                    ItemRef::App(i),
                    "APP",
                    theme::WARN,
                    a.name.clone(),
                    detail,
                    cx,
                )
            })
            .collect();
        let empty = terminals.is_empty() && apps.is_empty();
        let picked = self.checked.len();

        div()
            .id("items")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .border_t_1()
            .border_color(c(theme::BORDER))
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .when(empty, |d| {
                d.child(
                    div()
                        .p_4()
                        .text_color(c(theme::DIM))
                        .child("Nothing configured yet. Use + Terminal or + App."),
                )
            })
            .children(terminals)
            .children(apps)
            .when(picked > 0, |d| {
                d.child(
                    div().p_3().child(
                        button("remove-checked", format!("Remove selected ({picked})"))
                            .text_color(c(theme::ERR))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.remove_checked();
                                cx.notify();
                            })),
                    ),
                )
            })
    }

    fn log_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lines = self.log.iter().rev().take(60).collect::<Vec<_>>();
        div()
            .h(px(170.))
            .flex_none()
            .flex()
            .flex_col()
            .bg(c(theme::PANEL))
            .border_t_1()
            .border_color(c(theme::BORDER))
            .child(
                div()
                    .px_4()
                    .py_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(theme::DIM))
                            .child(if self.busy {
                                "ACTIVITY · working…"
                            } else {
                                "ACTIVITY"
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .id("copy-log")
                                    .text_xs()
                                    .text_color(c(theme::DIM))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_log(cx)))
                                    .child("copy"),
                            )
                            .child(
                                div()
                                    .id("clear-log")
                                    .text_xs()
                                    .text_color(c(theme::DIM))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.log.clear();
                                        cx.notify();
                                    }))
                                    .child("clear"),
                            ),
                    ),
            )
            .child(
                div()
                    .id("log")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_4()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .children(lines.into_iter().map(|l| {
                        let color = match l.level {
                            Level::Info => theme::DIM,
                            Level::Ok => theme::OK,
                            Level::Warn => theme::WARN,
                            Level::Err => theme::ERR,
                        };
                        div().text_xs().text_color(c(color)).child(l.text.clone())
                    })),
            )
    }

    fn form_overlay(&self, form: &Form, cx: &mut Context<Self>) -> impl IntoElement {
        let fields =
            form.fields.iter().enumerate().map(|(i, f)| {
                let active = i == form.active;
                let value = if f.value.is_empty() {
                    div().text_color(c(theme::DIM)).child(f.hint)
                } else {
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .child(div().truncate().child(f.value.clone()))
                        .when(active, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .ml_px()
                                    .w(px(1.5))
                                    .h(px(16.))
                                    .bg(c(theme::ACCENT)),
                            )
                        })
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(c(theme::DIM)).child(f.label))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id(SharedString::from(format!("field-{i}")))
                                    .flex_1()
                                    .min_w_0()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(c(if active {
                                        theme::ACCENT
                                    } else {
                                        theme::CONTROL
                                    }))
                                    .bg(c(theme::BG))
                                    .text_sm()
                                    .cursor_text()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(form) = this.form.as_mut() {
                                            form.active = i;
                                        }
                                        cx.notify();
                                    }))
                                    .child(value),
                            )
                            .when(f.browse.is_some(), |d| {
                                d.child(button(format!("browse-{i}"), "Browse…").on_click(
                                    cx.listener(move |this, _, _, cx| this.browse(i, cx)),
                                ))
                            }),
                    )
            });

        div()
            .absolute()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(theme::BG).opacity(0.8))
            .child(
                div()
                    .w(px(560.))
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(c(theme::BORDER))
                    .bg(c(theme::PANEL))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(form.title),
                    )
                    .children(fields)
                    .child(
                        div()
                            .pt_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(theme::DIM))
                                    .child("Tab next field · Enter save · Esc cancel"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(button("form-cancel", "Cancel").on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.form = None;
                                            cx.notify();
                                        },
                                    )))
                                    .child(primary("form-save", "Save").on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.submit_form();
                                            cx.notify();
                                        },
                                    ))),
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
                            field.value = value;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => app.fail(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn titlebar(&self, window: &Window) -> impl IntoElement {
        let controls = window.window_controls();
        let control = |id: &'static str, area: WindowControlArea, glyph: AnyElement| {
            div()
                .id(id)
                .w(px(40.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .window_control_area(area)
                .hover(move |s| {
                    s.bg(c(if area == WindowControlArea::Close {
                        theme::ERR
                    } else {
                        theme::SELECT
                    }))
                })
                .child(glyph)
        };
        let line = |from: (f32, f32), to: (f32, f32)| (from, to);
        div()
            .id("titlebar")
            .h(px(36.))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .bg(c(theme::PANEL))
            .border_b_1()
            .border_color(c(theme::BORDER))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |ev: &MouseDownEvent, window, _| {
                if ev.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .child(
                div()
                    .when(cfg!(target_os = "macos"), |d| d.pl(px(80.)))
                    .when(!cfg!(target_os = "macos"), |d| d.pl_4())
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c(theme::DIM))
                    .child("QuickDev"),
            )
            .when(!cfg!(target_os = "macos"), |d| {
                d.child(
                    div()
                        .h_full()
                        .flex()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .when(controls.minimize, |d| {
                            d.child(
                                control(
                                    "win-min",
                                    WindowControlArea::Min,
                                    glyph(vec![line((0., 5.), (10., 5.))]),
                                )
                                .on_click(|_, window, _| window.minimize_window()),
                            )
                        })
                        .when(controls.maximize, |d| {
                            d.child(
                                control(
                                    "win-max",
                                    WindowControlArea::Max,
                                    glyph(vec![
                                        line((0., 0.), (10., 0.)),
                                        line((10., 0.), (10., 10.)),
                                        line((10., 10.), (0., 10.)),
                                        line((0., 10.), (0., 0.)),
                                    ]),
                                )
                                .on_click(|_, window, _| window.zoom_window()),
                            )
                        })
                        .child(
                            control(
                                "win-close",
                                WindowControlArea::Close,
                                glyph(vec![line((0., 0.), (10., 10.)), line((10., 0.), (0., 10.))]),
                            )
                            .on_click(|_, window, _| window.remove_window()),
                        ),
                )
            })
    }
}

/// A 10×10 line icon for the window controls, drawn so it matches the UI's
/// stroke weight on every platform.
fn glyph(lines: Vec<((f32, f32), (f32, f32))>) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            for ((x1, y1), (x2, y2)) in &lines {
                let at = |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
                let mut builder = PathBuilder::stroke(px(1.2));
                builder.move_to(at(*x1, *y1));
                builder.line_to(at(*x2, *y2));
                if let Ok(path) = builder.build() {
                    window.paint_path(path, c(theme::TEXT));
                }
            }
        },
    )
    .w(px(10.))
    .h(px(10.))
    .into_any_element()
}
