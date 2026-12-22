use quickdev::graph::ItemRef;
use quickdev::models::{AppEntry, TerminalEntry};
use quickdev::workspace::*;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

fn setup() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let global = dir.path().join("config.toml");
    (dir, global)
}

fn project_dir(parent: &TempDir, name: &str) -> PathBuf {
    let p = parent.path().join(name);
    fs::create_dir_all(&p).unwrap();
    p
}

fn term(name: &str, path: &str) -> TerminalEntry {
    TerminalEntry {
        name: name.into(),
        path: path.into(),
        command: Some("echo hi".into()),
        emulator: None,
    }
}

#[test]
fn init_registers_a_project_and_refuses_a_second_time() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "alpha");
    assert_eq!(init_project(&global, &p, None).unwrap(), "alpha");
    assert!(p.join(".quickdev.toml").exists());
    assert!(init_project(&global, &p, None)
        .unwrap_err()
        .contains("already"));

    let snap = load_snapshot(&global).unwrap();
    assert_eq!(snap.projects.len(), 1);
    assert!(snap.projects[0].status.is_healthy());
    assert_eq!(
        snap.projects[0].config.as_ref().unwrap().project.name,
        "alpha"
    );
}

#[test]
fn init_from_template_copies_items_and_dedupes_names() {
    let (dir, global) = setup();
    let a = project_dir(&dir, "same");
    init_project(&global, &a, None).unwrap();
    add_terminal(&a.join(".quickdev.toml"), &a, term("api", ".")).unwrap();

    let sub = project_dir(&dir, "nested");
    let b = sub.join("same");
    fs::create_dir_all(&b).unwrap();
    let name = init_project(&global, &b, Some("same")).unwrap();
    assert_eq!(name, "same-2");
    let snap = load_snapshot(&global).unwrap();
    let copied = snap
        .projects
        .iter()
        .find(|p| p.status.name == "same-2")
        .unwrap();
    assert_eq!(copied.config.as_ref().unwrap().terminals[0].name, "api");
    assert!(init_project(&global, &project_dir(&dir, "c"), Some("nope")).is_err());
}

#[test]
fn add_and_remove_items_enforce_cli_rules() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "beta");
    init_project(&global, &p, None).unwrap();
    let cfg = p.join(".quickdev.toml");

    add_terminal(&cfg, &p, term("api", ".")).unwrap();
    assert!(add_terminal(&cfg, &p, term("api", "."))
        .unwrap_err()
        .contains("already exists"));
    assert!(add_terminal(&cfg, &p, term("../escape", "../..")).is_err());
    add_app(
        &cfg,
        AppEntry {
            name: "Code".into(),
            path: "code".into(),
            args: Some(vec![".".into()]),
        },
    )
    .unwrap();

    assert_eq!(
        remove_item(&cfg, ItemRef::Terminal(0), "api").unwrap(),
        "api"
    );
    assert_eq!(remove_item(&cfg, ItemRef::App(0), "Code").unwrap(), "Code");
    assert!(remove_item(&cfg, ItemRef::App(0), "Code").is_err());
}

#[test]
fn deregister_keeps_or_deletes_the_config() {
    let (dir, global) = setup();
    let a = project_dir(&dir, "keep");
    let b = project_dir(&dir, "drop");
    init_project(&global, &a, None).unwrap();
    init_project(&global, &b, None).unwrap();

    assert_eq!(deregister_project(&global, &a, false).unwrap(), "keep");
    assert!(a.join(".quickdev.toml").exists());
    assert_eq!(deregister_project(&global, &b, true).unwrap(), "drop");
    assert!(!b.join(".quickdev.toml").exists());
    assert!(deregister_project(&global, &a, false).is_err());
    assert!(load_snapshot(&global).unwrap().projects.is_empty());
}

