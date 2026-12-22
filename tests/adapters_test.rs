use quickdev::adapters::{
    infer_tool_id, infer_tool_id_from_path, is_editor_tool, launch_command_for_tool,
};

#[test]
fn infer_tool_id_detects_cursor() {
    assert_eq!(
        infer_tool_id("Cursor", "/Applications/Cursor.app"),
        Some("cursor".to_string())
    );
}

#[test]
fn infer_tool_id_detects_vscode() {
    assert_eq!(
        infer_tool_id("Visual Studio Code", "/Applications/Visual Studio Code.app"),
        Some("vscode".to_string())
    );
}

#[test]
fn infer_tool_id_detects_zed() {
    assert_eq!(
        infer_tool_id("Zed", "/usr/local/bin/zed"),
        Some("zed".to_string())
    );
}

#[test]
fn infer_tool_id_returns_none_for_unknown() {
    assert_eq!(infer_tool_id("My Custom App", "/usr/local/bin/myapp"), None);
}

#[test]
fn infer_tool_id_does_not_match_codex_as_vscode() {
    assert_eq!(infer_tool_id("Codex", "/Applications/Codex.app"), None);
}

#[test]
fn infer_tool_id_detects_vscode_by_path() {
    assert_eq!(
        infer_tool_id("Code", "/Applications/Visual Studio Code.app"),
        Some("vscode".to_string())
    );
}

#[test]
fn is_editor_tool_recognizes_editors() {
    assert!(is_editor_tool("vscode"));
    assert!(is_editor_tool("cursor"));
    assert!(is_editor_tool("zed"));
    assert!(!is_editor_tool("ghostty"));
    assert!(!is_editor_tool("unknown"));
}

#[test]
fn launch_command_for_known_tools() {
    assert_eq!(launch_command_for_tool("macos", "vscode"), Some("code"));
    assert_eq!(launch_command_for_tool("linux", "cursor"), Some("cursor"));
    assert_eq!(launch_command_for_tool("macos", "ghostty"), Some("ghostty"));
}

#[test]
fn launch_command_for_unknown_tool() {
    assert_eq!(launch_command_for_tool("macos", "unknown_tool"), None);
}

#[test]
fn infer_tool_id_from_path_matches_real_tool_paths() {
    assert_eq!(
        infer_tool_id_from_path("/Applications/Visual Studio Code.app"),
        Some("vscode".to_string())
    );
    assert_eq!(
        infer_tool_id_from_path("/Applications/Cursor.app"),
        Some("cursor".to_string())
    );
    assert_eq!(
        infer_tool_id_from_path("/usr/local/bin/zed"),
        Some("zed".to_string())
    );
}

#[test]
fn infer_tool_id_from_path_ignores_wrapper_paths() {
    // A Flatpak/Snap/Squirrel wrapper path must NOT be identified as the tool,
    // even though the app's display name would match — otherwise the tool CLI
    // gets launched with the wrapper's args (e.g. `code run com.example.App`).
    assert_eq!(infer_tool_id_from_path("flatpak"), None);
    assert_eq!(infer_tool_id_from_path("/snap/bin/code-wrapper"), None);
    assert_eq!(
        infer_tool_id_from_path("C:\\Users\\me\\AppData\\Local\\App\\Update.exe"),
        None
    );
}

#[test]
fn infer_tool_id_still_matches_by_name_for_arg_defaults() {
    // The name+path variant (used only for arg defaulting, not CLI substitution)
    // continues to match on name.
    assert_eq!(
        infer_tool_id("Visual Studio Code", "flatpak"),
        Some("vscode".to_string())
    );
}

#[test]
fn emulator_installed_agrees_with_the_launch_probes() {
    use quickdev::adapters::{command_exists, emulator_installed, resolve_kitty};
    let kitty_launchable = !cfg!(target_os = "windows") && resolve_kitty().is_some();
    assert_eq!(emulator_installed("kitty"), kitty_launchable);
    assert_eq!(emulator_installed("ghostty"), command_exists("ghostty"));
    assert!(!emulator_installed("nonexistent-terminal"));
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        assert!(
            emulator_installed("terminal"),
            "the native terminal always exists"
        );
        assert!(
            !emulator_installed("gnome-terminal"),
            "launch rejects it here"
        );
        assert!(!emulator_installed("ptyxis"), "launch rejects it here");
    }
}

#[test]
fn tool_paths_match_the_exact_file_name_only() {
    for path in [
        "/opt/organized/bin/tool",
        "/usr/local/bin/precursor",
        "/Applications/Visual Studio Code - Insiders.app",
        "/home/me/cursor-project/run.sh",
    ] {
        assert_eq!(infer_tool_id_from_path(path), None, "{path}");
    }
    for (path, tool) in [
        ("C:\\Program Files\\Microsoft VS Code\\Code.exe", "vscode"),
        ("/Applications/Zed.app/", "zed"),
        ("/usr/share/code/code", "vscode"),
        ("Cursor", "cursor"),
    ] {
        assert_eq!(infer_tool_id_from_path(path).as_deref(), Some(tool));
    }
}

#[test]
fn tool_names_match_whole_words_only() {
    assert_eq!(infer_tool_id("Organized Notes", "flatpak"), None);
    assert_eq!(infer_tool_id("VS Code - Insiders", "flatpak"), None);
    assert_eq!(
        infer_tool_id("Zed (preview)", "flatpak").as_deref(),
        Some("zed")
    );
}

#[cfg(unix)]
#[test]
fn app_bundle_is_found_behind_a_symlinked_binary() {
    use quickdev::adapters::find_app_bundle;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let bundle = root.join("kitty.app");
    std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
    std::fs::write(bundle.join("Contents/MacOS/kitty"), "").unwrap();
    let link = root.join("kitty");
    std::os::unix::fs::symlink(bundle.join("Contents/MacOS/kitty"), &link).unwrap();

    assert_eq!(find_app_bundle(&link, "absent.app", None), Some(bundle));
}

#[test]
fn app_bundle_falls_back_to_application_folders() {
    use quickdev::adapters::find_app_bundle;

    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let binary = home.join("quickdev-test.app/bin/kitty");
    let name = "quickdev-test.app";

    assert_eq!(find_app_bundle(&binary, name, Some(home)), None);

    std::fs::create_dir_all(home.join("Applications").join(name)).unwrap();
    assert_eq!(
        find_app_bundle(&binary, name, Some(home)),
        Some(home.join("Applications").join(name))
    );
}

#[test]
fn open_starts_a_new_instance_and_forwards_arguments() {
    use quickdev::adapters::open_bundle_args;

    let args = open_bundle_args(
        std::path::Path::new("/Applications/kitty.app"),
        Some(std::ffi::OsStr::new("/opt/node/bin:/usr/bin")),
        &["-d", "/srv", "/bin/zsh"],
    );
    assert_eq!(
        args,
        [
            "-n",
            "-a",
            "/Applications/kitty.app",
            "--env",
            "PATH=/opt/node/bin:/usr/bin",
            "--args",
            "-d",
            "/srv",
            "/bin/zsh"
        ]
    );
}
