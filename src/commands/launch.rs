use crate::adapters::{command_exists, resolve_kitty};
use crate::commands::shared::{build_item_display_list, selected_items};
use crate::config::{
    find_project_config, global_config_path, launch_names, load_global_config, load_groups,
    load_project_config, record_launch, resolve_project_config, save_global_config, Groups,
};
use crate::fzf::{self, sanitize_row};
use crate::launch::{launch_project, plan_launch, render_results};
use crate::models::{GlobalConfig, ProjectConfig};
use crate::terminal_app::{
    prompt_to_enable_terminal_tabbing, read_tabbing_preference, PromptOutcome, TabbingPreference,
};
use crate::ui;
use anstream::{eprintln, print};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process;

pub(crate) fn cmd_launch(
    project: Option<String>,
    mut names: Vec<String>,
    all: bool,
    dry_run: bool,
) -> Result<(), String> {
    let global_path = global_config_path()?;
    let mut global = load_global_config(&global_path)?;

    let (config_path, project_root) = match project {
        Some(name) => match global.projects.iter().find(|p| p.name == name) {
            Some(entry) => {
                let root = PathBuf::from(&entry.path);
                (root.join(".quickdev.toml"), root)
            }
            None => {
                let located = current_project_with_item(&name, &global)?;
                names.insert(0, name);
                located
            }
        },
        None => {
            let cwd = std::env::current_dir()
                .map_err(|e| format!("cannot read current directory: {e}"))?;
            resolve_project_config(&cwd)?
        }
    };
    let config = load_project_config(&config_path)?;

    if all && !names.is_empty() {
        return Err("--all cannot be combined with item names".to_string());
    }

    if config.terminals.is_empty() && config.applications.is_empty() {
        return Err("no terminals or applications configured".to_string());
    }

    let config = if !names.is_empty() {
        select_named(config, &load_groups(&config_path)?, &names)?
    } else if !all {
        let items = build_item_display_list(&config);
        if items.len() <= 1 {
            config
        } else {
            let picked = fzf::fzf_select_multi_indexed(
                &items,
                "Select items to launch (TAB to toggle, ENTER to confirm):",
            )?;
            let (terminals, apps) = selected_items(&config, &picked);
            ProjectConfig {
                project: config.project,
                terminals: config
                    .terminals
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| terminals.contains(i))
                    .map(|(_, t)| t)
                    .collect(),
                applications: config
                    .applications
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| apps.contains(i))
                    .map(|(_, a)| a)
                    .collect(),
            }
        }
    } else {
        config
    };

    if dry_run {
        let plan = plan_launch(&config, &project_root);
        let would = plan.iter().filter(|r| r.success).count();
        print!(
            "{}",
            render_results(
                &format!("Dry run — would launch {}", ui::count(would, "item")),
                &plan
            )
        );
        return Ok(());
    }

    if should_prompt_for_terminal_app_tabbing(&config, global.emulator.as_deref()) {
        match prompt_to_enable_terminal_tabbing(global.terminal_app_tabbing_prompt_declined) {
            PromptOutcome::Declined => {
                global.terminal_app_tabbing_prompt_declined = true;
                save_global_config(&global_path, &global)?;
            }
            PromptOutcome::WriteFailed(e) => eprintln!("{}", ui::warn(e)),
            PromptOutcome::Accepted | PromptOutcome::NoChange => {}
        }
    }

    let results = launch_project(&config, &project_root, global.emulator.as_deref());
    let success = results.iter().filter(|r| r.success).count();
    print!(
        "{}",
        render_results(
            &format!("Launched {success}/{}", ui::count(results.len(), "item")),
            &results
        )
    );

    // Best effort: failing to update the recency stamp must not turn a
    // successful launch into an error.
    if success > 0 {
        if let Err(e) = record_launch(&global_path, &project_root) {
            eprintln!("{}", ui::warn(format!("could not record launch time: {e}")));
        }
    }
    if success < results.len() {
        process::exit(1);
    }

    Ok(())
}

fn current_project_with_item(
    name: &str,
    global: &GlobalConfig,
) -> Result<(PathBuf, PathBuf), String> {
    let cwd = std::env::current_dir().map_err(|e| format!("cannot read current directory: {e}"))?;
    let projects = global.projects.iter().map(|p| p.name.as_str());
    let Ok((config_path, root)) = find_project_config(&cwd) else {
        return Err(ui::with_suggestion(
            format!("project '{name}' not found in global index"),
            ui::closest(name, projects),
        ));
    };
    let config = load_project_config(&config_path)?;
    let groups = load_groups(&config_path)?;
    let items = launch_names(&config, &groups);
    if items.contains(name) {
        return Ok((config_path, root));
    }
    Err(ui::with_suggestion(
        format!("no project, item or group named '{name}'"),
        ui::closest(name, projects.chain(items.iter().copied())),
    ))
}

fn select_named(
    config: ProjectConfig,
    groups: &Groups,
    names: &[String],
) -> Result<ProjectConfig, String> {
    let no_groups = Groups::new();
    let items = launch_names(&config, &no_groups);
    let mut wanted = BTreeSet::new();
    for name in names {
        let is_item = items.contains(name.as_str());
        if is_item {
            wanted.insert(name.clone());
        }
        match groups.get(name) {
            Some(members) => {
                for member in members {
                    if !items.contains(member.as_str()) {
                        return Err(ui::with_suggestion(
                            format!(
                                "group '{}' names no item '{}'",
                                sanitize_row(name),
                                sanitize_row(member)
                            ),
                            ui::closest(member, items.iter().copied()),
                        ));
                    }
                    wanted.insert(member.clone());
                }
            }
            None if !is_item => {
                return Err(ui::with_suggestion(
                    format!("no item or group named '{name}'"),
                    ui::closest(name, launch_names(&config, groups)),
                ));
            }
            None => {}
        }
    }
    if wanted.is_empty() {
        return Err("the named groups contain no items".to_string());
    }
    let ProjectConfig {
        project,
        mut terminals,
        mut applications,
    } = config;
    terminals.retain(|t| wanted.contains(&t.name));
    applications.retain(|a| wanted.contains(&a.name));
    Ok(ProjectConfig {
        project,
        terminals,
        applications,
    })
}

fn should_prompt_for_terminal_app_tabbing(
    config: &ProjectConfig,
    global_emulator: Option<&str>,
) -> bool {
    if config.terminals.len() <= 1 || read_tabbing_preference() == Some(TabbingPreference::Always) {
        return false;
    }

    config.terminals.iter().any(|terminal| {
        let effective = terminal.emulator.as_deref().or(global_emulator);
        // Only prompt when Terminal.app is what will actually open. Auto-detect
        // reaches it last: kitty and Ghostty are both preferred when installed,
        // so their presence means the prompt would be about an unused emulator.
        matches!(effective, Some("terminal"))
            || (effective.is_none() && resolve_kitty().is_none() && !command_exists("ghostty"))
    })
}
