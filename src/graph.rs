use crate::models::ProjectConfig;
use std::collections::HashMap;

pub const NODE_W: f32 = 200.0;
pub const NODE_H: f32 = 56.0;
const COL_GAP: f32 = 110.0;
const ROW_GAP: f32 = 22.0;
const MARGIN: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Project,
    Dir,
    Terminal,
    App,
}

/// Position of an item in its config list; what the canvas hands back when a
/// node is selected so the UI can launch or remove exactly that entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemRef {
    Terminal(usize),
    App(usize),
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: NodeKind,
    pub title: String,
    pub subtitle: String,
    pub x: f32,
    pub y: f32,
    pub item: Option<ItemRef>,
}

impl Node {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + NODE_W && py >= self.y && py <= self.y + NODE_H
    }

    pub fn right_anchor(&self) -> (f32, f32) {
        (self.x + NODE_W, self.y + NODE_H / 2.0)
    }

    pub fn left_anchor(&self) -> (f32, f32) {
        (self.x, self.y + NODE_H / 2.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub width: f32,
    pub height: f32,
}

impl Graph {
    /// Topmost node under a point in graph coordinates.
    pub fn hit(&self, px: f32, py: f32) -> Option<usize> {
        self.nodes.iter().rposition(|n| n.contains(px, py))
    }

    /// Every launchable item at or below `index`: the item itself for a
    /// terminal or app node, all items in its subtree for a project or directory.
    pub fn items_under(&self, index: usize) -> Vec<ItemRef> {
        let mut items = Vec::new();
        let mut stack = vec![index];
        while let Some(i) = stack.pop() {
            if let Some(item) = self.nodes[i].item {
                items.push(item);
            }
            stack.extend(self.edges.iter().filter(|e| e.from == i).map(|e| e.to));
        }
        items
    }
}

fn dir_key(path: &str) -> String {
    let trimmed = path.trim().trim_start_matches("./").trim_end_matches('/');
    if trimmed.is_empty() {
        ".".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Lays a project out as a left-to-right tree:
/// project → (working directory | application) → terminals.
///
/// Terminals sharing a working directory hang off one directory node, so the
/// canvas shows which tabs open in the same place.
pub fn build(config: &ProjectConfig) -> Graph {
    let mut dirs: Vec<String> = Vec::new();
    let mut dir_members: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, t) in config.terminals.iter().enumerate() {
        let key = dir_key(&t.path);
        if !dir_members.contains_key(&key) {
            dirs.push(key.clone());
        }
        dir_members.entry(key).or_default().push(i);
    }

    let col_x = |col: f32| MARGIN + col * (NODE_W + COL_GAP);
    let row_y = |row: f32| MARGIN + row * (NODE_H + ROW_GAP);

    let mut nodes = vec![Node {
        kind: NodeKind::Project,
        title: config.project.name.clone(),
        subtitle: format!(
            "{} · {}",
            plural(config.terminals.len(), "terminal"),
            plural(config.applications.len(), "app")
        ),
        x: col_x(0.0),
        y: 0.0,
        item: None,
    }];
    let mut edges = Vec::new();

    let mut terminal_row = 0.0_f32;
    let mut dir_rows: Vec<f32> = Vec::new();
    for dir in &dirs {
        let members = &dir_members[dir];
        let first = terminal_row;
        let dir_idx = nodes.len();
        nodes.push(Node {
            kind: NodeKind::Dir,
            title: dir.clone(),
            subtitle: "working directory".to_string(),
            x: col_x(1.0),
            y: 0.0,
            item: None,
        });
        edges.push(Edge {
            from: 0,
            to: dir_idx,
        });
        for &ti in members {
            let t = &config.terminals[ti];
            let t_idx = nodes.len();
            nodes.push(Node {
                kind: NodeKind::Terminal,
                title: t.name.clone(),
                subtitle: t.command.clone().unwrap_or_else(|| "shell".to_string()),
                x: col_x(2.0),
                y: row_y(terminal_row),
                item: Some(ItemRef::Terminal(ti)),
            });
            edges.push(Edge {
                from: dir_idx,
                to: t_idx,
            });
            terminal_row += 1.0;
        }
        let mid = (first + terminal_row - 1.0) / 2.0;
        nodes[dir_idx].y = row_y(mid);
        dir_rows.push(mid);
    }

    let mut app_row = dir_rows.iter().cloned().fold(-1.0_f32, f32::max) + 1.0;
    if dirs.is_empty() {
        app_row = 0.0;
    }
    for (ai, a) in config.applications.iter().enumerate() {
        let idx = nodes.len();
        let args = a
            .args
            .as_ref()
            .filter(|args| !args.is_empty())
            .map(|args| args.join(" "))
            .unwrap_or_else(|| a.path.clone());
        nodes.push(Node {
            kind: NodeKind::App,
            title: a.name.clone(),
            subtitle: args,
            x: col_x(1.0),
            y: row_y(app_row),
            item: Some(ItemRef::App(ai)),
        });
        edges.push(Edge { from: 0, to: idx });
        app_row += 1.0;
    }

    let rows = terminal_row.max(app_row).max(1.0);
    nodes[0].y = row_y((rows - 1.0) / 2.0);

    let width = col_x(2.0) + NODE_W + MARGIN;
    let height = row_y(rows - 1.0) + NODE_H + MARGIN;
    Graph {
        nodes,
        edges,
        width,
        height,
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}