#[test]
fn prune_removes_only_unhealthy_projects() {
    let (dir, global) = setup();
    let ok = project_dir(&dir, "ok");
    let gone = project_dir(&dir, "gone");
    init_project(&global, &ok, None).unwrap();
    init_project(&global, &gone, None).unwrap();
    fs::remove_dir_all(&gone).unwrap();

    assert_eq!(prune(&global).unwrap(), vec!["gone".to_string()]);
    assert!(prune(&global).unwrap().is_empty());
    assert_eq!(load_snapshot(&global).unwrap().projects.len(), 1);
}

#[test]
fn emulator_setting_round_trips_and_rejects_unknown() {
    let (_dir, global) = setup();
    set_emulator(&global, Some("kitty")).unwrap();
    assert_eq!(
        load_snapshot(&global).unwrap().emulator.as_deref(),
        Some("kitty")
    );
    assert!(set_emulator(&global, Some("nonsense")).is_err());
    set_emulator(&global, None).unwrap();
    assert_eq!(load_snapshot(&global).unwrap().emulator, None);
}

#[test]
fn dry_run_launch_plans_only_the_picked_items_and_does_not_stamp() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "gamma");
    init_project(&global, &p, None).unwrap();
    let cfg = p.join(".quickdev.toml");
    add_terminal(&cfg, &p, term("one", ".")).unwrap();
    add_terminal(&cfg, &p, term("two", ".")).unwrap();

    let snap = load_snapshot(&global).unwrap();
    let view = &snap.projects[0];
    let plan = launch(&global, view, Some(&[ItemRef::Terminal(1)]), true).unwrap();
    assert_eq!(plan.results.len(), 1);
    assert_eq!(plan.results[0].label, "two");
    assert!(launch(&global, view, Some(&[]), true).is_err());
    assert_eq!(
        load_snapshot(&global).unwrap().projects[0]
            .status
            .last_launched,
        None
    );
}

#[test]
fn validate_reports_a_hand_broken_config() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "delta");
    init_project(&global, &p, None).unwrap();
    fs::write(
        p.join(".quickdev.toml"),
        "[project]\nname = \"delta\"\n[[applications]]\nname = \"Ghost\"\npath = \"/no/such/app\"\n",
    )
    .unwrap();
    let snap = load_snapshot(&global).unwrap();
    let report = validate(&snap.projects[0]).unwrap();
    assert!(report.is_ok());
    assert_eq!(report.warnings.len(), 1);
}

#[test]
fn unreadable_project_config_surfaces_a_load_error() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "eps");
    init_project(&global, &p, None).unwrap();
    fs::write(p.join(".quickdev.toml"), "not = [valid").unwrap();
    let snap = load_snapshot(&global).unwrap();
    assert!(snap.projects[0].config.is_none());
    assert!(snap.projects[0].load_error.is_some());
    assert!(validate(&snap.projects[0]).is_none());
}

#[test]
fn remove_refuses_an_item_that_moved_on_disk() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "shifted");
    init_project(&global, &p, None).unwrap();
    let cfg = p.join(".quickdev.toml");
    add_terminal(&cfg, &p, term("web", ".")).unwrap();
    add_terminal(&cfg, &p, term("api", ".")).unwrap();

    // The UI saw "web" at index 0, but the file now has "api" there.
    remove_item(&cfg, ItemRef::Terminal(0), "web").unwrap();
    assert!(remove_item(&cfg, ItemRef::Terminal(0), "web")
        .unwrap_err()
        .contains("changed on disk"));
    assert_eq!(
        remove_item(&cfg, ItemRef::Terminal(0), "api").unwrap(),
        "api"
    );
}

#[test]
fn init_requires_an_absolute_path_and_normalises_it() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "norm");
    assert!(
        init_project(&global, std::path::Path::new("relative/dir"), None)
            .unwrap_err()
            .contains("not an absolute path")
    );

    let spelled = p.join(".").join("");
    init_project(&global, &spelled, None).unwrap();
    let registered = quickdev::config::load_global_config(&global).unwrap();
    assert_eq!(registered.projects.len(), 1);
    assert_eq!(registered.projects[0].path, p.to_string_lossy());
    // Same folder, different spelling: already registered.
    assert!(init_project(&global, &p, None).is_err());
}

