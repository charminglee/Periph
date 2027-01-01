#![windows_subsystem = "windows"]
#[path = "periph-agent/flyout.rs"]
mod flyout;

use std::mem::ManuallyDrop;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use device_core::gamepad::GamepadCommand;
use device_core::keyboard::{KeyboardCommand, KeyboardSnapshot};
use device_core::{Command, Connection, Snapshot};
use flyout::Flyout;
use muda::{CheckMenuItem, ContextMenu as _, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use nyui_win32::dpi::{MonitorMetrics, ScreenRect, cursor_position, enable_per_monitor_v2, monitor_at_point};
use nyui_win32::tray::{TrayConfig, TrayEvent, TrayHandle};
use periph::ipc::{self, KeyboardRequest, Request};
use periph::{launch, platform, worker};
use tokio::sync::oneshot;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{Interface as _, w as ww};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const TRAY: u128 = 0x5A970F58_2F0A_4A08_8639_797C1E52F61E;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TrayBattery {
    level:     Option<u8>,
    charging:  bool,
    low_alert: u8,
}

impl TrayBattery {
    fn read(state: &Snapshot) -> Self {
        if state.connection != Connection::Online {
            return Self::default();
        }
        Self {
            level:     state.values.battery.map(|level| level.min(100)),
            charging:  state.values.charging == Some(true),
            low_alert: state.preferences.low_alert,
        }
    }

    fn priority(self) -> (u8, bool, bool) {
        match self.level {
            Some(v) => (v.min(100), self.charging, !self.is_low()),
            None => (u8::MAX, true, true),
        }
    }

    fn is_low(self) -> bool {
        !self.charging && self.low_alert > 0 && self.level.is_some_and(|v| v <= self.low_alert)
    }
}

fn lowest_battery(devices: &[TrayBattery]) -> TrayBattery {
    devices.iter().copied().min_by_key(|d| d.priority()).unwrap_or_default()
}

fn tray_icon_size() -> u16 {
    unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), null());
        let dpi = if taskbar.is_null() {
            96
        } else {
            GetDpiForWindow(taskbar)
        };
        let px = GetSystemMetricsForDpi(SM_CXSMICON, if dpi == 0 { 96 } else { dpi });
        px.clamp(16, 64) as u16
    }
}

