#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod form;
mod theme;

use gpui::prelude::*;
use gpui::{
    actions, point, px, size, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowOptions,
};
use std::ffi::OsStr;
use std::path::PathBuf;

actions!(quickdev, [Quit]);

fn with_missing(current: &OsStr, extra: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = if current.is_empty() {
        vec![]
    } else {
        std::env::split_paths(current).collect()
    };
    for dir in extra {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn extend_path() {
    if cfg!(target_os = "windows") {
        return;
    }
    let current = std::env::var_os("PATH").unwrap_or_default();
    let extra = dirs::home_dir()
        .into_iter()
        .flat_map(|home| [home.join(".local/bin"), home.join(".cargo/bin")])
        .chain([PathBuf::from("/usr/local/bin")])
        .chain(cfg!(target_os = "macos").then(|| PathBuf::from("/opt/homebrew/bin")))
        .filter(|dir| dir.is_absolute() && dir.is_dir());
    if let Ok(path) = std::env::join_paths(with_missing(&current, extra)) {
        std::env::set_var("PATH", path);
    }
}

fn main() {
    extend_path();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let global_path = match quickdev::config::global_config_path() {
        Ok(path) => path,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };

    gpui_platform::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            let installed = cx.text_system().all_font_names();
            let font = theme::FONT_PREFERENCE
                .iter()
                .find(|name| installed.iter().any(|f| f == *name))
                .map(|name| name.to_string());
            let mono = theme::MONO_PREFERENCE
                .iter()
                .find(|name| installed.iter().any(|f| f == *name))
                .map(|name| name.to_string());
            let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    focus: true,
                    app_id: Some("quickdev-gui".to_string()),
                    titlebar: Some(TitlebarOptions {
                        title: Some("QuickDev".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(12.), px(12.))),
                    }),
                    window_decorations: Some(WindowDecorations::Client),
                    window_min_size: Some(size(px(900.), px(560.))),
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| app::QuickDevApp::new(global_path, font, mono, window, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([KeyBinding::new(
                if cfg!(target_os = "macos") {
                    "cmd-q"
                } else {
                    "ctrl-q"
                },
                Quit,
                None,
            )]);
            cx.set_menus([Menu::new("QuickDev").items([MenuItem::action("Quit QuickDev", Quit)])]);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_missing_directories_are_appended() {
        let current = std::env::join_paths(["/usr/bin", "/usr/local/bin"]).unwrap();
        let extra = ["/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from);
        assert_eq!(
            with_missing(&current, extra.clone()),
            ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from)
        );
        assert_eq!(with_missing(OsStr::new(""), extra.clone()), extra);
    }
}
