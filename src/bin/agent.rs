#![windows_subsystem = "windows"]
use anyhow::{Context, Result};
use device_core::{Command, Connection, Snapshot};
use peripheral_center::{
    DEVICE_LOCK,
    ipc::{self, Request},
    launch, platform, single_instance, worker,
};
use std::{
    ptr::null_mut,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows_sys::{
    Win32::UI::{Shell::*, WindowsAndMessaging::*},
    core::GUID,
};

const TRAY: u128 = 0x5a970f58_2f0a_4a08_8639_797c1e52f61e;

fn icon(state: &Snapshot) -> Result<Icon> {
    let mut rgba = vec![0; 32 * 32 * 4];
    let v = &state.values;
    let level = v.battery.unwrap_or_default();
    let accent = if v.charging == Some(true) {
        [64, 190, 255, 255]
    } else if level <= state.preferences.low_alert {
        [255, 139, 69, 255]
    } else {
        [52, 218, 157, 255]
    };
    for y in 0..32 {
        for x in 0..32 {
            let index = (y * 32 + x) * 4;
            let shell = (2..29).contains(&x) && (6..26).contains(&y);
            let inside = (5..26).contains(&x) && (9..23).contains(&y);
            let pixel = if (shell && !inside) || (x >= 29 && (12..20).contains(&y)) {
                [162, 175, 180, 255]
            } else if inside && v.battery.is_some() && (x - 5) * 100 < level as usize * 21 {
                accent
            } else if inside && v.battery.is_none() && (14..17).contains(&y) {
                [160, 160, 160, 255]
            } else {
                [0; 4]
            };
            rgba[index..index + 4].copy_from_slice(&pixel);
        }
    }
    Ok(Icon::from_rgba(rgba, 32, 32)?)
}

fn set_tip(hwnd: windows_sys::Win32::Foundation::HWND, text: &str) -> std::io::Result<()> {
    // 使用 GUID 注册的图标也要带同一 GUID 更新提示。
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uFlags: NIF_GUID | NIF_TIP,
        guidItem: GUID::from_u128(TRAY),
        ..Default::default()
    };
    for (p, ch) in data.szTip[..127].iter_mut().zip(text.encode_utf16()) {
        *p = ch
    }
    if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn notify(hwnd: windows_sys::Win32::Foundation::HWND, message: &str) {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uFlags: NIF_GUID | NIF_INFO,
        guidItem: GUID::from_u128(TRAY),
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    for (p, ch) in data.szInfoTitle.iter_mut().zip("外设中心".encode_utf16()) {
        *p = ch
    }
    for (p, ch) in data.szInfo[..255].iter_mut().zip(message.encode_utf16()) {
        *p = ch
    }
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

#[derive(Default)]
struct Alerts {
    low: bool,
    full: bool,
}
impl Alerts {
    fn check(&mut self, state: &Snapshot) -> Option<String> {
        let v = &state.values;
        let level = v.battery?;
        let charging = v.charging?;
        let threshold = state.preferences.low_alert;
        let low = threshold > 0 && !charging && level <= threshold;
        let full = level == 100;
        let message = if !self.low && low {
            Some(format!("鼠标电量剩余 {level}%，请及时充电"))
        } else if state.preferences.full_alert && !self.full && full && charging {
            Some("鼠标已充满电".into())
        } else {
            None
        };
        self.low = low;
        self.full = full;
        message
    }
}

fn run() -> Result<()> {
    let Some(_lock) = single_instance(DEVICE_LOCK)? else {
        return Ok(());
    };
    platform::register_events()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let (queue, mut state, thread) = worker::start(true);
    let mut server = runtime.spawn(ipc::serve(queue.clone(), state.clone()));
    let menu = Menu::new();
    let summary = MenuItem::new("正在读取…", false, None);
    let open = MenuItem::new("打开外设中心", true, None);
    let refresh = MenuItem::new("刷新设备", true, None);
    let auto = CheckMenuItem::new("登录时启动", true, state.borrow().autostart, None);
    let quit = MenuItem::new("完全退出", true, None);
    menu.append_items(&[
        &summary,
        &PredefinedMenuItem::separator(),
        &open,
        &refresh,
        &auto,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;
    let tray = TrayIconBuilder::new()
        .with_icon(icon(&state.borrow())?)
        .with_guid(TRAY)
        .with_tooltip("外设中心")
        .with_menu_on_left_click(false)
        .with_menu(Box::new(menu))
        .build()
        .context("创建托盘")?;
    let hwnd = tray.window_handle();
    let mut alerts = Alerts::default();
    let mut last_hover = Instant::now();
    let mut pending = Vec::new();
    let mut initial = true;
    loop {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if thread.is_finished() || server.is_finished() {
            break;
        }
        let mut action = None;
        while let Ok(item) = MenuEvent::receiver().try_recv() {
            if item.id == quit.id() {
                action = Some(Command::Shutdown)
            } else if item.id == open.id() {
                if let Err(e) = launch("peripheral-center.exe") {
                    notify(hwnd, &e.to_string())
                }
            } else if item.id == refresh.id() {
                action = Some(Command::Refresh)
            } else if item.id == auto.id() {
                action = Some(Command::Autostart(auto.is_checked()))
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    if let Err(e) = launch("peripheral-center.exe") {
                        notify(hwnd, &e.to_string())
                    }
                }
                TrayIconEvent::Enter { .. } if last_hover.elapsed() > Duration::from_secs(3) => {
                    action.get_or_insert(Command::Refresh);
                    last_hover = Instant::now();
                }
                _ => {}
            }
        }
        if let Some(command) = action {
            let (tx, rx) = oneshot::channel();
            if queue.try_send((Request::new(1, 0, command), tx)).is_ok() {
                pending.push(rx)
            }
        }
        pending.retain_mut(|rx| match rx.try_recv() {
            Ok(reply) => {
                if let Some(error) = reply.error {
                    notify(hwnd, &error);
                    auto.set_checked(reply.state.autostart)
                }
                false
            }
            Err(oneshot::error::TryRecvError::Empty) => true,
            _ => false,
        });
        if initial || state.has_changed().unwrap_or(false) {
            initial = false;
            let s = state.borrow_and_update();
            let v = &s.values;
            let status = match s.connection {
                Connection::Missing => "未连接接收器".into(),
                Connection::Unresponsive => "等待鼠标唤醒".into(),
                Connection::Online => format!(
                    "{}  {}  ·  {} DPI  ·  {} Hz",
                    v.battery.map_or("—".into(), |v| format!("{v}%")),
                    match v.charging {
                        Some(true) => "充电中",
                        Some(false) => "未充电",
                        None => "",
                    },
                    v.dpi.map_or("—".into(), |d| d.to_string()),
                    v.polling.map_or("—".into(), |p| p.to_string())
                ),
            };
            summary.set_text(&status);
            auto.set_checked(s.autostart);
            if let Err(e) = set_tip(hwnd, &format!("{}\n{status}", s.model)) {
                eprintln!("托盘提示 {e}")
            }
            if let Err(e) = tray.set_icon(Some(icon(&s)?)) {
                eprintln!("托盘图标 {e}")
            }
            if let Some(message) = alerts.check(&s) {
                notify(hwnd, &message)
            }
        }
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 100, QS_ALLINPUT);
        }
    }
    if server.is_finished() {
        runtime.block_on(&mut server)??;
    }
    std::thread::sleep(Duration::from_millis(120));
    server.abort();
    drop(queue);
    drop(tray);
    drop(runtime);
    let _ = thread.join();
    Ok(())
}

fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    if let Err(e) = run() {
        eprintln!("外设中心后台启动失败 {e:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn once_per_cycle() {
        let mut a = Alerts::default();
        let mut s = Snapshot::default();
        s.values.charging = Some(false);
        for (level, alert) in [
            (None, false),
            (Some(20), true),
            (Some(15), false),
            (None, false),
            (Some(0), false),
            (Some(50), false),
            (Some(10), true),
        ] {
            s.values.battery = level;
            assert_eq!(a.check(&s).is_some(), alert);
        }
        s.values.charging = Some(true);
        s.values.battery = Some(100);
        assert!(a.check(&s).is_some());
        assert!(a.check(&s).is_none());
    }
    #[test]
    fn unknown_charging_and_disabled_alerts_are_silent() {
        let mut a = Alerts::default();
        let mut s = Snapshot::default();
        s.values.battery = Some(0);
        assert!(a.check(&s).is_none());
        s.values.charging = Some(false);
        s.preferences.low_alert = 0;
        assert!(a.check(&s).is_none());
        s.preferences.low_alert = 5;
        assert!(a.check(&s).unwrap().contains("0%"));
        s.values.charging = Some(true);
        assert!(a.check(&s).is_none());
        s.values.battery = Some(100);
        s.preferences.full_alert = false;
        assert!(a.check(&s).is_none());
        s.values.battery = Some(99);
        s.preferences.full_alert = true;
        assert!(a.check(&s).is_none());
        s.values.battery = Some(100);
        assert!(a.check(&s).is_some());
        s.values.charging = None;
        assert!(a.check(&s).is_none());
        s.values.charging = Some(true);
        assert!(a.check(&s).is_none());
    }
}