fn rasterize_dwrite(face: &IDWriteFontFace, text: &str, em_size: f32) -> Option<(usize, usize, Vec<u8>)> {
    unsafe {
        let factory: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut metrics = DWRITE_FONT_METRICS::default();
        face.GetMetrics(&mut metrics);
        let scale = em_size / f32::from(metrics.designUnitsPerEm.max(1));

        let codepoints: Vec<u32> = text.chars().map(u32::from).collect();
        let mut indices = vec![0u16; codepoints.len()];
        face.GetGlyphIndices(codepoints.as_ptr(), codepoints.len() as u32, indices.as_mut_ptr())
            .ok()?;
        let mut gm = vec![DWRITE_GLYPH_METRICS::default(); indices.len()];
        face.GetDesignGlyphMetrics(indices.as_ptr(), indices.len() as u32, gm.as_mut_ptr(), false)
            .ok()?;
        let advances: Vec<f32> = gm.iter().map(|m| m.advanceWidth as f32 * scale).collect();

        let mut run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(face.clone())),
            fontEmSize: em_size,
            glyphCount: indices.len() as u32,
            glyphIndices: indices.as_ptr(),
            glyphAdvances: advances.as_ptr(),
            ..Default::default()
        };
        let analysis = factory.CreateGlyphRunAnalysis(
            &run,
            None,
            DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
            DWRITE_MEASURING_MODE_NATURAL,
            DWRITE_GRID_FIT_MODE_ENABLED,
            DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE,
            0.0,
            0.0,
        );
        ManuallyDrop::drop(&mut run.fontFace);
        let analysis = analysis.ok()?;

        let bounds = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1).ok()?;
        let rw = (bounds.right - bounds.left).max(0) as usize;
        let rh = (bounds.bottom - bounds.top).max(0) as usize;
        if rw == 0 || rh == 0 {
            return None;
        }
        let mut rgb_alpha = vec![0u8; rw * rh * 3];
        analysis
            .CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &bounds, &mut rgb_alpha)
            .ok()?;

        let (mut min_x, mut min_y, mut max_x, mut max_y) = (rw, rh, 0usize, 0usize);
        let mut found = false;
        let mut gray = vec![0u8; rw * rh];
        for y in 0..rh {
            for x in 0..rw {
                let i = (y * rw + x) * 3;
                let a = ((u16::from(rgb_alpha[i]) + u16::from(rgb_alpha[i + 1]) + u16::from(rgb_alpha[i + 2]) + 1) / 3)
                    as u8;
                gray[y * rw + x] = a;
                if a > 16 {
                    found = true;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        if !found {
            return None;
        }
        let (bw, bh) = (max_x - min_x + 1, max_y - min_y + 1);
        let mut sub = vec![0u8; bw * bh];
        for y in 0..bh {
            for x in 0..bw {
                sub[y * bw + x] = gray[(min_y + y) * rw + (min_x + x)];
            }
        }
        Some((bw, bh, sub))
    }
}

fn dwrite_ink_box(max_w: usize, max_h: usize, size: usize, text: &str) -> (usize, usize, Vec<u8>) {
    let face = unsafe {
        DWriteCreateFactory::<IDWriteFactory6>(DWRITE_FACTORY_TYPE_SHARED)
            .ok()
            .and_then(|factory| {
                let collection = factory
                    .GetSystemFontCollection(false, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)
                    .ok()?;
                let axis = [DWRITE_FONT_AXIS_VALUE {
                    axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT,
                    value:   650.0,
                }];
                for family in [ww!("Noto Sans SC"), ww!("Segoe UI Variable Text"), ww!("Segoe UI")] {
                    if let Ok(list) = collection.GetMatchingFonts(family, &axis)
                        && list.GetFontCount() > 0
                        && let Ok(set) = list.GetFontSet()
                        && let Ok(face5) = set.CreateFontFace(0)
                        && let Ok(base) = face5.cast::<IDWriteFontFace>()
                    {
                        return Some(base);
                    }
                }
                None
            })
    };
    let Some(face) = face else {
        return (0, 0, Vec::new());
    };

    let mut em = (size as f32 * 0.84).round();
    let min_em = 7.5f32;
    let mut last = (0, 0, Vec::new());
    while em >= min_em {
        if let Some((bw, bh, sub)) = rasterize_dwrite(&face, text, em) {
            let fits = bw <= max_w && bh <= max_h;
            last = (bw, bh, sub);
            if fits {
                return last;
            }
        }
        em -= 0.5;
    }
    last
}

fn bolt_alpha(lx: usize, ly: usize, w: usize, h: usize) -> u8 {
    const POLY: [(f32, f32); 6] = [
        (0.64, 0.0),
        (0.04, 0.55),
        (0.46, 0.55),
        (0.34, 1.0),
        (0.96, 0.45),
        (0.54, 0.45),
    ];
    let mut hits = 0;
    for sy in 0..4 {
        let ny = (ly as f32 + (sy as f32 + 0.5) * 0.25) / h as f32;
        for sx in 0..4 {
            let nx = (lx as f32 + (sx as f32 + 0.5) * 0.25) / w as f32;
            let mut inside = false;
            let mut prev = POLY[POLY.len() - 1];
            for &(qx, qy) in &POLY {
                let (px, py) = prev;
                if (qy > ny) != (py > ny) && nx < (px - qx) * (ny - qy) / (py - qy) + qx {
                    inside = !inside;
                }
                prev = (qx, qy);
            }
            hits += u16::from(inside);
        }
    }
    ((hits * 255 + 8) / 16) as u8
}

fn capsule_cov(px: usize, py: usize, x0: f32, x1: f32, cy: f32, r: f32) -> f32 {
    if x1 <= x0 {
        return 0.0;
    }
    let mid = (x0 + x1) * 0.5;
    let c0 = (x0 + r).min(mid);
    let c1 = (x1 - r).max(mid);
    let r2 = r * r;
    let mut hits = 0;
    for sy in 0..8 {
        let dy = py as f32 + (sy as f32 + 0.5) * 0.125 - cy;
        if dy.abs() > r {
            continue;
        }
        let dy2 = dy * dy;
        for sx in 0..8 {
            let xx = px as f32 + (sx as f32 + 0.5) * 0.125;
            let dx = xx - xx.clamp(c0, c1);
            hits += u16::from(dx * dx + dy2 <= r2);
        }
    }
    f32::from(hits) / 64.0
}

fn blend(dst: [u8; 4], rgb: [u8; 3], alpha: f32) -> [u8; 4] {
    let sa = alpha.clamp(0.0, 1.0);
    if sa <= 0.0 {
        return dst;
    }
    let da = f32::from(dst[3]) / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return [0; 4];
    }
    let mix = |d: u8, s: u8| ((f32::from(s) * sa + f32::from(d) * da * (1.0 - sa)) / out_a).round() as u8;
    [
        mix(dst[0], rgb[0]),
        mix(dst[1], rgb[1]),
        mix(dst[2], rgb[2]),
        (out_a * 255.0).round() as u8,
    ]
}

