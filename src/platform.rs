use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicU64};

use anyhow::{Context, Result, ensure};
use device_core::Preferences;
use device_core::macros::{Input, Step};
use device_core::profiles::Library;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use windows::Win32::System::Com::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;
use winreg::RegKey;
use winreg::enums::*;

pub mod custom;
pub mod gamepad;
#[cfg(feature = "desktop")]
pub mod programs;
mod start_menu;

#[cfg(feature = "desktop")]
pub mod window;

pub static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);
pub static CLICKED: AtomicBool = AtomicBool::new(false);
pub static KEYBOARD_TOPOLOGY: AtomicU64 = AtomicU64::new(0);
pub static MOUSE_TOPOLOGY: AtomicU64 = AtomicU64::new(0);

static LAST_INPUT: AtomicU64 = AtomicU64::new(0);
static LAST_BUTTON: AtomicU64 = AtomicU64::new(0);
static PRESSED: Mutex<BTreeSet<(isize, VIRTUAL_KEY, bool)>> = Mutex::new(BTreeSet::new());

thread_local! {
    static KEYBOARD_INPUTS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    static RECEIVER_INPUTS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn mark_input() {
    LAST_INPUT.store(unsafe { GetTickCount64() }, Relaxed);
}

pub fn idle_secs() -> u32 {
    let tick = LAST_INPUT.load(Relaxed);
    if tick == 0 {
        return 0;
    }
    (unsafe { GetTickCount64() }.saturating_sub(tick) / 1000) as u32
}

pub(crate) fn receiver_key_down(key: VIRTUAL_KEY) -> bool {
    PRESSED.lock().unwrap().iter().any(|&(_, vk, _)| vk == key)
}

pub(crate) fn clear_receiver_keys() {
    PRESSED.lock().unwrap().clear();
}

pub(crate) fn release_receiver_keys() -> Result<()> {
    release_pressed(|events| unsafe {
        SendInput(events.len() as u32, events.as_ptr(), size_of::<INPUT>() as i32) as usize
    })
}

fn release_pressed(send: impl FnOnce(&[INPUT]) -> usize) -> Result<()> {
    let mut pressed = PRESSED.lock().unwrap();
    if pressed.is_empty() {
        return Ok(());
    }
    let mut keys: Vec<_> = pressed.iter().copied().collect();
    // 先松开组合键的主键，最后松开修饰键。
    keys.sort_by_key(|&(_, key, _)| matches!(key, VK_LSHIFT..=VK_RMENU | VK_LWIN | VK_RWIN));
    let events: Vec<_> = keys
        .iter()
        .map(|&(_, key, extended)| key_event(key, extended, true))
        .collect();
    let sent = send(&events);
    for key in keys.into_iter().take(sent) {
        pressed.remove(&key);
    }
    ensure!(sent == events.len(), "未能松开全部鼠标按键，已暂停切换，请手动松开");
    Ok(())
}

fn key_event(key: VIRTUAL_KEY, extended: bool, up: bool) -> INPUT {
    let (flags, data) = match key {
        VK_LBUTTON => (if up { MOUSEEVENTF_LEFTUP } else { MOUSEEVENTF_LEFTDOWN }, 0),
        VK_RBUTTON => (if up { MOUSEEVENTF_RIGHTUP } else { MOUSEEVENTF_RIGHTDOWN }, 0),
        VK_MBUTTON => (
            if up {
                MOUSEEVENTF_MIDDLEUP
            } else {
                MOUSEEVENTF_MIDDLEDOWN
            },
            0,
        ),
        VK_XBUTTON1 | VK_XBUTTON2 => (
            if up { MOUSEEVENTF_XUP } else { MOUSEEVENTF_XDOWN },
            if key == VK_XBUTTON1 { XBUTTON1 } else { XBUTTON2 },
        ),
        _ => {
            return INPUT {
                r#type:    INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }
                            | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 },
                        ..Default::default()
                    },
                },
            };
        },
    };
    INPUT {
        r#type:    INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: u32::from(data),
                ..Default::default()
            },
        },
    }
}

