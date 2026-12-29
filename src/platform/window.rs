use std::io::ErrorKind;
use std::path::PathBuf;
use std::{env, fs};

use anyhow::{Context, Result};
use nyui::gpui::{App, Bounds, Pixels, Size, Window, point, px, size};
use nyui::windows_shell::placement::{RestoredWindow, SavedPlacement, capture, plan_restore};
use serde::{Deserialize, Serialize};

use super::{save_json, settings_path};

const FILE: &str = "window.json";
pub const MIN_SIZE: Size<Pixels> = size(px(870.), px(610.));

#[derive(Serialize, Deserialize)]
struct SavedWindow {
    display:   String,
    bounds:    Bounds<Pixels>,
    maximized: bool,
}

impl From<SavedWindow> for SavedPlacement {
    fn from(saved: SavedWindow) -> Self {
        Self {
            display_uuid: Some(saved.display),
            x:            saved.bounds.left().as_f32(),
            y:            saved.bounds.top().as_f32(),
            width:        saved.bounds.size.width.as_f32(),
            height:       saved.bounds.size.height.as_f32(),
            maximized:    saved.maximized,
        }
    }
}

impl From<SavedPlacement> for SavedWindow {
    fn from(saved: SavedPlacement) -> Self {
        Self {
            display:   saved.display_uuid.unwrap_or_default(),
            bounds:    Bounds::new(point(px(saved.x), px(saved.y)), size(px(saved.width), px(saved.height))),
            maximized: saved.maximized,
        }
    }
}

fn window_path() -> Result<PathBuf> {
    Ok(env::home_dir()
        .context("无法获取用户主目录")?
        .join(".peripheral-center")
        .join(FILE))
}

pub fn save(window: &Window, cx: &App) {
    if let Some(saved) = capture(window, cx)
        && let Err(error) = window_path().and_then(|path| save_json(path, &SavedWindow::from(saved)))
    {
        tracing::warn!("保存窗口位置失败 {error:#}");
    }
}

fn read_saved() -> Option<SavedPlacement> {
    let bytes = match fs::read(window_path().ok()?) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => fs::read(settings_path(FILE).ok()?).ok()?,
        Err(_) => return None,
    };
    serde_json::from_slice::<SavedWindow>(&bytes).ok().map(Into::into)
}

pub fn load(cx: &App) -> RestoredWindow {
    plan_restore(read_saved().as_ref(), size(px(1040.), px(732.)), MIN_SIZE, cx)
}

#[cfg(test)]
#[path = "../tests/platform/window.rs"]
mod tests;
