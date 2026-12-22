//! Non-interactive project operations behind the desktop UI.
//!
//! Each function mirrors the matching CLI command (`init`, `add`, `remove`,
//! `deregister`, `prune`, `config`, `launch`) and goes through the same config,
//! validation and launch code, so both front ends read and write the same files.

use crate::apps::discover_apps_unique_by_path;
use crate::capture::{detect_running_apps, detected_to_apps, merge_apps};
use crate::config::{
    forget, is_supported_emulator, load_global_config, load_project_config, project_status,
    prune_projects, record_launch, register_existing_project_config, remove_config_with,
    save_global_config, save_project_config, unique_project_name, ProjectStatus,
};
use crate::graph::ItemRef;
use crate::launch::{launch_project, plan_launch, LaunchResult};
use crate::models::{AppEntry, GlobalProjectEntry, ProjectConfig, ProjectEntry, TerminalEntry};
use crate::validate::{
    validate_app_entry, validate_config_file, validate_terminal_entry, ValidationReport,
};
use std::path::{Path, PathBuf};

const CONFIG_FILE: &str = ".quickdev.toml";

/// A registered project plus whatever could be read of its config.
#[derive(Debug, Clone)]
pub struct ProjectView {
    pub status: ProjectStatus,
    pub config: Option<ProjectConfig>,
    pub load_error: Option<String>,
}

impl ProjectView {
    pub fn root(&self) -> PathBuf {
        PathBuf::from(&self.status.path)
    }

    pub fn config_path(&self) -> PathBuf {
        self.root().join(CONFIG_FILE)
    }
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub emulator: Option<String>,
    pub projects: Vec<ProjectView>,
}

/// Registered projects, most recently launched first, each with its config loaded.
pub fn load_snapshot(global_path: &Path) -> Result<Snapshot, String> {
    let global = load_global_config(global_path)?;
    let projects = crate::config::projects_by_recency(&global)
        .into_iter()
        .map(|entry| {
            let status = project_status(entry);
            let (config, load_error) = if status.config_exists {
                match load_project_config(&Path::new(&entry.path).join(CONFIG_FILE)) {
                    Ok(config) => (Some(config), None),
                    Err(e) => (None, Some(e)),
                }
            } else {
                (None, None)
            };
            ProjectView {
                status,
                config,
                load_error,
            }
        })
        .collect();
    Ok(Snapshot {
        emulator: global.emulator,
        projects,
    })
}

/// Registers `dir` as a project, like `quickdev init [--from template]`.
/// Returns the registered name.
pub fn init_project(global_path: &Path, dir: &Path, from: Option<&str>) -> Result<String, String> {
    // The CLI registers its absolute working directory. A relative path here
    // would resolve against wherever the GUI was started, so require an
    // absolute one, and drop `.` parts and trailing separators so the same
    // folder is never registered twice under different spellings.
    if !dir.is_absolute() {
        return Err(format!("{} is not an absolute path", dir.display()));
    }
    let dir: PathBuf = dir.components().collect();
    let dir = dir.as_path();
    if !dir.is_dir() {
        return Err(format!("{} is not a directory", dir.display()));
    }
    let config_path = dir.join(CONFIG_FILE);
    let mut global = load_global_config(global_path)?;
    let dir_str = dir.to_string_lossy().to_string();
    let indexed = global.projects.iter().any(|p| p.path == dir_str);

    if config_path.exists() && indexed {
        return Err(format!(
            "{CONFIG_FILE} already exists and is registered in {}",
            dir.display()
        ));
    }
    if !config_path.exists() {
        forget(&config_path);
    }
    if config_path.exists() {
        let name = register_existing_project_config(&config_path, dir_str, &mut global)?;
        save_global_config(global_path, &global)?;
        return Ok(name);
    }

    let dir_name = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "project".to_string());
    let name = unique_project_name(&dir_name, &global);
    let mut template_path = None;
    let (terminals, applications) = match from {
        Some(source) => {
            let entry = global
                .projects
                .iter()
                .find(|p| p.name == source)
                .ok_or_else(|| format!("source project '{source}' not found in global index"))?;
            let source_path = PathBuf::from(&entry.path).join(CONFIG_FILE);
            let source = load_project_config(&source_path)?;
            template_path = Some(source_path);
            (source.terminals, source.applications)
        }
        None => (vec![], vec![]),
    };
    let config = ProjectConfig {
        project: ProjectEntry { name: name.clone() },
        terminals,
        applications,
    };
    match template_path {
        Some(template) => {
            crate::config::save_project_config_from(&config_path, &config, &template)?
        }
        None => save_project_config(&config_path, &config)?,
    }
    global.projects.push(GlobalProjectEntry {
        name: name.clone(),
        path: dir_str,
        last_launched: None,
    });
    if let Err(e) = save_global_config(global_path, &global) {
        let _ = std::fs::remove_file(&config_path);
        return Err(e);
    }
    Ok(name)
}

