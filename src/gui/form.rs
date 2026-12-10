#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormKind {
    Project,
    Terminal,
    App,
}

pub struct Field {
    pub label: &'static str,
    pub hint: &'static str,
    pub value: String,
}

pub struct Form {
    pub kind: FormKind,
    pub title: &'static str,
    pub fields: Vec<Field>,
    pub active: usize,
}

fn field(label: &'static str, hint: &'static str, value: &str) -> Field {
    Field {
        label,
        hint,
        value: value.to_string(),
    }
}

impl Form {
    pub fn add_project(default_dir: &str) -> Self {
        Self {
            kind: FormKind::Project,
            title: "Register project",
            fields: vec![
                field("Directory", "/path/to/project", default_dir),
                field("Copy setup from", "registered project name (optional)", ""),
            ],
            active: 0,
        }
    }

    pub fn add_terminal() -> Self {
        Self {
            kind: FormKind::Terminal,
            title: "Add terminal",
            fields: vec![
                field("Name", "tab title", ""),
                field("Path", "relative to the project (. for root)", "."),
                field("Command", "startup command (optional)", ""),
                field("Emulator", "ghostty, kitty, … (optional)", ""),
            ],
            active: 0,
        }
    }

    pub fn add_app() -> Self {
        Self {
            kind: FormKind::App,
            title: "Add application",
            fields: vec![
                field("Name", "display name", ""),
                field("Path", "app path or command on PATH", ""),
                field(
                    "Arguments",
                    "e.g. {root} to open the project (optional)",
                    "",
                ),
            ],
            active: 0,
        }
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
