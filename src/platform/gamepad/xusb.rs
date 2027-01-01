use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::{io, thread};

use anyhow::{Result, ensure};
use device_core::gamepad::{Battery, Button, ChargeStatus, Gamepad, Input, Transport};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW,
    CR_SUCCESS,
};
use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE};
use windows_sys::Win32::System::IO::{
    CancelIoEx,
    DeviceIoControl,
    GetOverlappedResult,
    GetOverlappedResultEx,
    OVERLAPPED,
};
use windows_sys::core::GUID;

const XUSB: GUID = GUID::from_u128(0xEC87F1E3_C13B_4100_B5F7_8B84D54260CB);
const GET_STATE: u32 = 0x8000E00C;
const GET_BATTERY: u32 = 0x8000E018;

fn unique_path(list: &[u16]) -> Option<String> {
    let mut paths = list.split(|&ch| ch == 0).filter(|s| !s.is_empty());
    let path = paths.next()?;
    if paths.next().is_some() {
        return None;
    }
    String::from_utf16(path).ok()
}

pub(super) fn open(pad: &Gamepad) -> Option<File> {
    if pad.transport != Transport::Bluetooth || pad.model.is_sony() {
        return None;
    }
    interface(pad)
}

fn interface(pad: &Gamepad) -> Option<File> {
    // 仅查当前 HID 实例的 XUSB 接口，避免同款手柄之间按枚举顺序串台。
    let id = super::instance_id(&pad.path)?;
    let mut size = 0;
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    if unsafe { CM_Get_Device_Interface_List_SizeW(&mut size, &XUSB, id.as_ptr(), flags) } != CR_SUCCESS || size <= 1 {
        return None;
    }
    let mut list = vec![0u16; size as usize];
    if unsafe { CM_Get_Device_Interface_ListW(&XUSB, id.as_ptr(), list.as_mut_ptr(), size, flags) } != CR_SUCCESS {
        return None;
    }
    let path = unique_path(&list)?;
    if super::instance_id(&path)? != id {
        return None;
    }
    // GET_STATE 的访问位要求共享读写句柄。本模块仅查询状态，不发送输出报告。
    OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OVERLAPPED)
        .open(path)
        .ok()
}

fn query<const N: usize>(file: &File, code: u32, request: &[u8]) -> Result<[u8; N]> {
    let handle = file.as_raw_handle();
    let mut bytes = [0u8; N];
    let mut op = OVERLAPPED::default();
    let mut length = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            code,
            request.as_ptr().cast(),
            request.len() as u32,
            bytes.as_mut_ptr().cast(),
            bytes.len() as u32,
            &mut length,
            &mut op,
        )
    };
    if ok == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
            return Err(error.into());
        }
        if unsafe { GetOverlappedResultEx(handle, &op, &mut length, 250, 0) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(WAIT_TIMEOUT as i32) {
                unsafe {
                    CancelIoEx(handle, &op);
                    GetOverlappedResult(handle, &op, &mut length, 1);
                }
            }
            return Err(error.into());
        }
    }
    ensure!(length as usize == bytes.len(), "Xbox 状态长度不匹配");
    Ok(bytes)
}

fn battery_level([minor, major, kind, level]: [u8; 4]) -> Option<u8> {
    // XInput 只定义四档。沿用 SDL 的估值，排除断开、纯有线及未知电池类型。
    if major != 1 || minor < 2 || !matches!(kind, 2 | 3) {
        return None;
    }
    [10, 40, 70, 100].get(usize::from(level)).copied()
}

pub(super) fn battery(pad: &Gamepad) -> Option<Battery> {
    let file = interface(pad)?;
    let level = battery_level(query(&file, GET_BATTERY, &[2, 1, 0, 0]).ok()?)?;
    Some(Battery {
        level,
        status: ChargeStatus::Unknown,
        updated: device_core::timestamp(),
    })
}

fn parse(data: &[u8; 29], mut supported: u32) -> Result<Input> {
    use Button::*;
    // 请求 1.1 布局时，驱动仍会返回自己的协议版本，例如 Xbox Series 蓝牙的 1.3。
    let version = u16::from_le_bytes([data[0], data[1]]);
    ensure!((0x0101..=0x01FF).contains(&version), "不支持的 Xbox 蓝牙状态格式");
    ensure!(data[2] == 1, "Xbox 蓝牙手柄已断开");
    let raw = u16::from_le_bytes([data[11], data[12]]);
    let mut buttons = 0;
    for (bit, key) in [
        (0x0001, Up),
        (0x0002, Down),
        (0x0004, Left),
        (0x0008, Right),
        (0x0010, Start),
        (0x0020, Select),
        (0x0040, L3),
        (0x0080, R3),
        (0x0100, L1),
        (0x0200, R1),
        (0x1000, South),
        (0x2000, East),
        (0x4000, West),
        (0x8000, North),
    ] {
        supported |= key.bit();
        if raw & bit != 0 {
            buttons |= key.bit();
        }
    }
    // 不同驱动可能过滤系统键。仅在本次连接实际收到相应位后标记可用。
    if raw & 0x0400 != 0 {
        buttons |= Home.bit();
    }
    if data[28] & 1 != 0 {
        buttons |= Share.bit();
    }
    let axis = |i: usize| {
        let v = i16::from_le_bytes([data[i], data[i + 1]]);
        f32::from(v) / if v < 0 { 32768. } else { 32767. }
    };
    Ok(Input {
        buttons,
        supported: supported | buttons,
        left: [axis(15), axis(17)],
        right: [axis(19), axis(21)],
        triggers: [f32::from(data[13]) / 255., f32::from(data[14]) / 255.],
    })
}

pub(super) fn monitor(file: File, stop: &AtomicBool, mut emit: impl FnMut(Input)) -> Result<()> {
    let mut supported = 0;
    while !stop.load(Ordering::Relaxed) {
        let input = parse(&query(&file, GET_STATE, &[1, 1, 0])?, supported)?;
        supported = input.supported;
        if stop.load(Ordering::Relaxed) {
            break;
        }
        emit(input);
        thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/platform/gamepad/xusb.rs"]
mod tests;