fn render_icon(battery: TrayBattery, size: u16, light: bool) -> Vec<u8> {
    let n = usize::from(size.max(16));
    let ink = if light { [24, 24, 27] } else { [255, 255, 255] };
    let track_opacity = if light { 0.23 } else { 0.26 };
    let (accent, bolt_rgb) = if battery.charging {
        if light {
            ([2, 132, 199], [2, 132, 199])
        } else {
            ([56, 189, 248], [125, 211, 252])
        }
    } else if battery.is_low() {
        let c = if light { [202, 138, 4] } else { [250, 204, 21] };
        (c, c)
    } else {
        let c = if light { [5, 150, 105] } else { [52, 211, 153] };
        (c, c)
    };

    let bar_h = if n < 24 { 3 } else { (n * 5 + 16) / 32 };
    let bar_y0 = n - bar_h;
    let text_zone_h = bar_y0.saturating_sub(1);
    let r = bar_h as f32 * 0.5;
    let cy = bar_y0 as f32 + r;
    let x0 = if n < 24 { 0.25 } else { 0.75 };
    let x1 = n as f32 - x0;
    let fill_x1 = match battery.level {
        None | Some(0) => x0,
        Some(raw) => x0 + ((x1 - x0) * (f32::from(raw.min(100)) / 100.0)).max(bar_h as f32),
    };

    let mut rgba = vec![0; n * n * 4];
    for y in bar_y0..n {
        for x in 0..n {
            let tc = capsule_cov(x, y, x0, x1, cy, r);
            if tc <= 0.0 {
                continue;
            }
            let fc = if fill_x1 > x0 {
                capsule_cov(x, y, x0, fill_x1, cy, r).min(tc)
            } else {
                0.0
            };
            let mut pixel = [0; 4];
            let rem = (tc - fc).max(0.0);
            if rem > 0.0 {
                pixel = blend(pixel, ink, rem * track_opacity);
            }
            if fc > 0.0 {
                pixel = blend(pixel, accent, fc);
            }
            let i = (y * n + x) * 4;
            rgba[i..i + 4].copy_from_slice(&pixel);
        }
    }

    let Some(raw) = battery.level else {
        let scale = n as f32 / 16.0;
        let dh = (2.4 * scale).max(2.2);
        let dr = dh * 0.5;
        let dcy = text_zone_h as f32 * 0.5;
        let dw = (4.4 * scale).max(4.2);
        let gap = (2.2 * scale).max(2.0);
        let lx0 = (n as f32 - (dw * 2.0 + gap)) * 0.5;
        let rx0 = lx0 + dw + gap;
        for y in 0..text_zone_h {
            for x in 0..n {
                let cov = capsule_cov(x, y, lx0, lx0 + dw, dcy, dr).max(capsule_cov(x, y, rx0, rx0 + dw, dcy, dr));
                if cov > 0.0 {
                    let i = (y * n + x) * 4;
                    rgba[i..i + 4].copy_from_slice(&[ink[0], ink[1], ink[2], (cov * 180.0).round() as u8]);
                }
            }
        }
        return rgba;
    };

    let pct = raw.min(100);
    let label = if battery.charging && pct >= 100 {
        "FL".to_owned()
    } else {
        pct.to_string()
    };
    let bolt_w = if battery.charging {
        ((n * 46 + 80) / 160).max(5)
    } else {
        0
    };
    let bolt_gap = if battery.charging { (n / 16).max(1) } else { 0 };
    let max_text_w = n.saturating_sub(bolt_w + bolt_gap);
    let (bw, bh, sub) = dwrite_ink_box(max_text_w, text_zone_h, n, &label);
    let total_w = bw + bolt_gap + bolt_w;
    let dx0 = n.saturating_sub(total_w) / 2;
    let dy0 = text_zone_h.saturating_sub(bh) / 2;

    for y in 0..bh.min(text_zone_h.saturating_sub(dy0)) {
        for x in 0..bw.min(n.saturating_sub(dx0)) {
            let raw_a = sub[y * bw + x];
            if raw_a > 0 {
                let a = if light {
                    raw_a
                } else {
                    ((f32::from(raw_a) / 255.0).powf(0.72) * 255.0).round() as u8
                };
                let i = ((dy0 + y) * n + (dx0 + x)) * 4;
                rgba[i..i + 4].copy_from_slice(&[ink[0], ink[1], ink[2], a]);
            }
        }
    }

    if battery.charging {
        let bx0 = (dx0 + bw + bolt_gap).min(n.saturating_sub(bolt_w));
        let bh_bolt = (bh + 1).max((n * 9 + 8) / 16).min(text_zone_h);
        let by0 = text_zone_h.saturating_sub(bh_bolt) / 2;
        for ly in 0..bh_bolt {
            for lx in 0..bolt_w {
                let a = bolt_alpha(lx, ly, bolt_w, bh_bolt);
                if a > 0 {
                    let i = ((by0 + ly) * n + (bx0 + lx)) * 4;
                    rgba[i..i + 4].copy_from_slice(&[bolt_rgb[0], bolt_rgb[1], bolt_rgb[2], a]);
                }
            }
        }
    }

    rgba
}

