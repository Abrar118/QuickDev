use quickdev::graph::ItemRef;
use quickdev::models::{AppEntry, TerminalEntry};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormKind {
    Project,
    Terminal,
    App,
}

/// What a field's Browse button asks the system file picker for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Browse {
    /// Any directory; stored as an absolute path.
    Directory,
    /// A directory inside the selected project; stored relative to its root.
    ProjectDirectory,
    /// An executable or app bundle; stored as an absolute path.
    Application,
}

pub struct Field {
    pub label: &'static str,
    pub hint: &'static str,
    pub value: String,
    pub browse: Option<Browse>,
    pub choices: Option<Vec<String>>,
    pub cursor: usize,
    pub anchor: usize,
    pub marked: Option<Range<usize>>,
}

#[derive(Clone, Copy)]
pub enum Motion {
    Left,
    Right,
    Home,
    End,
}

impl Field {
    pub fn set(&mut self, value: impl Into<String>) {
        self.value = value.into();
        self.cursor = self.value.len();
        self.anchor = self.cursor;
        self.marked = None;
    }

    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    pub fn selected(&self) -> &str {
        &self.value[self.selection()]
    }

    fn boundary(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.value.len());
        while !self.value.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    pub fn place(&mut self, offset: usize, extend: bool) {
        self.cursor = self.boundary(offset);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.place(range.start, false);
        self.place(range.end, true);
    }

    pub fn select_all(&mut self) {
        self.select(0..self.value.len());
    }

    fn previous(&self) -> usize {
        self.value[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next(&self) -> usize {
        self.value[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |c| self.cursor + c.len_utf8())
    }

    pub fn move_by(&mut self, motion: Motion, extend: bool) {
        let selection = self.selection();
        let collapse = !extend && !selection.is_empty();
        let target = match motion {
            Motion::Left if collapse => selection.start,
            Motion::Right if collapse => selection.end,
            Motion::Left => self.previous(),
            Motion::Right => self.next(),
            Motion::Home => 0,
            Motion::End => self.value.len(),
        };
        self.place(target, extend);
    }

    pub fn delete(&mut self, back: bool) {
        if self.selection().is_empty() {
            let target = if back { self.previous() } else { self.next() };
            self.place(target, true);
        }
        self.replace(None, "");
    }

    pub fn replace(&mut self, range: Option<Range<usize>>, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() && !text.is_empty() {
            return;
        }
        let range = range
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection());
        let start = self.boundary(range.start);
        let end = self.boundary(range.end).max(start);
        self.value.replace_range(start..end, &clean);
        self.cursor = start + clean.len();
        self.anchor = self.cursor;
        self.marked = None;
    }

    pub fn mark(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        let start = self.boundary(
            range
                .as_ref()
                .or(self.marked.as_ref())
                .map_or_else(|| self.selection().start, |r| r.start),
        );
        self.replace(range, text);
        let end = self.cursor;
        self.marked = (end > start).then_some(start..end);
        if let Some(selected) = selected {
            let base = self.utf16_offset(start);
            let from = self.byte_offset(base + selected.start).min(end);
            let to = self.byte_offset(base + selected.end).min(end);
            self.select(from..to);
        }
    }

    pub fn utf16_offset(&self, offset: usize) -> usize {
        self.value[..self.boundary(offset)].encode_utf16().count()
    }

    pub fn byte_offset(&self, offset: usize) -> usize {
        let mut units = 0;
        for (index, c) in self.value.char_indices() {
            if units >= offset {
                return index;
            }
            units += c.len_utf16();
        }
        self.value.len()
    }
}

pub fn matching_apps<'a>(apps: &'a [AppEntry], filter: &str) -> Vec<&'a AppEntry> {
    let filter = filter.trim().to_lowercase();
    apps.iter()
        .filter(|a| a.name.to_lowercase().contains(&filter))
        .collect()
}

pub struct Form {
    pub kind: FormKind,
    pub title: &'static str,
    pub fields: Vec<Field>,
    pub active: usize,
    /// Set when editing an existing item: its position and the name it had
    /// when loaded, so a stale edit is refused instead of hitting another entry.
    pub editing: Option<(ItemRef, String)>,
    pub error: Option<String>,
    pub picker: Option<Field>,
    pub open: bool,
}

