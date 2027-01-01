use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use device_core::gamepad::{Button, Gamepad, Input, Model, Transport};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress,
    LOAD_LIBRARY_SEARCH_APPLICATION_DIR,
    LOAD_LIBRARY_SEARCH_SYSTEM32,
    LoadLibraryExW,
};
use windows_sys::core::{s, w};
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};

const GAMEPAD: u32 = 0x00040000;
const SYSTEM_BUTTON: u32 = 0x00200000;
const SYSTEM_KEYS: u32 = Button::Home.bit() | Button::Share.bit();
const NO_READING: HRESULT = HRESULT(0x838A0003u32 as i32);
const TOO_OLD: HRESULT = HRESULT(0x838A0004u32 as i32);

// Microsoft.GameInput 的 native/include/v4/GameInput.h。只声明读取用到的接口，保留未用方法的槽位。
type Raw = *mut c_void;
type DeviceId = [u8; 32];
type Initialize = unsafe extern "system" fn(*const GUID, *mut Option<GameInput>) -> HRESULT;
type Callback = unsafe extern "system" fn(u64, Raw, u32, Raw);

#[derive(Clone)]
#[repr(transparent)]
struct GameInput(IUnknown);

unsafe impl Interface for GameInput {
    type Vtable = GameInputTable;

    const IID: GUID = GUID::from_u128(0xF2DAAE4C_4D21_4250_8953_4F791E6279AB);
}

#[repr(C)]
struct GameInputTable {
    base:            IUnknown_Vtbl,
    timestamp:       usize,
    current:         unsafe extern "system" fn(Raw, u32, Raw, *mut Option<Reading>) -> HRESULT,
    next:            unsafe extern "system" fn(Raw, Raw, u32, Raw, *mut Option<Reading>) -> HRESULT,
    unused:          [usize; 2],
    register_device: unsafe extern "system" fn(Raw, Raw, u32, Raw, Callback, *mut u64) -> HRESULT,
    unregister:      unsafe extern "system" fn(Raw, u64) -> bool,
    dispatcher:      usize,
    find:            unsafe extern "system" fn(Raw, *const DeviceId, *mut Option<Device>) -> HRESULT,
    find_path:       usize,
    background:      unsafe extern "system" fn(Raw, bool),
}

#[derive(Clone)]
#[repr(transparent)]
struct Device(IUnknown);

unsafe impl Interface for Device {
    type Vtable = DeviceTable;

    const IID: GUID = GUID::from_u128(0x4420F01D_8918_49D4_B302_DBEAD986105F);
}

#[repr(C)]
struct DeviceTable {
    base:           IUnknown_Vtbl,
    vendor:         unsafe extern "system" fn(Raw) -> u16,
    product:        unsafe extern "system" fn(Raw) -> u16,
    description:    [usize; 4],
    id:             unsafe extern "system" fn(Raw, *mut DeviceId),
    properties:     [usize; 4],
    system_buttons: unsafe extern "system" fn(Raw) -> u32,
    lighting:       [usize; 2],
    container:      unsafe extern "system" fn(Raw, *mut GUID),
    name:           usize,
    path:           unsafe extern "system" fn(Raw, u32, *mut u8) -> u32,
    other_inputs:   [usize; 12],
    gamepad_info:   unsafe extern "system" fn(Raw, *mut GamepadInfo) -> bool,
    other_info:     [usize; 10],
    connected:      unsafe extern "system" fn(Raw) -> bool,
}

#[derive(Clone)]
#[repr(transparent)]
struct Reading(IUnknown);

unsafe impl Interface for Reading {
    type Vtable = ReadingTable;

    const IID: GUID = GUID::from_u128(0x0DFAA2A2_688B_4A9C_A3A9_0FEB4F90EE12);
}

#[repr(C)]
struct ReadingTable {
    base:          IUnknown_Vtbl,
    other_inputs:  [usize; 15],
    gamepad:       unsafe extern "system" fn(Raw, *mut State) -> bool,
    other_reports: [usize; 2],
    system:        unsafe extern "system" fn(Raw, *mut u32) -> bool,
}

