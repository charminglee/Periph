use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{io, thread};

use anyhow::{Result, bail, ensure};
use device_core::gamepad::{Battery, Button, ChargeStatus, Input, Transport};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES,
    HIDP_CAPS,
    HIDP_STATUS_SUCCESS,
    HidD_FreePreparsedData,
    HidD_GetAttributes,
    HidD_GetPreparsedData,
    HidP_GetCaps,
};
use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, ReadFile};
use windows_sys::Win32::System::IO::{
    CancelIoEx,
    DeviceIoControl,
    GetOverlappedResult,
    GetOverlappedResultEx,
    OVERLAPPED,
};
use windows_sys::Win32::System::Threading::CreateEventW;

pub(super) struct Identity {
    pub(super) address:    Option<[u8; 6]>,
    pub(super) color_code: Option<String>,
    pub(super) firmware:   Option<String>,
}

pub(super) fn edition(code: &str) -> Option<&'static str> {
    Some(match code {
        "00" => "白色",
        "01" => "午夜黑",
        "02" => "星辰红",
        "03" => "新星粉",
        "04" => "银河紫",
        "05" => "星光蓝",
        "06" => "深灰迷彩",
        "07" => "火山红",
        "08" => "亮灰银",
        "09" => "钴晶蓝",
        "10" => "净彩凫绿",
        "11" => "净彩靛青",
        "12" => "净彩珠白",
        "13" => "泰克诺红",
        "14" => "混音绿",
        "15" => "节奏蓝",
        "30" => "PlayStation 30 周年纪念版",
        "Z1" => "《战神 诸神黄昏》限定版",
        "Z2" => "《漫威蜘蛛侠 2》限定版",
        "Z3" => "《宇宙机器人》限定版",
        "Z4" => "《堡垒之夜》限定版",
        "Z5" => "《怪物猎人 荒野》限定版",
        "Z6" => "《最后生还者》限定版",
        "Z7" => "《羊蹄山之魂》黄金限定版",
        "Z8" => "《羊蹄山之魂》黑色限定版",
        "ZA" => "《战神》20 周年纪念版",
        "ZB" => "Icon Blue 限定版",
        "ZC" => "《宇宙机器人》欢欣限定版",
        "ZD" => "《失落星船：马拉松》限定版",
        "ZE" => "《原神》限定版",
        "ZF" => "《007 初露锋芒》限定版",
        "ZH" => "《侠盗猎车手 VI》黑色限定版",
        "ZI" => "《侠盗猎车手 VI》白色限定版",
        "ZJ" => "《漫威金刚狼》战斗黄限定版",
        "ZK" => "《漫威金刚狼》艾德曼合金限定版",
        "ZM" => "《跑车浪漫旅》限定版",
        _ => return None,
    })
}

struct Hid {
    file:   File,
    event:  OwnedHandle,
    caps:   HIDP_CAPS,
    buffer: [u8; 78],
}

enum Request<'a> {
    Input(&'a AtomicBool),
    Battery,
    Pairing,
    Firmware,
    SerialQuery,
    ReadSerial,
}