fn field(label: &'static str, hint: &'static str, value: &str) -> Field {
    Field {
        label,
        hint,
        value: value.to_string(),
        browse: None,
        choices: None,
        cursor: value.len(),
        anchor: value.len(),
        marked: None,
    }
}

pub fn filter_field() -> Field {
    field("Filter", "type to filter by name", "")
}

fn choice(mut f: Field, choices: Vec<String>) -> Field {
    f.choices = Some(choices);
    f
}

fn browsable(mut f: Field, browse: Browse) -> Field {
    f.browse = Some(browse);
    f
}

impl Form {
    pub fn add_project(default_dir: &str, projects: Vec<String>) -> Self {
        Self {
            kind: FormKind::Project,
            title: "Register project",
            fields: vec![
                browsable(
                    field("Directory", "/path/to/project", default_dir),
                    Browse::Directory,
                ),
                choice(field("Copy setup from", "None", ""), projects),
            ],
            active: 0,
            editing: None,
            error: None,
            picker: None,
            open: false,
        }
    }

    pub fn add_terminal() -> Self {
        Self {
            kind: FormKind::Terminal,
            title: "Add terminal",
            fields: vec![
                field("Name", "tab title", ""),
                browsable(
                    field("Path", "relative to the project (. for root)", "."),
                    Browse::ProjectDirectory,
                ),
                field("Command", "startup command (optional)", ""),
                field("Emulator", "ghostty, kitty, … (optional)", ""),
            ],
            active: 0,
            editing: None,
            error: None,
            picker: None,
            open: false,
        }
    }

    pub fn add_app() -> Self {
        Self {
            kind: FormKind::App,
            title: "Add application",
            fields: vec![
                field("Name", "display name", ""),
                browsable(
                    field("Path", "app path or command on PATH", ""),
                    Browse::Application,
                ),
                field(
                    "Arguments",
                    "e.g. {root} to open the project (optional)",
                    "",
                ),
            ],
            active: 0,
            editing: None,
            error: None,
            picker: None,
            open: false,
        }
    }

    pub fn edit_terminal(index: usize, t: &TerminalEntry) -> Self {
        let mut form = Self::add_terminal();
        form.title = "Edit terminal";
        form.fields[0].set(t.name.clone());
        form.fields[1].set(t.path.clone());
        form.fields[2].set(t.command.clone().unwrap_or_default());
        form.fields[3].set(t.emulator.clone().unwrap_or_default());
        form.editing = Some((ItemRef::Terminal(index), t.name.clone()));
        form
    }

    pub fn edit_app(index: usize, a: &AppEntry) -> Self {
        let mut form = Self::add_app();
        form.title = "Edit application";
        form.use_app(a);
        form.editing = Some((ItemRef::App(index), a.name.clone()));
        form
    }

    pub fn use_app(&mut self, a: &AppEntry) {
        self.fields[0].set(a.name.clone());
        self.fields[1].set(a.path.clone());
        self.fields[2].set(shell_words::join(a.args.as_deref().unwrap_or_default()));
        self.picker = None;
        self.error = None;
    }

    pub fn focused(&self) -> Option<&Field> {
        self.picker
            .as_ref()
            .or_else(|| Some(&self.fields[self.active]).filter(|f| f.choices.is_none()))
    }

    pub fn focused_mut(&mut self) -> Option<&mut Field> {
        match self.picker.as_mut() {
            Some(filter) => Some(filter),
            None => Some(&mut self.fields[self.active]).filter(|f| f.choices.is_none()),
        }
    }

    pub fn cycle(&mut self, back: bool) {
        let field = &mut self.fields[self.active];
        let Some(choices) = &field.choices else {
            return;
        };
        let n = choices.len() + 1;
        let at = choices
            .iter()
            .position(|c| *c == field.value)
            .map_or(0, |i| i + 1);
        let at = if back { (at + n - 1) % n } else { (at + 1) % n };
        let value = if at == 0 {
            String::new()
        } else {
            choices[at - 1].clone()
        };
        field.set(value);
    }

    pub fn value(&self, index: usize) -> &str {
        self.fields[index].value.trim()
    }

    pub fn optional(&self, index: usize) -> Option<String> {
        let v = self.value(index);
        (!v.is_empty()).then(|| v.to_string())
    }

    pub fn next(&mut self, back: bool) {
        let n = self.fields.len();
        self.active = if back {
            (self.active + n - 1) % n
        } else {
            (self.active + 1) % n
        };
        self.open = false;
    }
}