#[derive(Default)]
#[repr(C)]
struct GamepadInfo {
    layout:        u32,
    labels:        [u32; 26],
    extra_buttons: u32,
    extra_axes:    u32,
}

#[derive(Default)]
#[repr(C)]
struct State {
    buttons:  u32,
    triggers: [f32; 2],
    left:     [f32; 2],
    right:    [f32; 2],
}

const _: () = assert!(size_of::<GamepadInfo>() == 116 && size_of::<State>() == 28);

impl State {
    fn input(&self, supported: u32, system: u32) -> Input {
        Input {
            buttons: buttons(self.buttons, system) & supported,
            supported,
            left: self.left,
            right: self.right,
            triggers: self.triggers,
        }
    }
}

fn buttons(raw: u32, system: u32) -> u32 {
    use Button::*;
    let mut result = 0;
    for (mask, key) in [
        (0x01, Start),
        (0x02, Select),
        (0x04, South),
        (0x08, East),
        (0x10, West),
        (0x20, North),
        (0x40, Up),
        (0x80, Down),
        (0x100, Left),
        (0x200, Right),
        (0x400, L1),
        (0x800, R1),
        (0x1000, L3),
        (0x2000, R3),
        (0x10000, L2),
        (0x20000, R2),
    ] {
        if raw & mask != 0 {
            result |= key.bit();
        }
    }
    if system & 1 != 0 {
        result |= Home.bit();
    }
    if system & 2 != 0 {
        result |= Share.bit();
    }
    result
}

impl GameInput {
    fn open() -> Result<Self> {
        // DLL 的生命周期需覆盖所有读取线程和 GameInput 的内部分发线程。
        static INITIALIZE: Mutex<Option<Initialize>> = Mutex::new(None);
        let mut initialize = INITIALIZE.lock().unwrap();
        let mut input = None;
        unsafe {
            if let Some(create) = *initialize {
                create(&Self::IID, &mut input).ok().context("初始化 GameInput 失败")?;
                return input.context("无法创建 GameInput 接口");
            }
            let value = if cfg!(target_arch = "x86") {
                "RedistDirX86"
            } else {
                "RedistDir"
            };
            let installed = RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey_with_flags(r"SOFTWARE\Microsoft\GameInput", KEY_READ | KEY_WOW64_32KEY)
                .and_then(|key| key.get_value::<String, _>(value))
                .ok()
                .map(PathBuf::from)
                .filter(|dir| dir.is_absolute())
                .map(|dir| {
                    dir.join("GameInputRedist.dll")
                        .as_os_str()
                        .encode_wide()
                        .chain([0])
                        .collect::<Vec<_>>()
                });
            let mut candidates = vec![
                (w!("GameInputRedist.dll"), LOAD_LIBRARY_SEARCH_SYSTEM32),
                (w!("GameInput.dll"), LOAD_LIBRARY_SEARCH_SYSTEM32),
            ];
            if let Some(path) = &installed {
                candidates.push((path.as_ptr(), LOAD_LIBRARY_SEARCH_SYSTEM32));
            }
            candidates.push((
                w!("GameInputRedist.dll"),
                LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            ));
            for (name, location) in candidates {
                let module = LoadLibraryExW(name, null_mut(), location);
                if module.is_null() {
                    continue;
                }
                if let Some(proc) = GetProcAddress(module, s!("GameInputInitialize")) {
                    let create = std::mem::transmute::<unsafe extern "system" fn() -> isize, Initialize>(proc);
                    if create(&Self::IID, &mut input).is_ok()
                        && let Some(instance) = input
                    {
                        *initialize = Some(create);
                        return Ok(instance);
                    }
                }
                FreeLibrary(module);
            }
        }
        bail!("请安装 Microsoft.GameInput 4 或更新版本附带的 GameInputRedist.msi 后重试 Xbox 输入检测")
    }

