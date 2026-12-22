use crate::config::{projects_json, ProjectStatus};
use crate::fzf::sanitize_row;
use crate::ui::{self, BOLD, DIM, RED};
use std::fmt::Write;

/// Snapshot of global environment health for `quickdev doctor`.
pub struct DoctorReport {
    pub global_config_ok: bool,
    pub fzf_available: bool,
    pub projects: Vec<ProjectStatus>,
}

/// True when doctor should exit non-zero: a bad global config or any unhealthy project.
/// A missing `fzf` is a warning, not an error.
pub fn doctor_has_errors(report: &DoctorReport) -> bool {
    !report.global_config_ok
        || report
            .projects
            .iter()
            .any(|p| !p.is_healthy() || p.config_error.is_some())
}

/// Machine-readable form of the report for `doctor --json`.
pub fn render_doctor_json(report: &DoctorReport) -> String {
    format!(
        "{{\n  \"ok\": {},\n  \"global_config_ok\": {},\n  \"fzf_available\": {},\n  \"projects\": {}\n}}",
        !doctor_has_errors(report),
        report.global_config_ok,
        report.fzf_available,
        projects_json(&report.projects)
    )
}

pub fn render_doctor(report: &DoctorReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}\n", ui::paint(BOLD, "QuickDev doctor"));

    let _ = writeln!(
        out,
        "  {}",
        if report.global_config_ok {
            ui::ok("global config OK")
        } else {
            ui::fail("global config missing or unparseable")
        }
    );
    let _ = writeln!(
        out,
        "  {}",
        if report.fzf_available {
            ui::ok("fzf available")
        } else {
            ui::warn(format!(
                "fzf not found {}",
                ui::paint(DIM, "(interactive selection disabled)")
            ))
        }
    );

    if report.projects.is_empty() {
        let _ = writeln!(out, "  {}", ui::paint(DIM, "· no projects registered"));
        return out;
    }

    let _ = writeln!(
        out,
        "\n{}\n",
        ui::heading("Projects", &report.projects.len().to_string())
    );
    let name_width = report
        .projects
        .iter()
        .map(|p| p.name.chars().count())
        .max()
        .unwrap_or(0);
    for p in &report.projects {
        let path = ui::paint(DIM, ui::tilde(&p.path));
        let issue = p.issue().map(str::to_string).or_else(|| {
            p.config_error
                .as_ref()
                .map(|e| sanitize_row(e.lines().next().unwrap_or("config error")))
                .map(|line| format!("config error: {line}"))
        });
        let row = match issue {
            None => ui::ok(format!("{}  {path}", ui::pad(BOLD, &p.name, name_width))),
            Some(issue) => ui::fail(format!(
                "{}  {path}  {}",
                ui::pad(BOLD, &p.name, name_width),
                ui::paint(RED, issue)
            )),
        };
        let _ = writeln!(out, "  {row}");
    }

    out
}