/// Converts a picked path into the value a field stores.
pub fn browsed_value(
    kind: Browse,
    picked: &std::path::Path,
    project_root: Option<&std::path::Path>,
) -> Result<String, String> {
    match kind {
        Browse::Directory | Browse::Application => Ok(picked.to_string_lossy().to_string()),
        Browse::ProjectDirectory => {
            let root = project_root.ok_or("select a project first")?;
            let relative = picked
                .strip_prefix(root)
                .map_err(|_| format!("choose a folder inside {}", root.display()))?;
            let text = relative.to_string_lossy().to_string();
            Ok(if text.is_empty() {
                ".".to_string()
            } else {
                format!("./{text}")
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn project_directory_is_stored_relative_to_the_root() {
        let root = Path::new("/work/shop");
        let rel = |p: &str| browsed_value(Browse::ProjectDirectory, Path::new(p), Some(root));
        assert_eq!(rel("/work/shop").unwrap(), ".");
        assert_eq!(rel("/work/shop/web").unwrap(), "./web");
        assert!(rel("/work/other").is_err());
        assert!(browsed_value(Browse::ProjectDirectory, root, None).is_err());
        assert_eq!(
            browsed_value(Browse::Directory, Path::new("/x/y"), None).unwrap(),
            "/x/y"
        );
    }

    fn text(value: &str) -> Field {
        let mut f = filter_field();
        f.set(value);
        f
    }

    #[test]
    fn cursor_and_selection_step_over_multi_byte_characters() {
        let mut f = text("aé😀b");
        f.move_by(Motion::Left, false);
        f.move_by(Motion::Left, true);
        assert_eq!(f.selected(), "😀");
        f.move_by(Motion::Left, true);
        assert_eq!(f.selected(), "é😀");
        f.move_by(Motion::Right, false);
        assert_eq!((f.cursor, f.selected()), (7, ""));
        f.delete(true);
        assert_eq!(f.value, "aéb");
        f.move_by(Motion::Home, false);
        f.delete(true);
        f.delete(false);
        assert_eq!(f.value, "éb");
        f.move_by(Motion::End, true);
        f.replace(None, "ñ\n!");
        assert_eq!((f.value.as_str(), f.cursor), ("ñ!", 3));
        f.select_all();
        f.replace(None, "\u{1b}");
        assert_eq!(f.value, "ñ!");
        f.place(1, false);
        assert_eq!(f.cursor, 0);
    }

    #[test]
    fn composed_text_is_marked_and_replaced_using_utf16_offsets() {
        let mut f = text("😀x");
        assert_eq!((f.utf16_offset(4), f.byte_offset(2)), (2, 4));
        f.move_by(Motion::Left, false);
        f.mark(None, "に", None);
        assert_eq!((f.value.as_str(), f.marked.clone()), ("😀にx", Some(4..7)));
        f.mark(None, "日本", Some(1..1));
        assert_eq!((f.value.as_str(), f.cursor), ("😀日本x", 7));
        f.replace(None, "日本語");
        assert_eq!((f.value.as_str(), f.marked.clone()), ("😀日本語x", None));
    }

    #[test]
    fn choosing_an_installed_app_fills_the_app_form() {
        let apps = [
            AppEntry {
                name: "Zed".into(),
                path: "flatpak".into(),
                args: Some(vec!["run".into(), "dev.zed.Zed".into()]),
            },
            AppEntry {
                name: "Files".into(),
                path: "nautilus".into(),
                args: None,
            },
        ];
        let found = matching_apps(&apps, "ze");
        assert_eq!(found.len(), 1);
        let mut form = Form::add_app();
        form.picker = Some(filter_field());
        form.use_app(found[0]);
        assert_eq!(
            [form.value(0), form.value(1), form.value(2)],
            ["Zed", "flatpak", "run dev.zed.Zed"]
        );
        assert!(form.picker.is_none());
    }

    #[test]
    fn copy_setup_choice_cycles_through_projects_and_none() {
        let mut form = Form::add_project("/x", vec!["a".into(), "b".into()]);
        form.next(false);
        assert!(form.focused().is_none());
        for expected in ["a", "b", ""] {
            form.cycle(false);
            assert_eq!(form.value(1), expected);
        }
        form.cycle(true);
        assert_eq!(form.value(1), "b");
    }
}
