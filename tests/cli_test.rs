//! Tests that drive the built binary. `cli.rs` lives in the binary crate and is
//! `pub(crate)`, so the clap wiring can't be imported — Cargo hands integration
//! tests the compiled binary's path via `CARGO_BIN_EXE_<name>` instead.

use std::process::Command;

fn quickdev() -> Command {
    Command::new(env!("CARGO_BIN_EXE_quickdev"))
}

#[test]
fn version_flag_reports_the_crate_version() {
    let output = quickdev().arg("--version").output().unwrap();

    assert!(
        output.status.success(),
        "--version exited non-zero: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // clap prints "<name> <version>"; assert on the version so a stale or
    // hardcoded value can't pass.
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim(),
        format!("quickdev {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn short_version_flag_matches_long_form() {
    let long = quickdev().arg("--version").output().unwrap();
    let short = quickdev().arg("-V").output().unwrap();

    assert!(short.status.success());
    assert_eq!(short.stdout, long.stdout);
}

#[test]
fn version_flag_does_not_require_a_subcommand() {
    // Every other invocation demands a subcommand; --version must short-circuit
    // that, otherwise it would exit 2 with a usage error.
    let output = quickdev().arg("--version").output().unwrap();
    assert_eq!(output.status.code(), Some(0));

    // Sanity check the contrast: a bare invocation still errors.
    let bare = quickdev().output().unwrap();
    assert!(!bare.status.success());
}

/// Run quickdev in `dir` with an isolated global config, so no test can touch
/// (or migrate) the developer's real one.
fn quickdev_in(dir: &std::path::Path) -> Command {
    let mut cmd = quickdev();
    cmd.current_dir(dir)
        .env("QUICKDEV_CONFIG", dir.join("global.toml"))
        .env_remove("NO_COLOR");
    cmd
}

#[test]
fn validate_json_reports_an_unparseable_config_as_invalid() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(".quickdev.toml"), "[project\n").unwrap();

    let output = quickdev_in(dir.path())
        .args(["validate", "--json"])
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success());
    assert!(stdout.contains("\"valid\": false"), "got: {stdout}");
    assert!(
        stdout.contains("failed to parse project config"),
        "got: {stdout}"
    );
}

#[test]
fn color_flag_takes_precedence_over_color_environment_variables() {
    // Explicit flag beats environment, as with cargo's --color: CI often sets
    // CLICOLOR_FORCE globally, and --color never must still yield plain text.
    let dir = tempfile::tempdir().unwrap();
    let esc = |output: std::process::Output| output.stdout.contains(&0x1b);

    let forced_off = quickdev_in(dir.path())
        .args(["--color", "never", "prune"])
        .env("CLICOLOR_FORCE", "1")
        .output()
        .unwrap();
    assert!(
        !esc(forced_off),
        "--color never must win over CLICOLOR_FORCE"
    );

    let forced_on = quickdev_in(dir.path())
        .args(["--color", "always", "prune"])
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(esc(forced_on), "--color always must win over NO_COLOR");

    let env_only = quickdev_in(dir.path())
        .arg("prune")
        .env("CLICOLOR_FORCE", "1")
        .output()
        .unwrap();
    assert!(esc(env_only), "without the flag, CLICOLOR_FORCE applies");
}

#[test]
fn validate_json_reports_a_missing_config_without_prompting() {
    // No .quickdev.toml here or above: JSON mode must not open the project
    // picker (a cancelled picker exits 0), but report the failure as JSON.
    let dir = tempfile::tempdir().unwrap();

    let output = quickdev_in(dir.path())
        .args(["validate", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success());
    assert!(stdout.contains("\"path\": null"), "got: {stdout}");
    assert!(stdout.contains("\"valid\": false"), "got: {stdout}");
    assert!(stdout.contains("no .quickdev.toml found"), "got: {stdout}");
}

#[test]
fn shell_completion_offers_registered_project_names() {
    // Guards the dynamic-completion wiring, which rides on clap_complete's
    // unstable API (pinned exactly in Cargo.toml).
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("global.toml"),
        "[[projects]]\nname = \"my-api\"\npath = \"/p/my-api\"\n",
    )
    .unwrap();

    let output = quickdev_in(dir.path())
        .env("COMPLETE", "fish")
        .args(["--", "quickdev", "launch", "my"])
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(stdout.contains("my-api\t/p/my-api"), "got: {stdout}");

    let script = quickdev_in(dir.path())
        .args(["completions", "zsh"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&script.stdout).contains("COMPLETE=\"zsh\""));
}