fn macro_event(step: Step) -> Result<INPUT> {
    let up = matches!(step, Step::Up(_));
    match step {
        Step::Down(Input::Key(code)) | Step::Up(Input::Key(code)) => {
            let key = vendor_razer::virtual_key(code);
            ensure!(key != 0, "本机不支持按键 {}", Input::Key(code));
            let extended = matches!(code, 70 | 73..=84 | 88 | 101 | 0xE3 | 0xE4 | 0xE6 | 0xE7);
            Ok(key_event(key, extended, up))
        },
        Step::Down(Input::Mouse(id)) | Step::Up(Input::Mouse(id)) => {
            let buttons = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2];
            ensure!((1..=5).contains(&id), "鼠标按键编号无效");
            Ok(key_event(buttons[usize::from(id - 1)], false, up))
        },
        Step::Wheel(delta) => Ok(INPUT {
            r#type:    INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: MOUSEEVENTF_WHEEL,
                    mouseData: (i32::from(delta) * WHEEL_DELTA as i32) as u32,
                    ..Default::default()
                },
            },
        }),
        Step::Wait(_) => anyhow::bail!("等待步骤不产生输入"),
    }
}

pub(crate) fn send_macro_step(step: Step) -> Result<()> {
    let event = macro_event(step)?;
    let sent = unsafe { SendInput(1, &event, size_of::<INPUT>() as i32) };
    ensure!(sent == 1, "本地宏无法向当前窗口发送输入");
    Ok(())
}

fn input_blocks_switch(now: u64, down: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    if !PRESSED.lock().unwrap().is_empty() {
        return true;
    }
    let last = LAST_BUTTON.load(Relaxed);
    (last != 0 && now.saturating_sub(last) < 80) || [VK_LWIN, VK_RWIN, VK_MENU, VK_TAB].into_iter().any(down)
}

pub(crate) fn switch_input_active() -> bool {
    input_blocks_switch(unsafe { GetTickCount64() }, |vk| unsafe {
        GetAsyncKeyState(i32::from(vk)) < 0
    })
}

fn track_device(handle: HANDLE, arrival: bool) -> Option<&'static AtomicU64> {
    let id = handle as isize;
    if RECEIVER_INPUTS.with_borrow(|m| m.contains(&id)) {
        if arrival {
            return None;
        }
        RECEIVER_INPUTS.with_borrow_mut(|m| m.retain(|&h| h != id));
        PRESSED.lock().unwrap().retain(|&(device, ..)| device != id);
        return Some(&MOUSE_TOPOLOGY);
    }
    if KEYBOARD_INPUTS.with_borrow(|m| m.contains(&id)) {
        if arrival {
            return None;
        }
        KEYBOARD_INPUTS.with_borrow_mut(|m| m.retain(|&h| h != id));
        return Some(&KEYBOARD_TOPOLOGY);
    }
    if !arrival {
        return None;
    }
    let mut name = [0u16; 512];
    let mut len = name.len() as u32;
    let n = unsafe { GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, name.as_mut_ptr().cast(), &mut len) };
    if n as usize > name.len() {
        return None;
    }
    let path = String::from_utf16_lossy(&name[..n as usize]);
    if vendor_razer::matches_input(&path) {
        RECEIVER_INPUTS.with_borrow_mut(|m| m.push(id));
        mark_input();
        Some(&MOUSE_TOPOLOGY)
    } else if vendor_atk::matches_input(&path) {
        KEYBOARD_INPUTS.with_borrow_mut(|m| m.push(id));
        Some(&KEYBOARD_TOPOLOGY)
    } else {
        None
    }
}

pub struct Audio {
    meter: Option<IAudioMeterInformation>,
}

impl Audio {
    pub fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let mut audio = Self { meter: None };
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            audio.meter = Some(device.Activate(CLSCTX_ALL, None)?);
            Ok(audio)
        }
    }
    pub fn level(&self) -> Result<f32> {
        Ok(unsafe {
            self.meter
                .as_ref()
                .context("未连接播放设备")?
                .GetPeakValue()?
        })
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.meter = None;
        unsafe { CoUninitialize() }
    }
}

fn record_button_input(device: isize, key: VIRTUAL_KEY, extended: bool, down: bool) {
    let mut pressed = PRESSED.lock().unwrap();
    if down {
        pressed.insert((device, key, extended));
    } else {
        pressed.remove(&(device, key, extended));
    }
    LAST_BUTTON.store(unsafe { GetTickCount64() }, Relaxed);
}