pub fn add_terminal(config_path: &Path, root: &Path, entry: TerminalEntry) -> Result<(), String> {
    let mut config = load_project_config(config_path)?;
    if config.terminals.iter().any(|t| t.name == entry.name) {
        return Err(format!("terminal '{}' already exists", entry.name));
    }
    validate_terminal_entry(&entry, root)?;
    config.terminals.push(entry);
    save_project_config(config_path, &config)
}

pub fn add_app(config_path: &Path, entry: AppEntry) -> Result<(), String> {
    let mut config = load_project_config(config_path)?;
    if config.applications.iter().any(|a| a.name == entry.name) {
        return Err(format!("application '{}' already exists", entry.name));
    }
    validate_app_entry(&entry)?;
    config.applications.push(entry);
    save_project_config(config_path, &config)
}

/// Running macOS apps that are installed and not yet in the project's config
/// (the candidates behind `quickdev capture`). Blocks on `osascript`.
pub fn capture_candidates(config_path: &Path) -> Result<Vec<AppEntry>, String> {
    if !cfg!(target_os = "macos") {
        return Err("capture is only supported on macOS".to_string());
    }
    let running = detect_running_apps()?;
    let candidates = detected_to_apps(&running, &discover_apps_unique_by_path());
    let config = load_project_config(config_path)?;
    Ok(merge_apps(&config.applications, &candidates))
}

/// Appends captured apps to the project's config, skipping any whose path was
/// added since they were detected. Returns how many were added.
pub fn add_captured(config_path: &Path, apps: Vec<AppEntry>) -> Result<usize, String> {
    let mut config = load_project_config(config_path)?;
    let fresh = merge_apps(&config.applications, &apps);
    let count = fresh.len();
    config.applications.extend(fresh);
    save_project_config(config_path, &config)?;
    Ok(count)
}

/// Replaces the terminal at `index` with `entry`, but only if it is still named
/// `expected` (see [`remove_item`]). The new name must not clash with another
/// terminal, and the entry is validated like a freshly added one.
pub fn edit_terminal(
    config_path: &Path,
    root: &Path,
    index: usize,
    expected: &str,
    entry: TerminalEntry,
) -> Result<(), String> {
    let mut config = load_project_config(config_path)?;
    if config.terminals.get(index).map(|t| t.name.as_str()) != Some(expected) {
        return Err(format!(
            "'{expected}' changed on disk; reload the project and try again"
        ));
    }
    if config
        .terminals
        .iter()
        .enumerate()
        .any(|(i, t)| i != index && t.name == entry.name)
    {
        return Err(format!("terminal '{}' already exists", entry.name));
    }
    validate_terminal_entry(&entry, root)?;
    config.terminals[index] = entry;
    save_project_config(config_path, &config)
}

/// Application counterpart of [`edit_terminal`].
pub fn edit_app(
    config_path: &Path,
    index: usize,
    expected: &str,
    entry: AppEntry,
) -> Result<(), String> {
    let mut config = load_project_config(config_path)?;
    if config.applications.get(index).map(|a| a.name.as_str()) != Some(expected) {
        return Err(format!(
            "'{expected}' changed on disk; reload the project and try again"
        ));
    }
    if config
        .applications
        .iter()
        .enumerate()
        .any(|(i, a)| i != index && a.name == entry.name)
    {
        return Err(format!("application '{}' already exists", entry.name));
    }
    validate_app_entry(&entry)?;
    config.applications[index] = entry;
    save_project_config(config_path, &config)
}