fn register(dir: &std::path::Path, config: &str) {
    std::fs::write(dir.join(".quickdev.toml"), config).unwrap();
    std::fs::write(
        dir.join("global.toml"),
        format!(
            "[[projects]]\nname = \"proj\"\npath = '{}'\n",
            dir.display()
        ),
    )
    .unwrap();
}

#[test]
fn doctor_reports_a_broken_config_and_prune_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    register(dir.path(), "[project\n");

    let text = quickdev_in(dir.path()).arg("doctor").output().unwrap();
    assert!(!text.status.success());
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("config error"), "got: {stdout}");

    let json = quickdev_in(dir.path())
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert!(!json.status.success());
    let stdout = String::from_utf8_lossy(&json.stdout);
    assert!(stdout.contains("\"ok\": false"), "got: {stdout}");
    assert!(stdout.contains("\"healthy\": false"), "got: {stdout}");
    assert!(
        stdout.contains("\"config_error\": \"failed to parse"),
        "got: {stdout}"
    );

    let prune = quickdev_in(dir.path()).arg("prune").output().unwrap();
    assert!(prune.status.success());
    let global = std::fs::read_to_string(dir.path().join("global.toml")).unwrap();
    assert!(global.contains("name = \"proj\""), "got: {global}");
}

#[test]
fn validate_reports_missing_directories_duplicates_and_unknown_keys() {
    let dir = tempfile::tempdir().unwrap();
    register(
        dir.path(),
        "[project]\nname = \"proj\"\n\n\
         [[terminals]]\nname = \"api\"\npath = \"nope\"\n\n\
         [[terminals]]\nname = \"api\"\npath = \".\"\ncomand = \"ls\"\n\n\
         [[applications]]\nname = \"ed\"\npath = \"quickdev-no-such-bin\"\n\n\
         [[applications]]\nname = \"ed\"\npath = \"quickdev-no-such-bin\"\n",
    );

    let output = quickdev_in(dir.path())
        .args(["validate", "--json"])
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success());
    for expected in [
        "path not found",
        "duplicate terminal name 'api'",
        "duplicate application name 'ed'",
        "unknown key 'comand' in terminal 'api'",
    ] {
        assert!(
            stdout.contains(expected),
            "missing {expected:?} in: {stdout}"
        );
    }
}

#[test]
fn add_still_accepts_a_terminal_directory_that_does_not_exist_yet() {
    let dir = tempfile::tempdir().unwrap();
    register(dir.path(), "[project]\nname = \"proj\"\n");

    let output = quickdev_in(dir.path())
        .args(["add", "terminal", "later", "not-yet"])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(unix)]