impl Hid {
    fn open(path: &str) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(path)?;
        let mut attrs = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        let mut caps = HIDP_CAPS::default();
        let mut data = 0;
        let event = unsafe {
            ensure!(
                HidD_GetAttributes(file.as_raw_handle(), &mut attrs)
                    && (attrs.VendorID, attrs.ProductID) == (0x054C, 0x0CE6),
                "设备不是标准 DualSense"
            );
            ensure!(
                HidD_GetPreparsedData(file.as_raw_handle(), &mut data),
                "无法获取手柄 HID 描述符"
            );
            let status = HidP_GetCaps(data, &mut caps);
            HidD_FreePreparsedData(data);
            ensure!(
                status == HIDP_STATUS_SUCCESS
                    && (caps.UsagePage, caps.Usage) == (1, 5)
                    && matches!(caps.InputReportByteLength, 10 | 64 | 78),
                "DualSense 输入接口不匹配"
            );
            let raw = CreateEventW(null(), 1, 0, null());
            if raw.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            OwnedHandle::from_raw_handle(raw)
        };
        Ok(Self {
            file,
            event,
            caps,
            buffer: [0; 78],
        })
    }

    fn report(&mut self, request: Request<'_>) -> Result<&[u8]> {
        // hidclass.h 的 HID_OUT_CTL_CODE(100) 和 HID_IN_CTL_CODE(100)。
        const GET_FEATURE: u32 = 0x000B0192;
        const SET_FEATURE: u32 = 0x000B0191;
        let command: Option<(u32, &[u8])> = match request {
            Request::Input(_) | Request::Battery => None,
            Request::Pairing => Some((GET_FEATURE, &[0x09])),
            Request::Firmware => Some((GET_FEATURE, &[0x20])),
            Request::SerialQuery => Some((SET_FEATURE, &[0x80, 1, 0x13])),
            Request::ReadSerial => Some((GET_FEATURE, &[0x81])),
        };
        let handle = self.file.as_raw_handle();
        let mut op = OVERLAPPED {
            hEvent: self.event.as_raw_handle(),
            ..Default::default()
        };
        let mut length = 0;
        let started = unsafe {
            if let Some((ioctl, header)) = command {
                self.buffer.fill(0);
                self.buffer[..header.len()].copy_from_slice(header);
                let buffer = self.buffer.as_mut_ptr().cast();
                DeviceIoControl(handle, ioctl, buffer, 64, buffer, 64, null_mut(), &mut op)
            } else {
                ReadFile(
                    handle,
                    self.buffer.as_mut_ptr(),
                    u32::from(self.caps.InputReportByteLength),
                    null_mut(),
                    &mut op,
                )
            }
        };
        if started == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(error.into());
            }
        }
        let timeout = match request {
            Request::Input(_) => 32,
            Request::Battery => 80,
            _ => 250,
        };
        loop {
            if unsafe { GetOverlappedResultEx(handle, &op, &mut length, timeout, 0) } != 0 {
                ensure!(length as usize <= self.buffer.len(), "DualSense 报告过长");
                return Ok(&self.buffer[..length as usize]);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(WAIT_TIMEOUT as i32) {
                return Err(error.into());
            }
            if matches!(request, Request::Input(stop) if !stop.load(Ordering::Relaxed)) {
                continue;
            }
            // 取消请求不保证驱动已释放缓冲和 OVERLAPPED，必须等本次 I/O 完成。
            unsafe {
                CancelIoEx(handle, &op);
                GetOverlappedResult(handle, &op, &mut length, 1);
            }
            if matches!(request, Request::Input(_)) {
                return Ok(&[]);
            }
            bail!("读取 DualSense 设备信息超时");
        }
    }

    fn color_code(&mut self) -> Option<String> {
        self.report(Request::SerialQuery).ok()?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(500) {
            thread::sleep(Duration::from_millis(50));
            let reply = self.report(Request::ReadSerial).ok()?;
            if reply.starts_with(&[0x81, 1, 0x13, 2]) {
                return serial_color(reply);
            }
        }
        None
    }
}

fn firmware_version(report: &[u8]) -> Option<String> {
    if report.len() != 64 || report[0] != 0x20 {
        return None;
    }
    // 44..46 是手柄对外的更新版本，28..32 是不同主板的内部构建号。
    match u16::from_le_bytes([report[44], report[45]]) {
        0 | 0xFFFF => None,
        version => Some(format!("{version:04X}")),
    }
}

fn supports_serial(firmware: &[u8]) -> bool {
    firmware.len() >= 32
        && firmware[0] == 0x20
        && u16::from_le_bytes([firmware[24], firmware[25]]) >= 777
        && u32::from_le_bytes(firmware[28..32].try_into().unwrap()) >= 65655
}

fn serial_color(report: &[u8]) -> Option<String> {
    let serial = report.get(4..21)?;
    if !report.starts_with(&[0x81, 1, 0x13, 2]) || !serial.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(std::str::from_utf8(&serial[4..6]).ok()?.to_ascii_uppercase())
}

fn pairing_address(report: &[u8]) -> Option<[u8; 6]> {
    if report.len() < 20 || report[0] != 0x09 {
        return None;
    }
    let mut address: [u8; 6] = report[1..7].try_into().ok()?;
    address.reverse();
    (address != [0; 6] && address != [0xFF; 6]).then_some(address)
}

pub(super) fn identify(path: &str) -> Result<Identity> {
    // 蓝牙 Feature 查询可能切换输入模式；USB 复合设备路径和报告长度需同时匹配。
    ensure!(
        path.to_ascii_lowercase().starts_with(r"\\?\hid#vid_054c&pid_0ce6&mi_"),
        "仅通过 USB 查询 DualSense 身份"
    );
    let mut device = Hid::open(path)?;
    ensure!(
        device.caps.InputReportByteLength == 64 && device.caps.FeatureReportByteLength == 64,
        "DualSense USB 报告长度不匹配"
    );
    let address = device.report(Request::Pairing).ok().and_then(pairing_address);
    let report = device.report(Request::Firmware).unwrap_or_default();
    let firmware = firmware_version(report);
    let color_code = if supports_serial(report) {
        device.color_code()
    } else {
        None
    };
    Ok(Identity {
        address,
        color_code,
        firmware,
    })
}