    fn read(&self, device: &Device, kind: u32, previous: Option<&Reading>) -> Result<Option<Reading>> {
        let api = self.vtable();
        let mut reading = None;
        if let Some(prev) = previous {
            let hr = unsafe { (api.next)(self.as_raw(), prev.as_raw(), kind, device.as_raw(), &mut reading) };
            if hr != TOO_OLD {
                if hr == NO_READING {
                    return Ok(None);
                }
                hr.ok().context("读取 Xbox 手柄变化失败")?;
                return Ok(reading);
            }
        }
        let hr = unsafe { (api.current)(self.as_raw(), kind, device.as_raw(), &mut reading) };
        if hr != NO_READING {
            hr.ok().context("读取 Xbox 手柄状态失败")?;
        }
        Ok(reading)
    }
}

struct Endpoint {
    path:      String,
    container: u128,
}

type Change = (DeviceId, Option<Endpoint>);

struct CallbackContext {
    model:  Model,
    sender: Sender<Change>,
}

fn compatible(model: Model, vid: u16, pid: u16) -> bool {
    // 驱动可能返回 02FF 等软件 PID，只有明确识别出其他型号时才按 PID 排除。
    vid == 0x045E
        && super::model_for(vid, pid, Transport::Usb)
            .or_else(|| super::model_for(vid, pid, Transport::Bluetooth))
            .is_none_or(|known| known == model)
}

unsafe extern "system" fn changed(_: u64, context: Raw, event: u32, raw: Raw) {
    if event > 1 {
        return;
    }
    unsafe {
        let Some(device) = Device::from_raw_borrowed(&raw) else {
            return;
        };
        let context = &*context.cast::<CallbackContext>();
        let api = device.vtable();
        if !compatible(context.model, (api.vendor)(raw), (api.product)(raw)) {
            return;
        }
        let mut id = [0; 32];
        (api.id)(raw, &mut id);
        let endpoint = if event == 0 {
            let mut container = GUID::zeroed();
            (api.container)(raw, &mut container);
            let size = (api.path)(raw, 0, null_mut());
            let mut path = String::new();
            if (2..=131072).contains(&size) {
                let mut buf = vec![0; size as usize];
                if (api.path)(raw, size, buf.as_mut_ptr()) == size {
                    buf.pop();
                    path = String::from_utf8(buf).unwrap_or_default();
                }
            }
            Some(Endpoint {
                path,
                container: container.to_u128(),
            })
        } else {
            None
        };
        let _ = context.sender.send((id, endpoint));
    }
}

struct Registration<'a> {
    input:    &'a GameInput,
    token:    u64,
    _context: &'a CallbackContext,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        // 在非回调线程注销会等待正在执行的回调完成，之后才能释放 context。
        unsafe { (self.input.vtable().unregister)(self.input.as_raw(), self.token) };
    }
}

fn update(sources: &mut HashMap<DeviceId, Endpoint>, rx: &Receiver<Change>) -> bool {
    let mut changed = false;
    for (id, endpoint) in rx.try_iter() {
        if let Some(endpoint) = endpoint {
            sources.insert(id, endpoint);
        } else {
            sources.remove(&id);
        }
        changed = true;
    }
    changed
}

fn select(pad: &Gamepad, devices: &HashMap<DeviceId, Endpoint>) -> Result<Option<DeviceId>> {
    let mut paths = devices
        .iter()
        .filter(|(_, d)| !pad.path.is_empty() && d.path.eq_ignore_ascii_case(&pad.path));
    if let Some((id, _)) = paths.next() {
        ensure!(paths.next().is_none(), "多个 Xbox 输入源共用同一接口");
        return Ok(Some(*id));
    }
    let Some(container) = pad
        .container
        .filter(|&id| !matches!(id, 0 | 0x00000000_0000_0000_FFFF_FFFFFFFFFFFF))
    else {
        return Ok(None);
    };
    let mut matches = devices.iter().filter(|(_, d)| d.container == container);
    let id = matches.next().map(|(id, _)| *id);
    ensure!(matches.next().is_none(), "无法区分同一容器下的 Xbox 输入源");
    Ok(id)
}