#[test]
fn launch_exits_non_zero_on_partial_failure_and_records_the_launch() {
    let dir = tempfile::tempdir().unwrap();
    register(
        dir.path(),
        "[project]\nname = \"proj\"\n\n\
         [[applications]]\nname = \"works\"\npath = \"true\"\n\n\
         [[applications]]\nname = \"broken\"\npath = \"quickdev-no-such-bin\"\n",
    );

    let output = quickdev_in(dir.path())
        .args(["launch", "proj", "--all"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Launched 1/2"), "got: {stdout}");
    let global = std::fs::read_to_string(dir.path().join("global.toml")).unwrap();
    assert!(global.contains("last_launched"), "got: {global}");
}

#[cfg(unix)]
#[test]
fn only_fzf_cancel_codes_count_as_cancellation() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    register(
        dir.path(),
        "[project]\nname = \"proj\"\n\n\
         [[applications]]\nname = \"a\"\npath = \"true\"\n\n\
         [[applications]]\nname = \"b\"\npath = \"true\"\n",
    );
    let fzf = dir.path().join("fzf");
    std::fs::write(&fzf, "#!/bin/sh\ncat >/dev/null\nexit \"$FZF_EXIT\"\n").unwrap();
    std::fs::set_permissions(&fzf, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        dir.path().display(),
        std::env::var("PATH").unwrap()
    );

    for (code, succeeds) in [("1", true), ("130", true), ("2", false)] {
        let output = quickdev_in(dir.path())
            .args(["launch", "proj"])
            .env("PATH", &path)
            .env("FZF_EXIT", code)
            .output()
            .unwrap();

        assert_eq!(output.status.success(), succeeds, "fzf exit {code}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            stdout.contains("Cancelled"),
            succeeds,
            "fzf exit {code}: {stdout}"
        );
        assert_eq!(
            stderr.contains("fzf failed"),
            !succeeds,
            "fzf exit {code}: {stderr}"
        );
    }
}

const GROUPED: &str = "[project]\nname = \"proj\"\n\n\
    [[terminals]]\nname = \"server\"\npath = \".\"\n\n\
    [[terminals]]\nname = \"db\"\npath = \".\"\n\n\
    [[applications]]\nname = \"editor\"\npath = \"true\"\n\n\
    [groups]\nbackend = [\"server\", \"db\"]\n";

fn dry_run(dir: &std::path::Path, args: &[&str]) -> (bool, String) {
    let output = quickdev_in(dir)
        .args(["launch", "--dry-run"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), text)
}

#[test]
fn launch_selects_items_and_groups_by_name() {
    let dir = tempfile::tempdir().unwrap();
    register(dir.path(), GROUPED);

    for args in [
        &["proj", "backend"][..],
        &["backend"],
        &["server", "db"],
        &["proj", "db", "server", "backend"],
    ] {
        let (ok, text) = dry_run(dir.path(), args);
        assert!(ok, "{args:?}: {text}");
        assert!(text.contains("would launch 2 items"), "{args:?}: {text}");
        assert!(!text.contains("editor"), "{args:?}: {text}");
    }

    let (ok, text) = dry_run(dir.path(), &["editor"]);
    assert!(ok && text.contains("would launch 1 item"), "{text}");
}

#[test]
fn launch_rejects_unknown_names_without_launching_anything() {
    let dir = tempfile::tempdir().unwrap();
    register(dir.path(), GROUPED);

    for (args, suggestion) in [
        (&["proj", "server", "editr"][..], "editor"),
        (&["backnd"], "backend"),
        (&["server", "dbb"], "db"),
    ] {
        let (ok, text) = dry_run(dir.path(), args);
        assert!(!ok, "{args:?}: {text}");
        assert!(
            text.contains(&format!("did you mean '{suggestion}'?")),
            "{args:?}: {text}"
        );
        assert!(!text.contains("would launch"), "{args:?}: {text}");
    }

    let (ok, text) = dry_run(dir.path(), &["server", "--all"]);
    assert!(!ok && text.contains("--all cannot be combined"), "{text}");
}

#[test]
fn groups_survive_rewrites_and_init_from_copies_them() {
    let dir = tempfile::tempdir().unwrap();
    register(dir.path(), GROUPED);
    let run = |cwd: &std::path::Path, args: &[&str]| {
        let output = quickdev_in(dir.path())
            .current_dir(cwd)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };

    run(dir.path(), &["add", "terminal", "extra", "."]);
    run(dir.path(), &["remove", "app", "editor"]);
    run(dir.path(), &["add", "app", "ide", "true"]);

    let copy = dir.path().join("copy");
    std::fs::create_dir(&copy).unwrap();
    run(&copy, &["init", "--from", "proj"]);

    for root in [dir.path(), copy.as_path()] {
        let path = root.join(".quickdev.toml");
        let groups = quickdev::config::load_groups(&path).unwrap();
        assert_eq!(groups["backend"], ["server", "db"], "{}", path.display());
        let config = quickdev::config::load_project_config(&path).unwrap();
        assert_eq!(config.terminals.len(), 3);
        assert_eq!(config.applications.len(), 1);
    }
}

#[test]
fn validate_warns_on_group_entries_naming_no_item() {
    let dir = tempfile::tempdir().unwrap();
    register(
        dir.path(),
        "[project]\nname = \"proj\"\n\n[groups]\nbackend = [\"ghost\"]\n",
    );

    let output = quickdev_in(dir.path())
        .args(["validate", "--json"])
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "got: {stdout}");
    assert!(
        stdout.contains("\"warnings\": [\"group 'backend': no item named 'ghost'\"]"),
        "got: {stdout}"
    );
}

