use anyhow::{Context, Result, ensure};
use device_core::{Preferences, profiles::Library};
use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};
use windows::Win32::{
    Media::Audio::{
        Endpoints::IAudioMeterInformation, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia,
        eRender,
    },
    System::Com::*,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW, Power::*, SystemInformation::GetTickCount64,
            SystemServices::GUID_CONSOLE_DISPLAY_STATE,
        },
        UI::{Input::*, WindowsAndMessaging::*},
    },
    core::w,
};
use winreg::{RegKey, enums::*};

mod start_menu;

#[cfg(feature = "desktop")]
pub mod window;

pub static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);
pub static CLICKED: AtomicBool = AtomicBool::new(false);
pub static TOPOLOGY: AtomicU64 = AtomicU64::new(0);

static LAST_INPUT: AtomicU64 = AtomicU64::new(0);

static LAST_BUTTON: AtomicU64 = AtomicU64::new(0);

thread_local! {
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

pub(crate) fn recent_button_input() -> bool {

    let last = LAST_BUTTON.load(Relaxed);

    let now = unsafe {

        GetTickCount64()
    };

    last != 0 && now.saturating_sub(last) < 80
}

fn track_receiver(handle: HANDLE, arrival: bool) -> bool {
    let id = handle as isize;

    let known = RECEIVER_INPUTS.with_borrow(|m| m.contains(&id));
    if known == arrival {
        return false;
    }
    if arrival {
        let mut name = [0u16; 512];
        let mut len = name.len() as u32;
        let n = unsafe {
            GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, name.as_mut_ptr().cast(), &mut len)
        };
        if n == u32::MAX
            || n as usize > name.len()
            || !vendor_razer::matches_input(&String::from_utf16_lossy(&name[..n as usize]))
        {
            return false;
        }
        RECEIVER_INPUTS.with_borrow_mut(|m| m.push(id));
        mark_input();
    } else {
        RECEIVER_INPUTS.with_borrow_mut(|m| m.retain(|&h| h != id));
    }
    true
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

fn record_button_input() {

    let now = unsafe {

        GetTickCount64()
    };

    LAST_INPUT.store(now, Relaxed);

    LAST_BUTTON.store(now, Relaxed);
}

fn record_mouse_input(dx: i32, dy: i32, buttons: u32) {
    if dx == 0 && dy == 0 && buttons == 0 {
        return;
    }
    let down = RI_MOUSE_LEFT_BUTTON_DOWN
        | RI_MOUSE_RIGHT_BUTTON_DOWN
        | RI_MOUSE_MIDDLE_BUTTON_DOWN
        | RI_MOUSE_BUTTON_4_DOWN
        | RI_MOUSE_BUTTON_5_DOWN;

    let up = RI_MOUSE_LEFT_BUTTON_UP
        | RI_MOUSE_RIGHT_BUTTON_UP
        | RI_MOUSE_MIDDLE_BUTTON_UP
        | RI_MOUSE_BUTTON_4_UP
        | RI_MOUSE_BUTTON_5_UP;

    if buttons & (down | up) != 0 {

        record_button_input();
    } else {

        mark_input();
    }
    if buttons & down != 0 {
        CLICKED.store(true, Relaxed);
    }
}

unsafe extern "system" fn events(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {

    unsafe {

        match msg {
            WM_INPUT_DEVICE_CHANGE if track_receiver(l as HANDLE, w == GIDC_ARRIVAL as usize) => {
                TOPOLOGY.fetch_add(1, Relaxed);
            }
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
                    match raw.header.dwType {
                        RIM_TYPEMOUSE => {
                            let mouse = raw.data.mouse;
                            record_mouse_input(
                                mouse.lLastX,
                                mouse.lLastY,
                                mouse.Anonymous.Anonymous.usButtonFlags.into(),
                            );
                        }
                        // 鼠标改绑的 Esc 等走接收器的键盘接口，只需要事件时间。
                        RIM_TYPEKEYBOARD => record_button_input(),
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
            lpszClassName: w!("PeripheralCenterEvents"),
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
                    track_receiver(dev.hDevice, true);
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
const KEY: &str = "PeripheralCenter";

pub fn autostart() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>(KEY))
        .is_ok()
}

pub fn set_autostart(on: bool) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if on {
        let path = std::env::current_exe()?.with_file_name("agent.exe");
        ensure!(path.is_file(), "缺少 agent.exe");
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

fn settings_path(file: &str) -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("缺少 LOCALAPPDATA")?)
            .join("PeripheralCenter")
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

fn save_json(path: PathBuf, data: &impl serde::Serialize) -> Result<()> {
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
