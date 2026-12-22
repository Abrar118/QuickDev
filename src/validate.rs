use crate::adapters::resolve_command;
use crate::config::{is_supported_emulator, json_string};
use crate::launch::{resolve_app_path, resolve_terminal_path, KNOWN_PLACEHOLDERS};
use crate::models::{AppEntry, ProjectConfig, TerminalEntry};
use std::collections::BTreeMap;
use std::path::Path;

/// Reject a display name QuickDev cannot round-trip.
///
/// Names identify entries in `add`/`remove`/`launch`, and appear in fzf pickers
/// one item per line. An empty name matches nothing; a name carrying a newline
/// or other control character would forge extra picker rows and break the
/// selection mapping. The interactive paths already refuse empty names — this
/// makes the direct `--name` flags agree with them.
fn validate_name(kind: &str, name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err(format!("{kind} name cannot be empty"));
    }
    if name.chars().any(char::is_control) {
        return Err(format!(
            "{kind} name cannot contain control characters or newlines"
        ));
    }
    Ok(())
}

/// Validate a terminal before it is written to a config, so `add` cannot persist
/// an entry that `validate` or `launch` would reject afterwards.
pub fn validate_terminal_entry(entry: &TerminalEntry, project_root: &Path) -> Result<(), String> {
    validate_name("terminal", &entry.name)?;
    if entry.path.trim().is_empty() {
        return Err("terminal path cannot be empty".to_string());
    }
    resolve_terminal_path(project_root, &entry.path)
        .map_err(|e| format!("invalid path '{}': {e}", entry.path))?;
    if let Some(emulator) = &entry.emulator {
        if !is_supported_emulator(emulator) {
            return Err(format!(
                "unsupported emulator '{emulator}' (supported: {})",
                crate::config::SUPPORTED_EMULATORS.join(", ")
            ));
        }
    }
    Ok(())
}

/// Validate an application before it is written to a config.
pub fn validate_app_entry(entry: &AppEntry) -> Result<(), String> {
    validate_name("application", &entry.name)?;
    if entry.path.trim().is_empty() {
        return Err("application path cannot be empty".to_string());
    }
    Ok(())
}

/// Whether an application target is launchable: a path on disk, or a bare
/// command name found on `PATH`.
///
/// Paths with a separator are resolved against the project root. Launch hands
/// bare names to `Command::new`, which resolves them through `PATH`. Checking
/// only `Path::exists` therefore warned about perfectly valid entries such as the
/// `flatpak` command in a Linux desktop file.
pub fn app_target_resolvable(path: &str, project_root: &Path) -> bool {
    let resolved = resolve_app_path(path, project_root);
    if resolved.contains(std::path::is_separator) {
        Path::new(&resolved).exists()
    } else {
        resolve_command(&resolved).is_some()
    }
}

/// Result of validating a project config: hard errors and softer warnings.
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    /// Machine-readable form for `validate --json`. `config_path` is `None`
    /// when no config was found to validate.
    pub fn to_json(&self, config_path: Option<&str>) -> String {
        let list = |items: &[String]| {
            let quoted: Vec<String> = items.iter().map(|i| json_string(i)).collect();
            format!("[{}]", quoted.join(", "))
        };
        format!(
            "{{\n  \"path\": {},\n  \"valid\": {},\n  \"errors\": {},\n  \"warnings\": {}\n}}",
            config_path.map_or_else(|| "null".to_string(), json_string),
            self.is_ok(),
            list(&self.errors),
            list(&self.warnings)
        )
    }
}