#[test]
fn shell_completion_offers_item_and_group_names() {
    let dir = tempfile::tempdir().unwrap();
    register(dir.path(), GROUPED);

    for words in [
        &["launch", ""][..],
        &["launch", "proj", ""],
        &["launch", "proj", "editor", ""],
    ] {
        let output = quickdev_in(dir.path())
            .env("COMPLETE", "fish")
            .args(["--", "quickdev"])
            .args(words)
            .output()
            .unwrap();

        let stdout = String::from_utf8_lossy(&output.stdout);
        for name in ["backend", "server", "editor"] {
            assert!(
                stdout.lines().any(|l| l.split('\t').next() == Some(name)),
                "{words:?} missing {name}: {stdout}"
            );
        }
    }
}

#[test]
fn config_text_cannot_inject_terminal_escapes() {
    let dir = tempfile::tempdir().unwrap();
    register(
        dir.path(),
        r#"
[project]
name = "proj"
"pro\u001b[2Jject" = 1

[[terminals]]
name = "api\u001b[2J"
path = "no\u001b[2Jpe"
"co\u001b[2Jmand" = "ls"

[[terminals]]
name = "api\u001b[2J"
path = "."

[[applications]]
name = "editor\u001b[2J"
path = "gone\u001b[2J"
args = ["{bo\u001b[2Jgus}"]

[groups]
"back\u001b[2J" = ["gh\u001b[2Jost"]
backend = ["editr\u001b[2J"]
"#,
    );

    for args in [
        &["validate"][..],
        &["validate", "--json"],
        &["launch", "proj", "editor"],
        &["launch", "proj", "backend"],
    ] {
        let output = quickdev_in(dir.path())
            .args(["--color", "always"])
            .args(args)
            .output()
            .unwrap();

        assert!(!output.status.success(), "{args:?}");
        for stream in [&output.stdout, &output.stderr] {
            let text = String::from_utf8_lossy(stream);
            assert!(!text.contains("\u{1b}[2J"), "{args:?}: {text:?}");
        }
    }
}

#[test]
fn completion_never_offers_runnable_names_to_shells_that_insert_them_unquoted() {
    let dir = tempfile::tempdir().unwrap();
    register(
        dir.path(),
        "[project]\nname = 'proj'\n\
         [[terminals]]\nname = 'safe'\npath = '.'\n\
         [[terminals]]\nname = 'x$(id)'\npath = '.'\n\
         [[terminals]]\nname = '(id)'\npath = '.'\n\
         [[terminals]]\nname = 'x*'\npath = '.'\n",
    );

    for (shell, offered) in [("bash", false), ("fish", true)] {
        let output = quickdev_in(dir.path())
            .env("COMPLETE", shell)
            .env("_CLAP_COMPLETE_INDEX", "3")
            .args(["--", "quickdev", "remove", "terminal", ""])
            .output()
            .unwrap();

        let stdout = String::from_utf8_lossy(&output.stdout);
        let candidates: Vec<&str> = stdout
            .lines()
            .filter_map(|line| line.split('\t').next())
            .collect();
        assert!(candidates.contains(&"safe"), "{shell}: {stdout}");
        for unsafe_name in ["x$(id)", "(id)", "x*"] {
            assert_eq!(
                candidates.contains(&unsafe_name),
                offered,
                "{shell} ({unsafe_name}): {stdout}"
            );
        }
    }
}
