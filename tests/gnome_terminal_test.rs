#[cfg(unix)]
use quickdev::gnome_terminal::build_wrapper_script;
use quickdev::gnome_terminal::{
    build_load_config, build_shell_script, escape_gkeyfile_value, LoadConfigTab,
};

#[cfg(unix)]
fn run_with_follow_up(mut command: std::process::Command, follow_up: &str) -> String {
    use std::io::Write;
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;

    let home = tempfile::tempdir().unwrap();
    let mut child = command
        .env("HOME", home.path())
        .env_remove("ENV")
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(follow_up.as_bytes())
        .ok();
    let output = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[cfg(unix)]
fn run_script(shell: &str, script: &str, follow_up: &str) -> String {
    let mut command = std::process::Command::new(shell);
    command.args(["-lc", script]);
    run_with_follow_up(command, follow_up)
}

#[cfg(unix)]
#[test]
fn interrupting_the_startup_command_leaves_a_shell() {
    for shell in ["/bin/sh", "/bin/bash", "/bin/zsh"] {
        if !std::path::Path::new(shell).exists() {
            continue;
        }
        let script = build_shell_script(shell, "/", Some("sh -c 'kill -INT 0'"));
        let out = run_script(shell, &script, "echo still-here\n");
        assert!(out.contains("still-here"), "{shell}: {out:?}");
    }
}

#[cfg(unix)]
#[test]
fn startup_command_environment_survives_into_the_kept_shell() {
    if !std::path::Path::new("/bin/bash").exists() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("activate"), "export QD_VENV=active\n").unwrap();
    let cwd = temp.path().to_string_lossy();
    let script = build_shell_script("/bin/bash", &cwd, Some("source ./activate # venv"));
    let out = run_script("/bin/bash", &script, "echo $QD_VENV\n");
    assert_eq!(out.trim(), "active");
}

#[cfg(unix)]
#[test]
fn wrapper_runs_the_command_in_the_directory_and_stays_open() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("o'brien");
    std::fs::create_dir(&dir).unwrap();
    let wrapper = build_wrapper_script(&dir.to_string_lossy(), Some("echo \"ran in $PWD\""));
    assert!(wrapper.starts_with("#!/bin/sh\nexec '"), "{wrapper}");
    assert!(wrapper.contains("' -lc '"), "{wrapper}");

    let mut command = std::process::Command::new("/bin/sh");
    command.args(["-c", &wrapper]);
    let out = run_with_follow_up(command, "echo still-here\n");
    assert!(out.contains("o'brien"), "{out:?}");
    assert!(out.contains("still-here"), "{out:?}");
}

#[test]
fn blank_command_is_treated_as_none() {
    for command in [None, Some(""), Some("  \t")] {
        assert_eq!(
            build_shell_script("/bin/bash", "/srv", command),
            "cd '/srv' || exit 1\nexec '/bin/bash'\n"
        );
    }
}

#[test]
fn fish_gets_no_posix_trap() {
    let script = build_shell_script("/usr/bin/fish", "/srv", Some("npm run dev"));
    assert!(!script.contains("trap"));
    assert!(script.contains("npm run dev\n"));
}

#[test]
fn load_config_groups_all_tabs_in_one_window() {
    let tabs = [
        LoadConfigTab {
            title: "api",
            wrapper_path: "/tmp/qd/tab0.sh",
        },
        LoadConfigTab {
            title: "web",
            wrapper_path: "/tmp/qd/tab1.sh",
        },
    ];
    let conf = build_load_config(&tabs);
    assert!(conf.contains("[GNOME Terminal Configuration]"));
    assert!(conf.contains("Windows=Window0;"));
    assert!(conf.contains("Terminals=Terminal0;Terminal1;"));
    assert!(conf.contains("[Terminal0]"));
    assert!(conf.contains("Title=api"));
    assert!(conf.contains("Command=/bin/sh '/tmp/qd/tab0.sh'"));
    assert!(conf.contains("[Terminal1]"));
    assert!(conf.contains("Title=web"));
    assert!(conf.contains("Command=/bin/sh '/tmp/qd/tab1.sh'"));
}

#[test]
fn load_config_single_tab_has_trailing_semicolon() {
    let tabs = [LoadConfigTab {
        title: "only",
        wrapper_path: "/tmp/qd/tab0.sh",
    }];
    let conf = build_load_config(&tabs);
    assert!(conf.contains("Terminals=Terminal0;"));
}

#[test]
fn gkeyfile_escape_handles_backslash_and_newline() {
    assert_eq!(escape_gkeyfile_value("a\\b"), "a\\\\b");
    assert_eq!(escape_gkeyfile_value("a\nb"), "a\\nb");
}

#[test]
fn load_config_single_quotes_wrapper_path_with_spaces() {
    let tabs = [LoadConfigTab {
        title: "api",
        wrapper_path: "/tmp/my path/tab0.sh",
    }];
    let conf = build_load_config(&tabs);
    assert!(conf.contains("Command=/bin/sh '/tmp/my path/tab0.sh'"));
}

#[cfg(target_os = "linux")]
#[test]
fn write_session_creates_executable_wrappers_and_conf() {
    use quickdev::gnome_terminal::{write_session, GnomeTab};
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();

    let tabs = [
        GnomeTab {
            title: "api",
            cwd: "/tmp",
            command: Some("echo hi"),
        },
        GnomeTab {
            title: "web",
            cwd: "/",
            command: None,
        },
    ];
    let conf = write_session(dir, &tabs).unwrap();

    assert!(conf.exists());
    let conf_body = std::fs::read_to_string(&conf).unwrap();
    assert!(conf_body.contains("Terminals=Terminal0;Terminal1;"));

    let tab0 = dir.join("tab0.sh");
    assert!(tab0.exists());
    let mode = std::fs::metadata(&tab0).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    let body0 = std::fs::read_to_string(&tab0).unwrap();
    assert!(body0.contains("/tmp"));
    assert!(body0.contains("echo hi"));

    assert_eq!(
        std::fs::metadata(&conf).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
