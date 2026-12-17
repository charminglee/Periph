use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};

use windows::Win32::{
    System::Com::*,
    UI::Shell::{AppVisibility, IAppVisibility},
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow},
        },
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

use super::process_path;

pub(super) fn path() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe")
}

struct Launcher {
    api: Option<IAppVisibility>,
}

impl Launcher {
    fn new() -> Option<Self> {
        unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                return None;
            }
            Some(Self {
                api: CoCreateInstance(&AppVisibility, None, CLSCTX_INPROC_SERVER).ok(),
            })
        }
    }
}

impl Drop for Launcher {
    fn drop(&mut self) {
        self.api = None;
        unsafe { CoUninitialize() }
    }
}

#[derive(Default)]
struct MenuWindow {
    host: Option<(HWND, u32)>,
    last_search: Option<Instant>,
}

impl MenuWindow {
    fn find(&mut self) -> Option<HWND> {
        unsafe {
            let mut pid = 0;
            if let Some((hwnd, owner)) = self.host {
                if GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == owner {
                    return Some(hwnd);
                }
                self.host = None;
            } else if self
                .last_search
                .is_some_and(|at| at.elapsed() < Duration::from_millis(500))
            {
                return None;
            }
            self.last_search = Some(Instant::now());
            let expected = path();
            let mut hwnd = null_mut();
            loop {
                hwnd = FindWindowExW(null_mut(), hwnd, w!("Windows.UI.Core.CoreWindow"), null());
                if hwnd.is_null() {
                    return None;
                }
                if GetWindowThreadProcessId(hwnd, &mut pid) != 0
                    && process_path(pid).is_some_and(|p| p.eq_ignore_ascii_case(&expected))
                {
                    self.host = Some((hwnd, pid));
                    return Some(hwnd);
                }
            }
        }
    }

    fn visible(&mut self) -> bool {
        let Some(hwnd) = self.find() else {
            return false;
        };
        // 菜单收起后宿主仍在运行，窗口也可能保留 WS_VISIBLE。
        unsafe {
            let mut cloaked = 0u32;
            IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
                && !MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL).is_null()
                && DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&raw mut cloaked).cast(),
                    size_of::<u32>() as u32,
                ) >= 0
                && cloaked == 0
        }
    }
}

pub(super) fn visible() -> bool {
    thread_local! {
        static LAUNCHER: Option<Launcher> = Launcher::new();
        static WINDOW: RefCell<MenuWindow> = RefCell::default();
    }
    LAUNCHER.with(|launcher| {
        launcher
            .as_ref()
            .and_then(|launcher| launcher.api.as_ref())
            .is_some_and(|api| unsafe { api.IsLauncherVisible() }.is_ok_and(|visible| visible.as_bool()))
    }) || WINDOW.with_borrow_mut(MenuWindow::visible)
}
