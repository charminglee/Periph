use super::{save_json, settings_path};
use anyhow::{Context, Result};
use nyui::gpui::{App, Bounds, DisplayId, Pixels, Size, Window, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use std::{env, fs, io::ErrorKind, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};

const FILE: &str = "window.json";
pub const MIN_SIZE: Size<Pixels> = size(px(870.), px(610.));

#[derive(Serialize, Deserialize)]
struct SavedWindow {
    display: String,
    bounds: Bounds<Pixels>,
    maximized: bool,
}

pub struct Placement {
    pub display_id: DisplayId,
    pub bounds: Bounds<Pixels>,
    maximized: bool,
    scale: f32,
}

fn window_path() -> Result<PathBuf> {
    Ok(env::home_dir()
        .context("无法获取用户主目录")?
        .join(".peripheral-center")
        .join(FILE))
}

fn placement(window: &Window) -> Option<(HWND, WINDOWPLACEMENT)> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    let hwnd = handle.hwnd.get() as HWND;
    let mut state = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    (unsafe { GetWindowPlacement(hwnd, &mut state) } != 0).then_some((hwnd, state))
}

pub fn save(window: &Window, cx: &App) {
    let Some((hwnd, state)) = placement(window) else {
        return;
    };
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let Some(display) = cx.find_display(DisplayId::new(monitor as u64)) else {
        return;
    };
    let Ok(id) = display.uuid() else { return };
    let rect = state.rcNormalPosition;
    let scale = window.scale_factor();
    let logical = |value: i32| px(value as f32 / scale);
    // WINDOWPLACEMENT 使用工作区坐标，任务栏偏移由 Windows 处理。
    let bounds = Bounds::new(
        point(logical(rect.left), logical(rect.top)) - display.bounds().origin,
        size(
            logical(rect.right - rect.left),
            logical(rect.bottom - rect.top),
        ),
    );
    let saved = SavedWindow {
        display: id.to_string(),
        bounds,
        maximized: state.showCmd == SW_SHOWMAXIMIZED as u32
            || state.flags & WPF_RESTORETOMAXIMIZED != 0,
    };
    if let Err(error) = window_path().and_then(|path| save_json(path, &saved)) {
        tracing::warn!("保存窗口位置失败 {error:#}");
    }
}

pub fn load(cx: &App) -> Option<Placement> {
    let bytes = match fs::read(window_path().ok()?) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            fs::read(settings_path(FILE).ok()?).ok()?
        }
        Err(_) => return None,
    };
    let saved: SavedWindow = serde_json::from_slice(&bytes).ok()?;
    let matched = cx.displays().into_iter().find(|display| {
        display
            .uuid()
            .is_ok_and(|id| id.to_string() == saved.display)
    });
    let center = matched.is_none();
    let display = matched.or_else(|| cx.primary_display())?;
    let work = Bounds::new(display.bounds().origin, display.visible_bounds().size);
    let monitor = u64::from(display.id()) as _;
    let (mut x, mut y) = (0, 0);
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) } < 0 {
        return None;
    }
    Some(Placement {
        scale: x as f32 / 96.,
        display_id: display.id(),
        bounds: fit(saved.bounds, work, center),
        maximized: saved.maximized,
    })
}

fn fit(saved: Bounds<Pixels>, work: Bounds<Pixels>, center: bool) -> Bounds<Pixels> {
    let size = saved.size.max(&MIN_SIZE).min(&work.size);
    let space = work.size - size;
    let offset = if center {
        point(space.width / 2., space.height / 2.)
    } else {
        point(
            saved.origin.x.clamp(px(0.), space.width),
            saved.origin.y.clamp(px(0.), space.height),
        )
    };
    Bounds::new(work.origin + offset, size)
}

impl Placement {
    fn apply(&self, state: &mut WINDOWPLACEMENT) {
        let physical = |value: Pixels| (value.as_f32() * self.scale).round() as i32;
        state.rcNormalPosition = RECT {
            left: physical(self.bounds.left()),
            top: physical(self.bounds.top()),
            right: physical(self.bounds.right()),
            bottom: physical(self.bounds.bottom()),
        };
        state.showCmd = if self.maximized {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOWNORMAL
        } as u32;
    }

    pub fn restore(self, window: &Window, cx: &App) {
        let handle = window.window_handle();
        cx.spawn(async move |cx| {
            let Ok(Some((hwnd, mut state))) = handle.update(cx, |_, window, _| placement(window))
            else {
                return;
            };
            // GPUI 创建窗口时可能跨越 DPI 边界，在目标屏上按实际缩放重新设置外框。
            self.apply(&mut state);
            if unsafe { SetWindowPlacement(hwnd, &state) } == 0 {
                tracing::warn!("还原窗口位置失败 {}", std::io::Error::last_os_error());
            }
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "../tests/platform/window.rs"]
mod tests;