/// Removes the item at `item`, but only if it is still named `expected`: the
/// index comes from the config the UI loaded earlier, and the file may have
/// been edited since, shifting a different entry into that position.
pub fn remove_item(config_path: &Path, item: ItemRef, expected: &str) -> Result<String, String> {
    let mut config = load_project_config(config_path)?;
    let still_there = match item {
        ItemRef::Terminal(i) => config.terminals.get(i).map(|t| t.name == expected),
        ItemRef::App(i) => config.applications.get(i).map(|a| a.name == expected),
    };
    if still_there != Some(true) {
        return Err(format!(
            "'{expected}' changed on disk; reload the project and try again"
        ));
    }
    let name = match item {
        ItemRef::Terminal(i) => config.terminals.remove(i).name,
        ItemRef::App(i) => config.applications.remove(i).name,
    };
    save_project_config(config_path, &config)?;
    Ok(name)
}

pub fn deregister_project(global_path: &Path, root: &Path, delete: bool) -> Result<String, String> {
    let mut global = load_global_config(global_path)?;
    let root_str = root.to_string_lossy().to_string();
    let name = global
        .projects
        .iter()
        .find(|p| p.path == root_str)
        .map(|p| p.name.clone())
        .ok_or_else(|| "project not found in global index".to_string())?;
    global.projects.retain(|p| p.path != root_str);
    if delete {
        remove_config_with(&root.join(CONFIG_FILE), || {
            save_global_config(global_path, &global)
        })?;
    } else {
        save_global_config(global_path, &global)?;
    }
    Ok(name)
}

pub fn prune(global_path: &Path) -> Result<Vec<String>, String> {
    let mut global = load_global_config(global_path)?;
    let removed = prune_projects(&mut global);
    if !removed.is_empty() {
        save_global_config(global_path, &global)?;
    }
    Ok(removed)
}

/// `quickdev config set|unset emulator`.
pub fn set_emulator(global_path: &Path, emulator: Option<&str>) -> Result<(), String> {
    let mut global = load_global_config(global_path)?;
    match emulator {
        Some(value) => {
            if !is_supported_emulator(value) {
                return Err(format!("unsupported emulator {value:?}"));
            }
            global.emulator = Some(value.to_string());
        }
        None => global.emulator = None,
    }
    save_global_config(global_path, &global)
}

pub fn validate(view: &ProjectView) -> Option<ValidationReport> {
    view.config
        .as_ref()
        .map(|config| validate_config_file(&view.config_path(), config, &view.root()))
}

/// Keeps only the picked items, like the `launch` fzf picker. `None` keeps all.
pub fn select_items(config: &ProjectConfig, picked: Option<&[ItemRef]>) -> ProjectConfig {
    let Some(picked) = picked else {
        return config.clone();
    };
    ProjectConfig {
        project: config.project.clone(),
        terminals: config
            .terminals
            .iter()
            .enumerate()
            .filter(|(i, _)| picked.contains(&ItemRef::Terminal(*i)))
            .map(|(_, t)| t.clone())
            .collect(),
        applications: config
            .applications
            .iter()
            .enumerate()
            .filter(|(i, _)| picked.contains(&ItemRef::App(*i)))
            .map(|(_, a)| a.clone())
            .collect(),
    }
}

pub fn config_changed(view: &ProjectView) -> bool {
    let Some(shown) = &view.config else {
        return false;
    };
    match load_project_config(&view.config_path()) {
        Ok(disk) => {
            disk.project.name != shown.project.name
                || disk.terminals != shown.terminals
                || disk.applications != shown.applications
        }
        Err(_) => true,
    }
}

pub struct Launched {
    pub results: Vec<LaunchResult>,
    pub warning: Option<String>,
}

/// `quickdev launch`, or `--dry-run` when `dry_run`. A real launch stamps the
/// project as launched when at least one item started.
pub fn launch(
    global_path: &Path,
    view: &ProjectView,
    picked: Option<&[ItemRef]>,
    dry_run: bool,
) -> Result<Launched, String> {
    let config = view
        .config
        .as_ref()
        .ok_or_else(|| "project config could not be loaded".to_string())?;
    let config = select_items(config, picked);
    if config.terminals.is_empty() && config.applications.is_empty() {
        return Err("no terminals or applications configured".to_string());
    }
    let root = view.root();
    if dry_run {
        return Ok(Launched {
            results: plan_launch(&config, &root),
            warning: None,
        });
    }
    let emulator = load_global_config(global_path)?.emulator;
    let results = launch_project(&config, &root, emulator.as_deref());
    let warning = results
        .iter()
        .any(|r| r.success)
        .then(|| record_launch(global_path, &root).err())
        .flatten()
        .map(|e| format!("launched, but the launch time was not saved: {e}"));
    Ok(Launched { results, warning })
}