fn record_keyboard_input(device: isize, input: RAWKEYBOARD) {
    // 改绑的 Esc、组合键等走接收器的键盘接口。区分两侧修饰键，重复按下只需一次松开。
    let extended = u32::from(input.Flags) & RI_KEY_E0 != 0;
    let key = match input.VKey {
        0 | 0xFF.. => return,
        VK_SHIFT if input.MakeCode == 0x36 => VK_RSHIFT,
        VK_SHIFT => VK_LSHIFT,
        VK_CONTROL if extended => VK_RCONTROL,
        VK_CONTROL => VK_LCONTROL,
        VK_MENU if extended => VK_RMENU,
        VK_MENU => VK_LMENU,
        key => key,
    };
    mark_input();
    record_button_input(device, key, extended, u32::from(input.Flags) & RI_KEY_BREAK == 0);
}

fn record_mouse_input(device: isize, dx: i32, dy: i32, buttons: u32) {
    if dx == 0 && dy == 0 && buttons == 0 {
        return;
    }
    mark_input();
    if buttons == 0 {
        return;
    }
    for (key, down, up) in [
        (VK_LBUTTON, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP),
        (VK_RBUTTON, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP),
        (VK_MBUTTON, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP),
        (VK_XBUTTON1, RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_4_UP),
        (VK_XBUTTON2, RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_BUTTON_5_UP),
    ] {
        if buttons & (down | up) != 0 {
            record_button_input(device, key, false, buttons & up == 0);
        }
        if buttons & down != 0 {
            CLICKED.store(true, Relaxed);
        }
    }
}