pub fn validate_project_config(config: &ProjectConfig, project_root: &Path) -> ValidationReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if config.project.name.trim().is_empty() {
        errors.push("project.name is empty".to_string());
    }

    // Same rules `add` enforces, so a hand-edited config cannot hold an entry
    // the CLI would have refused to create. `validate` is where those configs
    // are caught, since nothing stops a user from writing the file directly.
    for term in &config.terminals {
        let checked = validate_terminal_entry(term, project_root)
            .and_then(|()| crate::launch::resolve_existing_terminal_path(project_root, &term.path));
        if let Err(e) = checked {
            errors.push(format!("terminal '{}': {e}", term.name));
        }
    }
    report_duplicates(
        "terminal",
        config.terminals.iter().map(|t| t.name.as_str()),
        &mut errors,
    );
    report_duplicates(
        "application",
        config.applications.iter().map(|a| a.name.as_str()),
        &mut errors,
    );

    for app in &config.applications {
        if let Err(e) = validate_app_entry(app) {
            errors.push(format!("application '{}': {e}", app.name));
        }
        if !app_target_resolvable(&app.path, project_root) {
            warnings.push(format!(
                "application '{}': path does not exist and is not on PATH: {}",
                app.name, app.path
            ));
        }
        if let Some(args) = &app.args {
            for arg in args {
                for token in unknown_placeholders(arg) {
                    warnings.push(format!(
                        "application '{}': unknown placeholder '{{{}}}'",
                        app.name, token
                    ));
                }
            }
        }
    }

    ValidationReport { errors, warnings }
}

fn report_duplicates<'a>(
    kind: &str,
    names: impl Iterator<Item = &'a str>,
    errors: &mut Vec<String>,
) {
    let mut seen = BTreeMap::new();
    for name in names {
        let count = seen.entry(name).or_insert(0);
        *count += 1;
        if *count == 2 {
            errors.push(format!("duplicate {kind} name '{name}'"));
        }
    }
}

pub fn validate_config_file(
    config_path: &Path,
    config: &ProjectConfig,
    project_root: &Path,
) -> ValidationReport {
    let mut report = validate_project_config(config, project_root);
    let Ok(content) = std::fs::read_to_string(config_path) else {
        return report;
    };
    if let Ok(document) = content.parse::<toml::Table>() {
        report.warnings.extend(unknown_key_warnings(&document));
    }
    match crate::config::parse_groups(&content) {
        Ok(groups) => {
            let no_groups = crate::config::Groups::new();
            let items = crate::config::launch_names(config, &no_groups);
            for (group, members) in &groups {
                for member in members.iter().filter(|m| !items.contains(m.as_str())) {
                    report
                        .warnings
                        .push(format!("group '{group}': no item named '{member}'"));
                }
            }
        }
        Err(e) => report.errors.push(e),
    }
    report
}

fn unknown_key_warnings(document: &toml::Table) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut check = |table: &toml::Table, known: &[&str], place: &str| {
        for key in table.keys().filter(|key| !known.contains(&key.as_str())) {
            warnings.push(format!("unknown key '{key}'{place}"));
        }
    };
    check(
        document,
        &["project", "terminals", "applications", "groups"],
        "",
    );
    if let Some(project) = document.get("project").and_then(toml::Value::as_table) {
        check(project, &["name"], " in [project]");
    }
    let sections: [(&str, &str, &[&str]); 2] = [
        (
            "terminals",
            "terminal",
            &["name", "path", "command", "emulator"],
        ),
        ("applications", "application", &["name", "path", "args"]),
    ];
    for (section, kind, known) in sections {
        let entries = document.get(section).and_then(toml::Value::as_array);
        for entry in entries
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_table)
        {
            let name = entry
                .get("name")
                .and_then(toml::Value::as_str)
                .unwrap_or_default();
            check(entry, known, &format!(" in {kind} '{name}'"));
        }
    }
    warnings
}

/// Token names appearing as `{token}` in `arg` that are not known placeholders.
fn unknown_placeholders(arg: &str) -> Vec<String> {
    let mut unknown = Vec::new();
    let mut rest = arg;
    while let Some(open) = rest.find('{') {
        if let Some(close_rel) = rest[open..].find('}') {
            let close = open + close_rel;
            let token = &rest[open + 1..close];
            if !token.is_empty() && !KNOWN_PLACEHOLDERS.contains(&token) {
                unknown.push(token.to_string());
            }
            rest = &rest[close + 1..];
        } else {
            break;
        }
    }
    unknown
}
