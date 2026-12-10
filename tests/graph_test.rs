use quickdev::graph::{build, Edge, ItemRef, NodeKind, NODE_H, NODE_W};
use quickdev::models::{AppEntry, ProjectConfig, ProjectEntry, TerminalEntry};

fn term(name: &str, path: &str, command: Option<&str>) -> TerminalEntry {
    TerminalEntry {
        name: name.into(),
        path: path.into(),
        command: command.map(Into::into),
        emulator: None,
    }
}

fn config(terminals: Vec<TerminalEntry>, apps: Vec<AppEntry>) -> ProjectConfig {
    ProjectConfig {
        project: ProjectEntry {
            name: "demo".into(),
        },
        terminals,
        applications: apps,
    }
}

fn app(name: &str) -> AppEntry {
    AppEntry {
        name: name.into(),
        path: "code".into(),
        args: Some(vec![".".into()]),
    }
}

#[test]
fn empty_project_is_a_single_root_node() {
    let g = build(&config(vec![], vec![]));
    assert_eq!(g.nodes.len(), 1);
    assert_eq!(g.nodes[0].kind, NodeKind::Project);
    assert!(g.edges.is_empty());
    assert_eq!(g.nodes[0].subtitle, "0 terminals · 0 apps");
}

#[test]
fn terminals_sharing_a_directory_share_one_dir_node() {
    let g = build(&config(
        vec![
            term("api", ".", Some("npm run dev")),
            term("logs", "./", None),
            term("web", "./web", None),
        ],
        vec![],
    ));
    let dirs: Vec<_> = g.nodes.iter().filter(|n| n.kind == NodeKind::Dir).collect();
    assert_eq!(dirs.len(), 2);
    assert_eq!(dirs[0].title, ".");
    assert_eq!(dirs[1].title, "web");
    assert_eq!(
        g.nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Terminal)
            .count(),
        3
    );
    assert_eq!(g.edges.len(), 2 + 3);
}

#[test]
fn every_edge_points_at_an_existing_node_and_parents_are_leftward() {
    let g = build(&config(
        vec![term("a", ".", None), term("b", "x", None)],
        vec![app("Code"), app("Zed")],
    ));
    for Edge { from, to } in &g.edges {
        assert!(g.nodes[*from].x < g.nodes[*to].x);
    }
    let apps: Vec<_> = g.nodes.iter().filter(|n| n.kind == NodeKind::App).collect();
    assert_eq!(apps.len(), 2);
    assert!(g.edges.iter().filter(|e| e.from == 0).count() >= 4);
}

#[test]
fn nodes_in_the_same_column_never_overlap() {
    let g = build(&config(
        vec![
            term("a", ".", None),
            term("b", ".", None),
            term("c", "z", None),
        ],
        vec![app("Code"), app("Zed"), app("Cursor")],
    ));
    for (i, a) in g.nodes.iter().enumerate() {
        for b in g.nodes.iter().skip(i + 1) {
            if (a.x - b.x).abs() < 0.5 {
                assert!(
                    (a.y - b.y).abs() >= NODE_H,
                    "{} overlaps {}",
                    a.title,
                    b.title
                );
            }
        }
        assert!(a.x + NODE_W <= g.width && a.y + NODE_H <= g.height);
    }
}

#[test]
fn hit_testing_returns_the_item_under_the_point() {
    let g = build(&config(vec![term("a", ".", None)], vec![app("Code")]));
    let t = g
        .nodes
        .iter()
        .position(|n| n.kind == NodeKind::Terminal)
        .unwrap();
    let hit = g.hit(g.nodes[t].x + 5.0, g.nodes[t].y + 5.0).unwrap();
    assert_eq!(g.nodes[hit].item, Some(ItemRef::Terminal(0)));
    assert_eq!(g.hit(-50.0, -50.0), None);
}

#[test]
fn items_under_a_parent_cover_its_whole_subtree() {
    let g = build(&config(
        vec![term("api", ".", None), term("web", "web", None)],
        vec![app("Code")],
    ));
    let mut all = g.items_under(0);
    all.sort_by_key(|i| format!("{i:?}"));
    assert_eq!(
        all,
        vec![ItemRef::App(0), ItemRef::Terminal(0), ItemRef::Terminal(1)]
    );
    let web_dir = g.nodes.iter().position(|n| n.title == "web").unwrap();
    assert_eq!(g.items_under(web_dir), vec![ItemRef::Terminal(1)]);
    let code = g.nodes.iter().position(|n| n.title == "Code").unwrap();
    assert_eq!(g.items_under(code), vec![ItemRef::App(0)]);
}