pub(super) fn monitor(pad: &Gamepad, stop: &AtomicBool, background: bool, mut emit: impl FnMut(Input)) -> Result<()> {
    let input = match GameInput::open() {
        Ok(input) => input,
        Err(error) => {
            if let Some(file) = super::xusb::open(pad) {
                return super::xusb::monitor(file, stop, emit);
            }
            return Err(error);
        },
    };
    let mut devices = HashMap::new();
    let (sender, rx) = mpsc::channel();
    let context = CallbackContext {
        model: pad.model,
        sender,
    };
    let mut token = 0;
    let api = input.vtable();
    unsafe {
        let context = std::ptr::from_ref(&context).cast_mut().cast();
        (api.register_device)(input.as_raw(), null_mut(), GAMEPAD, context, changed, &mut token)
            .ok()
            .context("注册 Xbox 输入源通知失败")?;
    }
    let _registration = Registration {
        input: &input,
        token,
        _context: &context,
    };
    let start = Instant::now();
    let mut last_change = start;
    let mut try_xusb = pad.transport == Transport::Bluetooth;
    // v4 异步枚举，等同一批到达通知收齐再判断容器是否唯一。
    let id = loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if update(&mut devices, &rx) {
            last_change = Instant::now();
        }
        if last_change.elapsed() >= Duration::from_millis(100)
            && let Some(id) = select(pad, &devices)?
        {
            break id;
        }
        if try_xusb && start.elapsed() >= Duration::from_millis(400) {
            try_xusb = false;
            if let Some(file) = super::xusb::open(pad) {
                drop(_registration);
                return super::xusb::monitor(file, stop, emit);
            }
        }
        if start.elapsed() >= Duration::from_secs(3) {
            if pad.transport == Transport::Usb && pad.hid_pid == 0 {
                bail!("已识别 Xbox USB 设备，Windows 未提供对应的游戏手柄输入接口");
            }
            bail!("找不到这只 Xbox 手柄对应的输入源");
        }
        thread::sleep(Duration::from_millis(10));
    };
    let mut device = None;
    unsafe { (api.find)(input.as_raw(), &id, &mut device) }
        .ok()
        .context("获取 Xbox 输入源失败")?;
    let device = device.context("Xbox 手柄已断开")?;
    // 终端窗口属于宿主进程。枚举后再启用后台读取，让 CLI 首帧反映手柄当前状态。
    if background {
        unsafe { (api.background)(input.as_raw(), true) };
    }
    let mut info = GamepadInfo::default();
    ensure!(
        unsafe { (device.vtable().gamepad_info)(device.as_raw(), &mut info) },
        "无法取得 Xbox 手柄布局"
    );
    let mut supported = buttons(info.layout, unsafe {
        (device.vtable().system_buttons)(device.as_raw())
    });
    let mut gamepad = None;
    let mut system = None;
    let mut state = State::default();
    let mut system_buttons = 0;
    while !stop.load(Ordering::Relaxed) {
        if update(&mut devices, &rx) {
            ensure!(select(pad, &devices)? == Some(id), "Xbox 手柄的输入源已变化");
        }
        ensure!(
            unsafe { (device.vtable().connected)(device.as_raw()) },
            "Xbox 手柄已断开"
        );
        for (kind, cursor) in [(GAMEPAD, &mut gamepad), (SYSTEM_BUTTON, &mut system)] {
            if kind == SYSTEM_BUTTON && supported & SYSTEM_KEYS == 0 {
                continue;
            }
            while !stop.load(Ordering::Relaxed) {
                let result = input.read(&device, kind, cursor.as_ref());
                if kind == GAMEPAD {
                    let Some(reading) = result? else { break };
                    ensure!(
                        unsafe { (reading.vtable().gamepad)(reading.as_raw(), &mut state) },
                        "Xbox 手柄状态无效"
                    );
                    *cursor = Some(reading);
                } else {
                    match result {
                        Ok(None) => break,
                        Ok(Some(reading))
                            if unsafe { (reading.vtable().system)(reading.as_raw(), &mut system_buttons) } =>
                        {
                            *cursor = Some(reading);
                        },
                        _ => {
                            // 部分运行库不开放系统按键，普通按键、扳机及摇杆仍可读取。
                            supported &= !SYSTEM_KEYS;
                            emit(state.input(supported, 0));
                            break;
                        },
                    }
                }
                emit(state.input(supported, system_buttons));
            }
        }
        thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/platform/gamepad/xbox.rs"]
mod tests;