#[test]
fn edit_replaces_in_place_and_rejects_clashes_and_stale_names() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "edit");
    init_project(&global, &p, None).unwrap();
    let cfg = p.join(".quickdev.toml");
    add_terminal(&cfg, &p, term("web", ".")).unwrap();
    add_terminal(&cfg, &p, term("api", ".")).unwrap();

    let mut renamed = term("frontend", ".");
    renamed.command = Some("npm run dev".into());
    edit_terminal(&cfg, &p, 0, "web", renamed).unwrap();
    let saved = quickdev::config::load_project_config(&cfg).unwrap();
    assert_eq!(saved.terminals[0].name, "frontend");
    assert_eq!(saved.terminals[0].command.as_deref(), Some("npm run dev"));
    assert_eq!(saved.terminals[1].name, "api");

    assert!(edit_terminal(&cfg, &p, 0, "frontend", term("api", "."))
        .unwrap_err()
        .contains("already exists"));
    assert!(edit_terminal(&cfg, &p, 0, "web", term("x", "."))
        .unwrap_err()
        .contains("changed on disk"));
    assert!(edit_terminal(&cfg, &p, 1, "api", term("api", "../..")).is_err());
    // Keeping the same name is not a clash with itself.
    edit_terminal(&cfg, &p, 1, "api", term("api", ".")).unwrap();
}

#[test]
fn add_captured_appends_new_apps_and_skips_ones_already_listed() {
    let (_tmp, global) = setup();
    let dir = project_dir(&_tmp, "shop");
    init_project(&global, &dir, None).unwrap();
    let cfg = dir.join(".quickdev.toml");
    let app = |name: &str, path: &str| AppEntry {
        name: name.into(),
        path: path.into(),
        args: None,
    };

    assert_eq!(
        add_captured(&cfg, vec![app("Notes", "/Applications/Notes.app")]).unwrap(),
        1
    );
    // Same bundle again (trailing slash) plus a new one: only the new one lands.
    let added = add_captured(
        &cfg,
        vec![
            app("Notes", "/Applications/Notes.app/"),
            app("Mail", "/Applications/Mail.app"),
        ],
    )
    .unwrap();
    assert_eq!(added, 1);
    let names: Vec<_> = quickdev::config::load_project_config(&cfg)
        .unwrap()
        .applications
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(names, ["Notes", "Mail"]);
}

#[test]
fn a_deleted_config_can_be_registered_again_in_the_same_process() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "again");
    init_project(&global, &p, None).unwrap();
    deregister_project(&global, &p, true).unwrap();
    assert_eq!(init_project(&global, &p, None).unwrap(), "again");
    assert!(p.join(".quickdev.toml").exists());
}

#[cfg(unix)]
#[test]
fn launch_keeps_the_results_when_the_launch_time_cannot_be_saved() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "stamp");
    init_project(&global, &p, None).unwrap();
    add_app(
        &p.join(".quickdev.toml"),
        AppEntry {
            name: "noop".into(),
            path: "true".into(),
            args: None,
        },
    )
    .unwrap();
    let snap = load_snapshot(&global).unwrap();
    let lock = quickdev::config::lock_path_for(&global);
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();

    let launched = launch(&global, &snap.projects[0], None, false).unwrap();
    assert!(launched.results[0].success);
    assert!(launched.warning.unwrap().contains("not saved"));
}

#[test]
fn config_changed_notices_edits_made_after_loading() {
    let (dir, global) = setup();
    let p = project_dir(&dir, "drift");
    init_project(&global, &p, None).unwrap();
    let cfg = p.join(".quickdev.toml");
    let snap = load_snapshot(&global).unwrap();
    assert!(!config_changed(&snap.projects[0]));
    add_terminal(&cfg, &p, term("late", ".")).unwrap();
    assert!(config_changed(&snap.projects[0]));
    fs::write(&cfg, "not = [valid").unwrap();
    assert!(config_changed(&snap.projects[0]));
}
