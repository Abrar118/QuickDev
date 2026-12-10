use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

/// Icons compiled into the binary, so `quickdev-gui` runs without an assets folder.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: &'static [u8] = match path {
            "icons/activity.svg" => include_bytes!("../../assets/icons/activity.svg").as_slice(),
            "icons/check.svg" => include_bytes!("../../assets/icons/check.svg").as_slice(),
            "icons/check-square.svg" => {
                include_bytes!("../../assets/icons/check-square.svg").as_slice()
            }
            "icons/chevron-down.svg" => {
                include_bytes!("../../assets/icons/chevron-down.svg").as_slice()
            }
            "icons/circle-check.svg" => {
                include_bytes!("../../assets/icons/circle-check.svg").as_slice()
            }
            "icons/code.svg" => include_bytes!("../../assets/icons/code.svg").as_slice(),
            "icons/copy.svg" => include_bytes!("../../assets/icons/copy.svg").as_slice(),
            "icons/fit.svg" => include_bytes!("../../assets/icons/fit.svg").as_slice(),
            "icons/flask.svg" => include_bytes!("../../assets/icons/flask.svg").as_slice(),
            "icons/folder.svg" => include_bytes!("../../assets/icons/folder.svg").as_slice(),
            "icons/folder-open.svg" => {
                include_bytes!("../../assets/icons/folder-open.svg").as_slice()
            }
            "icons/globe.svg" => include_bytes!("../../assets/icons/globe.svg").as_slice(),
            "icons/maximize.svg" => include_bytes!("../../assets/icons/maximize.svg").as_slice(),
            "icons/minus.svg" => include_bytes!("../../assets/icons/minus.svg").as_slice(),
            "icons/monitor.svg" => include_bytes!("../../assets/icons/monitor.svg").as_slice(),
            "icons/play.svg" => include_bytes!("../../assets/icons/play.svg").as_slice(),
            "icons/plus.svg" => include_bytes!("../../assets/icons/plus.svg").as_slice(),
            "icons/scissors.svg" => include_bytes!("../../assets/icons/scissors.svg").as_slice(),
            "icons/terminal.svg" => include_bytes!("../../assets/icons/terminal.svg").as_slice(),
            "icons/trash.svg" => include_bytes!("../../assets/icons/trash.svg").as_slice(),
            "icons/x.svg" => include_bytes!("../../assets/icons/x.svg").as_slice(),
            "icons/zap.svg" => include_bytes!("../../assets/icons/zap.svg").as_slice(),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