unsafe extern "system" fn events(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_INPUT_DEVICE_CHANGE => {
                if let Some(counter) = track_device(l as HANDLE, w == GIDC_ARRIVAL as usize) {
                    counter.fetch_add(1, Relaxed);
                }
            },
            WM_POWERBROADCAST if w == PBT_POWERSETTINGCHANGE as usize && l != 0 => {
                let event = &*(l as *const POWERBROADCAST_SETTING);
                if event.DataLength == 4 {
                    DISPLAY_OFF.store(event.Data[0] == 0, Relaxed);
                }
            }
            WM_INPUT => {
                let mut raw = RAWINPUT::default();
                let mut size = size_of::<RAWINPUT>() as u32;
                if GetRawInputData(
                    l as _,
                    RID_INPUT,
                    (&raw mut raw).cast(),
                    &mut size,
                    size_of::<RAWINPUTHEADER>() as u32,
                ) != u32::MAX
                    && RECEIVER_INPUTS.with_borrow(|m| m.contains(&(raw.header.hDevice as isize)))
                {
                    let device = raw.header.hDevice as isize;
                    match raw.header.dwType {
                        RIM_TYPEMOUSE => {
                            let mouse = raw.data.mouse;
                            record_mouse_input(
                                device,
                                mouse.lLastX,
                                mouse.lLastY,
                                mouse.Anonymous.Anonymous.usButtonFlags.into(),
                            );
                        }
                        RIM_TYPEKEYBOARD => record_keyboard_input(device, raw.data.keyboard),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

pub fn register_events() -> Result<()> {
    unsafe {
        let cls = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("PeriphEvents"),
            lpfnWndProc: Some(events),
            ..Default::default()
        };
        ensure!(RegisterClassW(&cls) != 0, "注册事件窗口失败");
        let window = CreateWindowExW(
            0,
            cls.lpszClassName,
            null(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            cls.hInstance,
            null(),
        );
        ensure!(!window.is_null(), "创建事件窗口失败");

        let mouse = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage:     2,
            dwFlags:     RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
            hwndTarget:  window,
        };

        let inputs = [mouse, RAWINPUTDEVICE { usUsage: 6, ..mouse }];

        ensure!(
            RegisterRawInputDevices(inputs.as_ptr(), inputs.len() as u32, size_of::<RAWINPUTDEVICE>() as u32) != 0,
            "注册设备通知失败"
        );
        let mut count = 0;
        let size = size_of::<RAWINPUTDEVICELIST>() as u32;
        if GetRawInputDeviceList(null_mut(), &mut count, size) == 0 {
            let mut devices = vec![RAWINPUTDEVICELIST::default(); count as usize];
            let n = GetRawInputDeviceList(devices.as_mut_ptr(), &mut count, size);
            if n != u32::MAX {
                for dev in devices
                    .iter()
                    .take(n as usize)
                    .filter(|d| matches!(d.dwType, RIM_TYPEMOUSE | RIM_TYPEKEYBOARD))
                {
                    track_device(dev.hDevice, true);
                }
            }
        }
        ensure!(
            RegisterPowerSettingNotification(
                window,
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE
            ) != 0,
            "注册显示器通知失败"
        );
    }
    Ok(())
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const KEY: &str = "Periph";

pub fn autostart() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>(KEY))
        .is_ok()
}

pub fn set_autostart(on: bool) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if on {
        let path = std::env::current_exe()?.with_file_name("periph-agent.exe");
        ensure!(path.is_file(), "缺少 periph-agent.exe");
        key.set_value(KEY, &format!("\"{}\"", path.display()))?;
    } else if autostart() {
        key.delete_value(KEY)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Foreground {
    Process(u32),
    StartMenu,
}

impl Foreground {
    pub(crate) fn detect() -> Option<Self> {
        let mut pid = 0;
        unsafe {
            let hwnd = GetForegroundWindow();
            if !hwnd.is_null() {
                GetWindowThreadProcessId(hwnd, &mut pid);
            }
        }
        Self::from_window(pid, start_menu::visible())
    }

    pub(crate) fn from_window(pid: u32, menu_visible: bool) -> Option<Self> {
        // 游戏可能仍持有前台窗口，开始菜单显示时优先匹配菜单。
        if menu_visible {
            Some(Self::StartMenu)
        } else {
            (pid != 0).then_some(Self::Process(pid))
        }
    }

    pub(crate) fn path(self) -> Option<String> {
        match self {
            Self::StartMenu => Some(start_menu::path()),
            Self::Process(pid) => process_path(pid),
        }
    }
}

fn process_path(pid: u32) -> Option<String> {
    use windows_sys::Win32::System::Threading::*;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut name = vec![0u16; 32768];
        let mut len = name.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        (ok != 0).then(|| String::from_utf16_lossy(&name[..len as usize]))
    }
}

pub(crate) fn settings_path(file: &str) -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("缺少 LOCALAPPDATA")?)
            .join("Periph")
            .join(file),
    )
}

pub fn load() -> Result<Preferences> {
    let path = settings_path("settings.json")?;
    if !path.exists() {
        return Ok(Preferences::default());
    }
    let prefs: Preferences = serde_json::from_slice(&fs::read(path)?)?;
    prefs.validate()?;
    Ok(prefs)
}

pub fn save(prefs: &Preferences) -> Result<()> {
    prefs.validate()?;
    save_json(settings_path("settings.json")?, prefs)
}

const MAX_CONFIG_BYTES: usize = 768 * 1024;

pub fn load_library() -> Result<Library> {
    let path = settings_path("profiles.json")?;
    match path.metadata() {
        Ok(info) => ensure!(info.len() <= MAX_CONFIG_BYTES as u64, "本地配置文件过大"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Library::default()),
        Err(e) => return Err(e.into()),
    }
    let bytes = fs::read(path)?;
    ensure!(bytes.len() <= MAX_CONFIG_BYTES, "本地配置文件过大");
    let library: Library = serde_json::from_slice(&bytes)?;
    library.validate()?;
    Ok(library)
}

pub fn save_library(library: &Library) -> Result<()> {
    library.validate()?;
    save_json(settings_path("profiles.json")?, library)
}

pub(crate) fn save_json(path: PathBuf, data: &impl serde::Serialize) -> Result<()> {
    let body = serde_json::to_string_pretty(data)?.replace('\n', "\r\n");
    ensure!(
        body.len() <= MAX_CONFIG_BYTES,
        "配置文件超过 768 KB，请减少配置或宏数量"
    );
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("new");
    fs::write(&tmp, body)?;
    fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/platform.rs"]
mod tests;