fn icon(state: &Snapshot, size: u16) -> Vec<u8> {
    let target = lowest_battery(&[TrayBattery::read(state)]);
    let light = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.get_value::<u32, _>("SystemUsesLightTheme"))
        .is_ok_and(|v| v != 0);
    render_icon(target, size, light)
}

#[derive(Default)]
struct Alerts {
    low:  bool,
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

fn keyboard_tags(state: &KeyboardSnapshot, include_switches: bool) -> Vec<String> {
    let data = match (&state.connection, &state.data) {
        (Connection::Missing, _) => return vec!["未连接".into()],
        (Connection::Unresponsive, _) => return vec!["设备无响应".into()],
        (Connection::Online, None) => return vec!["正在读取…".into()],
        (Connection::Online, Some(data)) => data,
    };
    let polling = format!("{} Hz", data.params.polling_hz);
    let profile = data
        .active_slot
        .checked_sub(1)
        .and_then(|slot| state.slot_names.get(usize::from(slot)))
        .cloned()
        .unwrap_or_else(|| "配置未知".into());
    if !include_switches {
        return vec![polling, profile];
    }
    let rt = data.actuation.keys.values().any(|key| key.rt);
    vec![
        polling,
        if rt { "RT 开启" } else { "RT 关闭" }.into(),
        if data.params.win_lock {
            "Win 已锁"
        } else {
            "Win 未锁"
        }
        .into(),
        profile,
    ]
}

fn tray_menu_position(icon: ScreenRect, monitor: MonitorMetrics) -> (i32, i32, TRACK_POPUP_MENU_FLAGS) {
    let (x, y) = icon.center();
    let work = monitor.work_area;
    let gap = monitor.px(6.);
    if x < work.left {
        (work.left + gap, y, TPM_LEFTALIGN | TPM_VCENTERALIGN)
    } else if x >= work.right {
        (work.right - gap, y, TPM_RIGHTALIGN | TPM_VCENTERALIGN)
    } else if y < work.center().1 {
        (x, icon.bottom.max(work.top) + gap, TPM_CENTERALIGN | TPM_TOPALIGN)
    } else {
        (x, icon.top.min(work.bottom) - gap, TPM_CENTERALIGN | TPM_BOTTOMALIGN)
    }
}

fn show_tray_menu(tray: &TrayHandle, menu: &Menu) {
    let Ok(icon) = tray
        .icon_rect()
        .or_else(|_| cursor_position().map(|p| ScreenRect::from_origin(p, (0, 0))))
    else {
        return;
    };
    let (cx, cy) = icon.center();
    let (x, y, align) = tray_menu_position(icon, monitor_at_point(cx, cy));
    let hwnd = tray.message_hwnd();
    // 菜单与托盘窗口均由当前消息线程持有。
    unsafe {
        SetForegroundWindow(hwnd as _);
        let flags = align | TPM_RETURNCMD | TPM_NONOTIFY;
        let command = TrackPopupMenu(menu.hpopupmenu() as _, flags, x, y, 0, hwnd as _, null());
        if command > 0 {
            // 让 muda 在处理下一份设备快照前同步更新勾选状态并派发菜单事件。
            menu.attach_menu_subclass_for_hwnd(hwnd);
            SendMessageW(hwnd as _, WM_COMMAND, command as _, 0);
            menu.detach_menu_subclass_from_hwnd(hwnd);
        }
        PostMessageW(hwnd as _, WM_NULL, 0, 0);
    }
}

fn run() -> Result<()> {
    enable_per_monitor_v2();
    let Some(_lock) = launch::agent_instance()? else {
        return Ok(());
    };
    platform::register_events()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let (queue, mut state, thread) = worker::start(true);
    let (keyboard_queue, mut keyboard, keyboard_thread) = worker::keyboard::start(true)?;
    let (pad_queue, mut pads, pad_thread) = worker::gamepad::start()?;
    let mut pad_server = runtime.spawn(ipc::serve_gamepads(pad_queue.clone(), pads.clone()));
    let mut server = runtime.spawn(ipc::serve(queue.clone(), state.clone()));
    let mut keyboard_server = runtime.spawn(ipc::serve_keyboard(keyboard_queue.clone(), keyboard.clone()));
    let menu = Menu::new();
    let summary = MenuItem::new("RAZER · 正在读取…", false, None);
    let keyboard_summary = MenuItem::new("ATK · 正在读取…", false, None);
    let pad_summary = MenuItem::new("手柄 · 正在读取…", false, None);
    let open = MenuItem::new("打开 Periph", true, None);
    let refresh = MenuItem::new("刷新设备", true, None);
    let auto = CheckMenuItem::new("登录时启动", true, state.borrow().autostart, None);
    let quit = MenuItem::new("完全退出", true, None);
    menu.append_items(&[
        &summary,
        &keyboard_summary,
        &pad_summary,
        &PredefinedMenuItem::separator(),
        &open,
        &refresh,
        &auto,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;
    let mut flyout = Flyout::new().inspect_err(|e| eprintln!("创建托盘浮窗 {e}")).ok();
    let tooltip = if flyout.is_some() { "" } else { "Periph" };
    let (mut tray, events) =
        TrayHandle::create_with_guid(TrayConfig::new("Local\\Periph.Agent.Tray", tooltip), TRAY).context("创建托盘")?;
    let mut alerts = Alerts::default();
    let mut last_hover = Instant::now();
    let mut pending = Vec::new();
    let mut pending_keyboard = Vec::new();
    let mut pending_pads = Vec::new();
    let mut initial = true;
    loop {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if thread.is_finished()
            || server.is_finished()
            || keyboard_thread.is_finished()
            || keyboard_server.is_finished()
            || pad_thread.is_finished()
            || pad_server.is_finished()
        {
            break;
        }
        let mut action = None;
        while let Ok(event) = events.try_recv() {
            if let Some(flyout) = &mut flyout {
                flyout.on_event(event, Instant::now());
            }
            match event {
                TrayEvent::PrimaryClick => {
                    if let Err(e) = launch::desktop() {
                        tray.notify("Periph", &e.to_string());
                    }
                },
                TrayEvent::ContextMenu => show_tray_menu(&tray, &menu),
                TrayEvent::PointerEntered if last_hover.elapsed() > Duration::from_secs(3) => {
                    action.get_or_insert(Command::Refresh);
                    last_hover = Instant::now();
                },
                _ => {},
            }
        }
        // 菜单会同步切换复选状态，先取出命令，再处理可能覆盖它的设备快照。
        while let Ok(item) = MenuEvent::receiver().try_recv() {
            if item.id == quit.id() {
                action = Some(Command::Shutdown)
            } else if item.id == open.id() {
                if let Err(e) = launch::desktop() {
                    tray.notify("Periph", &e.to_string());
                }
            } else if item.id == refresh.id() {
                action = Some(Command::Refresh);
                let (tx, rx) = oneshot::channel();
                if pad_queue
                    .try_send((Request::new(1, 0, GamepadCommand::Refresh), tx))
                    .is_ok()
                {
                    pending_pads.push(rx);
                } else {
                    tray.notify("Periph", "手柄正在忙，请稍后重试");
                }
                let (tx, rx) = oneshot::channel();
                let request = KeyboardRequest::new(1, 0, KeyboardCommand::Refresh);
                if keyboard_queue.try_send((request, tx)).is_ok() {
                    pending_keyboard.push(rx);
                } else {
                    tray.notify("Periph", "键盘正在忙，请稍后重试");
                }
            } else if item.id == auto.id() {
                action = Some(Command::Autostart(auto.is_checked()))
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
                    tray.notify("Periph", &error);
                    auto.set_checked(reply.state.autostart)
                }
                false
            },
            Err(oneshot::error::TryRecvError::Empty) => true,
            _ => false,
        });
        pending_keyboard.retain_mut(|rx| match rx.try_recv() {
            Ok(reply) => {
                if let Some(error) = reply.error {
                    tray.notify("Periph", &error);
                }
                false
            },
            Err(oneshot::error::TryRecvError::Empty) => true,
            _ => false,
        });
        pending_pads.retain_mut(|rx| match rx.try_recv() {
            Ok(reply) => {
                if let Some(error) = reply.error.or(reply.state.error) {
                    tray.notify("Periph", &error);
                }
                false
            },
            Err(oneshot::error::TryRecvError::Empty) => true,
            _ => false,
        });
        let changed = initial
            || state.has_changed().unwrap_or(false)
            || keyboard.has_changed().unwrap_or(false)
            || pads.has_changed().unwrap_or(false);
        if changed {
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
            let keys = keyboard_tags(&keyboard.borrow_and_update(), true).join("  ·  ");
            summary.set_text(format!("RAZER  ·  {status}"));
            keyboard_summary.set_text(format!("ATK  ·  {}", keys.replace('&', "&&")));
            let online = pads
                .borrow_and_update()
                .devices
                .iter()
                .filter(|p| p.connection == Connection::Online)
                .count();
            pad_summary.set_text(format!("手柄  ·  {online} 只在线"));
            auto.set_checked(s.autostart);
            let size = tray_icon_size();
            let tooltip = if flyout.is_some() {
                String::new()
            } else {
                format!("{}\n{status}\n{}\n{keys}", s.model, vendor_atk::MODEL)
            };
            if let Err(e) = tray.update_rgba(icon(&s, size), size, size, &tooltip) {
                eprintln!("托盘图标 {e}")
            }
            if let Some(message) = alerts.check(&s) {
                tray.notify("Periph", &message);
            }
        }
        if let Some(view) = &mut flyout
            && let Err(e) = view.poll(&tray, &state, &keyboard, &pads, changed)
        {
            eprintln!("托盘浮窗 {e}");
            view.hide();
        }
        let timeout = flyout.as_ref().map_or(100, Flyout::wait_ms);
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, timeout, QS_ALLINPUT);
        }
    }
    if server.is_finished() {
        runtime.block_on(&mut server)??;
    }
    if keyboard_server.is_finished() {
        runtime.block_on(&mut keyboard_server)??;
    }
    if pad_server.is_finished() {
        runtime.block_on(&mut pad_server)??;
    }
    std::thread::sleep(Duration::from_millis(120));
    server.abort();
    keyboard_server.abort();
    pad_server.abort();
    drop(pad_queue);
    drop(queue);
    drop(keyboard_queue);
    drop(tray);
    drop(runtime);
    let _ = thread.join();
    let _ = keyboard_thread.join();
    let _ = pad_thread.join();
    Ok(())
}

fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    if let Err(e) = run() {
        eprintln!("Periph 后台启动失败 {e:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
#[path = "../tests/bin/periph-agent.rs"]
mod tests;
