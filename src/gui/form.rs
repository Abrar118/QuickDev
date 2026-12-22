use quickdev::graph::ItemRef;
use quickdev::models::{AppEntry, TerminalEntry};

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
}

fn field(label: &'static str, hint: &'static str, value: &str) -> Field {
    Field {
        label,
        hint,
        value: value.to_string(),
        browse: None,
    }
}

fn browsable(mut f: Field, browse: Browse) -> Field {
    f.browse = Some(browse);
    f
}

impl Form {
    pub fn add_project(default_dir: &str) -> Self {
        Self {
            kind: FormKind::Project,
            title: "Register project",
            fields: vec![
                browsable(
                    field("Directory", "/path/to/project", default_dir),
                    Browse::Directory,
                ),
                field("Copy setup from", "registered project name (optional)", ""),
            ],
            active: 0,
            editing: None,
            error: None,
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
        }
    }

    pub fn edit_terminal(index: usize, t: &TerminalEntry) -> Self {
        let mut form = Self::add_terminal();
        form.title = "Edit terminal";
        form.fields[0].value = t.name.clone();
        form.fields[1].value = t.path.clone();
        form.fields[2].value = t.command.clone().unwrap_or_default();
        form.fields[3].value = t.emulator.clone().unwrap_or_default();
        form.editing = Some((ItemRef::Terminal(index), t.name.clone()));
        form
    }

    pub fn edit_app(index: usize, a: &AppEntry) -> Self {
        let mut form = Self::add_app();
        form.title = "Edit application";
        form.fields[0].value = a.name.clone();
        form.fields[1].value = a.path.clone();
        form.fields[2].value = shell_words::join(a.args.as_deref().unwrap_or_default());
        form.editing = Some((ItemRef::App(index), a.name.clone()));
        form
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
    }

    pub fn push(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        self.fields[self.active].value.push_str(&clean);
    }

    pub fn backspace(&mut self) {
        self.fields[self.active].value.pop();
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
}
