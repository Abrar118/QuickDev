//! Builds a GNOME Terminal `--load-config` session file that opens one window
//! with N tabs, each running a generated wrapper script. The wrapper carries the
//! per-tab working directory and command, so the keyfile only ever references a
//! fixed script path — sidestepping GKeyFile + g_shell_parse_argv quoting.

#[cfg(target_os = "linux")]
use crate::adapters::resolve_command;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy)]
pub struct GnomeTab<'a> {
    pub title: &'a str,
    pub cwd: &'a str,
    pub command: Option<&'a str>,
}

/// One tab's entry in the load-config file: its title and the path of the
/// wrapper script that `Command` will run.
#[derive(Debug, Clone, Copy)]
pub struct LoadConfigTab<'a> {
    pub title: &'a str,
    pub wrapper_path: &'a str,
}

/// Escape a single-line value for a GKeyFile string field (backslash + newline).
pub fn escape_gkeyfile_value(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\n', "\\n")
}

pub fn user_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| "/bin/sh".to_string())
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn build_shell_script(shell: &str, cwd: &str, command: Option<&str>) -> String {
    let mut script = format!("cd {} || exit 1\n", quote(cwd));
    if let Some(cmd) = command.filter(|cmd| !cmd.trim().is_empty()) {
        let name = Path::new(shell).file_name().and_then(|name| name.to_str());
        if matches!(name, Some("sh" | "bash" | "zsh" | "dash" | "ksh")) {
            script.push_str("trap : INT\n");
        }
        script.push_str(cmd);
        script.push('\n');
    }
    script.push_str(&format!("exec {}\n", quote(shell)));
    script
}

/// Body of a per-tab wrapper script: hand the tab over to the user's login shell.
pub fn build_wrapper_script(cwd: &str, command: Option<&str>) -> String {
    let shell = user_shell();
    let script = build_shell_script(&shell, cwd, command);
    format!("#!/bin/sh\nexec {} -lc {}\n", quote(&shell), quote(&script))
}

/// The full `--load-config` keyfile: one window grouping all tabs.
///
/// # Precondition
///
/// The caller-supplied `wrapper_path` in each [`LoadConfigTab`] must not
/// contain single-quote characters (`'`). The path is emitted verbatim inside
/// single quotes (`Command=/bin/sh '<wrapper_path>'`) so a single-quote in the
/// path would produce a malformed GKeyFile line. QuickDev always generates
/// `wrapper_path` under a temp directory, so this invariant always holds in
/// practice.
pub fn build_load_config(tabs: &[LoadConfigTab<'_>]) -> String {
    let ids: Vec<String> = (0..tabs.len()).map(|i| format!("Terminal{i}")).collect();
    let mut s = String::new();
    s.push_str("[GNOME Terminal Configuration]\n");
    s.push_str("Version=1\n");
    s.push_str("CompatVersion=1\n");
    s.push_str("Windows=Window0;\n\n");
    s.push_str("[Window0]\n");
    s.push_str(&format!("Terminals={};\n", ids.join(";")));
    s.push_str("ActiveTerminal=Terminal0\n\n");
    for (i, tab) in tabs.iter().enumerate() {
        s.push_str(&format!("[Terminal{i}]\n"));
        s.push_str(&format!("Title={}\n", escape_gkeyfile_value(tab.title)));
        // Single-quote the path so a temp dir with spaces survives
        // g_shell_parse_argv.
        s.push_str(&format!("Command=/bin/sh '{}'\n\n", tab.wrapper_path));
    }
    s
}

/// Write the wrapper scripts and the load-config file into `dir`. Returns the
/// path of the load-config file. Exposed for testing.
#[cfg(target_os = "linux")]
pub fn write_session(dir: &Path, tabs: &[GnomeTab<'_>]) -> Result<PathBuf, String> {
    use crate::session_dir::write_new;

    let mut config_tabs: Vec<(String, String)> = Vec::with_capacity(tabs.len());
    for (i, tab) in tabs.iter().enumerate() {
        let wrapper_path = dir.join(format!("tab{i}.sh"));
        let body = build_wrapper_script(tab.cwd, tab.command);
        write_new(&wrapper_path, &body, 0o700)?;
        config_tabs.push((
            tab.title.to_string(),
            wrapper_path.to_string_lossy().into_owned(),
        ));
    }

    let load_config_tabs: Vec<LoadConfigTab<'_>> = config_tabs
        .iter()
        .map(|(title, path)| LoadConfigTab {
            title,
            wrapper_path: path,
        })
        .collect();
    let conf_path = dir.join("tabs.conf");
    write_new(&conf_path, &build_load_config(&load_config_tabs), 0o600)?;
    Ok(conf_path)
}

/// Open one gnome-terminal window with one tab per `tabs` entry via
/// `--load-config`. Status-checked: a non-zero exit is reported as an error so
/// the caller can decide whether falling back to per-terminal windows is safe.
#[cfg(target_os = "linux")]
pub fn launch_gnome_terminal_load_config(
    tabs: &[GnomeTab<'_>],
) -> Result<(), crate::launch::TabLaunchFailure> {
    use crate::launch::TabLaunchFailure;

    if tabs.is_empty() {
        return Err(TabLaunchFailure::NotStarted(
            "no terminals to launch".to_string(),
        ));
    }
    let dir = crate::session_dir::create_session_dir().map_err(TabLaunchFailure::NotStarted)?;
    let conf = write_session(&dir, tabs).map_err(TabLaunchFailure::NotStarted)?;

    let resolved = resolve_command("gnome-terminal")
        .ok_or_else(|| TabLaunchFailure::NotStarted("gnome-terminal not found".to_string()))?;
    // Spawn and wait separately, not `.output()`: only a failed spawn proves
    // nothing ran. A failure while waiting happens after gnome-terminal has
    // started walking the keyfile and opening tabs, so it is not retry-safe.
    let child = Command::new(resolved)
        .arg(format!("--load-config={}", conf.display()))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            TabLaunchFailure::NotStarted(format!("could not start gnome-terminal: {e}"))
        })?;
    let output = child.wait_with_output().map_err(|e| {
        TabLaunchFailure::PossiblyStarted(format!("lost track of gnome-terminal: {e}"))
    })?;
    if output.status.success() {
        return Ok(());
    }
    // gnome-terminal ran and reported failure. It opens tabs as it walks the
    // keyfile, so an unknown number may already be running their commands.
    let detail = String::from_utf8_lossy(&output.stderr);
    let detail = detail.trim();
    let detail = if detail.is_empty() {
        "gnome-terminal --load-config reported an error"
    } else {
        detail
    };
    Err(TabLaunchFailure::PossiblyStarted(detail.to_string()))
}
