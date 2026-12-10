mod app;
mod form;
mod theme;

use gpui::prelude::*;
use gpui::{px, size, Bounds, WindowBounds, WindowOptions};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let global_path = match quickdev::config::global_config_path() {
        Ok(path) => path,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };

    gpui_platform::application().run(move |cx| {
        let installed = cx.text_system().all_font_names();
        let font = theme::FONT_PREFERENCE
            .iter()
            .find(|name| installed.iter().any(|f| f == *name))
            .map(|name| name.to_string());
        let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                focus: true,
                app_id: Some("quickdev-gui".to_string()),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| app::QuickDevApp::new(global_path, font, window, cx)),
        )
        .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