fn axis(value: u8) -> f32 {
    (f32::from(value) - 128.) / if value < 128 { 128. } else { 127. }
}

fn payload(transport: Transport, report: &[u8]) -> Option<(&[u8], bool)> {
    use Transport::{Bluetooth, Unknown, Usb};

    Some(match (transport, *report.first()?, report.len()) {
        (Usb | Unknown, 0x01, 64) => (&report[1..], false),
        // Windows 可能按最长输入报告补齐简报，不能只按 78 字节判定增强模式。
        (Bluetooth | Unknown, 0x01, 10 | 78) => (&report[1..], true),
        (Bluetooth | Unknown, 0x31, 78) => {
            let mut crc = crc32fast::Hasher::new();
            crc.update(&[0xA1]);
            crc.update(&report[..74]);
            if crc.finalize().to_le_bytes() != report[74..] {
                return None;
            }
            (&report[2..], false)
        },
        _ => return None,
    })
}

fn battery_status(transport: Transport, report: &[u8]) -> Option<(u8, ChargeStatus)> {
    let (data, simple) = payload(transport, report)?;
    if simple {
        return None;
    }
    let status = data[52] >> 4;
    let step = data[52] & 0x0F;
    // 完整报告按 10% 分档。与 SDL 一致，显示所在区间的中值，充满标志优先。
    match status {
        2 => Some((100, ChargeStatus::Full)),
        0 | 1 if step <= 10 => Some((
            (step * 10 + 5).min(100),
            if status == 1 {
                ChargeStatus::Charging
            } else {
                ChargeStatus::Discharging
            },
        )),
        _ => None,
    }
}

pub(super) fn battery(path: &str, transport: Transport) -> Option<Battery> {
    let mut device = Hid::open(path).ok()?;
    let (level, status) = battery_status(transport, device.report(Request::Battery).ok()?)?;
    Some(Battery {
        level,
        status,
        updated: device_core::timestamp(),
    })
}

fn parse(transport: Transport, report: &[u8]) -> Option<Input> {
    use Button::*;

    let (data, simple) = payload(transport, report)?;
    let (keys, triggers) = if simple {
        (&data[4..7], &data[7..9])
    } else {
        (&data[7..10], &data[4..6])
    };
    let mut buttons = match keys[0] & 0x0F {
        0 => Up.bit(),
        1 => Up.bit() | Right.bit(),
        2 => Right.bit(),
        3 => Down.bit() | Right.bit(),
        4 => Down.bit(),
        5 => Down.bit() | Left.bit(),
        6 => Left.bit(),
        7 => Up.bit() | Left.bit(),
        8 => 0,
        _ => return None,
    };
    let mut supported = Up.bit() | Right.bit() | Down.bit() | Left.bit();
    for (byte, group) in [
        (keys[0] >> 4, &[West, South, East, North][..]),
        (keys[1], &[L1, R1, L2, R2, Select, Start, L3, R3][..]),
        (
            keys[2],
            if simple {
                &[Home, Touch][..]
            } else {
                &[Home, Touch, Mute][..]
            },
        ),
    ] {
        for (index, button) in group.iter().enumerate() {
            supported |= button.bit();
            if byte & (1 << index) != 0 {
                buttons |= button.bit();
            }
        }
    }
    Some(Input {
        buttons,
        supported,
        left: [axis(data[0]), -axis(data[1])],
        right: [axis(data[2]), -axis(data[3])],
        triggers: [f32::from(triggers[0]) / 255., f32::from(triggers[1]) / 255.],
    })
}

pub(super) fn monitor(path: &str, transport: Transport, stop: &AtomicBool, mut emit: impl FnMut(Input)) -> Result<()> {
    let mut device = Hid::open(path)?;
    while !stop.load(Ordering::Relaxed) {
        let report = device.report(Request::Input(stop))?;
        if stop.load(Ordering::Relaxed) {
            break;
        }
        ensure!(!report.is_empty(), "DualSense 已断开");
        if let Some(input) = parse(transport, report) {
            emit(input);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/platform/gamepad/dualsense.rs"]
mod tests;
