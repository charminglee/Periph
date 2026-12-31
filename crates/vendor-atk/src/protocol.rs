use std::ffi::CString;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use hidapi::{HidApi, HidDevice, HidError};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS,
    HIDP_STATUS_SUCCESS,
    HidD_FreePreparsedData,
    HidD_GetPreparsedData,
    HidP_GetCaps,
};
use windows_sys::Win32::Foundation::{ERROR_DEVICE_NOT_CONNECTED, ERROR_INVALID_HANDLE, ERROR_OPERATION_ABORTED};

use crate::macros::MAX_COUNT;

#[derive(Debug)]
pub struct WriteInterrupted;

impl std::fmt::Display for WriteInterrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("键盘写入后通信中断")
    }
}

pub(crate) fn after_write<T>(result: Result<T>, restart: bool) -> Result<T> {
    if !restart {
        return result;
    }
    let Err(error) = result else { return result };
    let source = match error.downcast_ref::<HidError>() {
        Some(HidError::IoError { error }) => Some(error),
        _ => error.downcast_ref::<io::Error>(),
    };
    if source.is_some_and(|e| {
        e.kind() == io::ErrorKind::TimedOut
            || matches!(
                e.raw_os_error().map(|code| code as u32),
                Some(ERROR_DEVICE_NOT_CONNECTED | ERROR_INVALID_HANDLE | ERROR_OPERATION_ABORTED)
            )
    }) {
        Err(error.context(WriteInterrupted))
    } else {
        Err(error)
    }
}

pub struct Interface {
    pub number:  i32,
    pub page:    u16,
    pub usage:   u16,
    pub release: u16,
    pub reports: Option<[u16; 3]>,
    path:        CString,
}

impl Interface {
    pub fn control(&self) -> bool {
        self.number == 1 && self.page == 0xFF60 && self.usage == 0x61 && self.reports == Some([385, 385, 0])
    }
}

fn reports(path: &str) -> Result<[u16; 3]> {
    let file = OpenOptions::new().access_mode(0).share_mode(3).open(path)?;
    let mut data = 0;
    let mut caps = HIDP_CAPS::default();
    unsafe {
        ensure!(
            HidD_GetPreparsedData(file.as_raw_handle(), &mut data),
            "无法获取 HID 描述符"
        );
        let status = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
        ensure!(status == HIDP_STATUS_SUCCESS, "无法读取 HID 能力");
    }
    Ok([
        caps.InputReportByteLength,
        caps.OutputReportByteLength,
        caps.FeatureReportByteLength,
    ])
}

pub fn inspect() -> Result<Vec<Interface>> {
    let api = HidApi::new()?;
    Ok(api
        .device_list()
        .filter(|d| d.vendor_id() == 0x373B && d.product_id() == 0x12AE)
        .map(|d| Interface {
            number:  d.interface_number(),
            page:    d.usage_page(),
            usage:   d.usage(),
            release: d.release_number(),
            reports: reports(&d.path().to_string_lossy()).ok(),
            path:    d.path().to_owned(),
        })
        .collect())
}

fn read_report(request: &[u8]) -> Result<[u8; 385]> {
    // 只接受已核对的查询帧，包括分片边界。设置、校准和重置都不能通过。
    let allowed = match request {
        [0x02, 0x96, 0x00 | 0x0B | 0x11 | 0x1D | 0x23..=0x26 | 0x46]
        | [0x02, 0x96, 0x4D, 0..=7]
        | [0x02, 0x96, 0x53, 0..=5 | 0xF0]
        | [0x08, 0x41]
        | [0x0D]
        | [0x21, 0, 0, 0, 72] => true,
        [0x02, 0x96, 0x0D, 0, 0, 0, offset @ 0..=72, 12] => offset % 12 == 0,
        [0x02, 0x96, 0x0E, 0, 0, 0, offset @ 0..=72, 4] => offset % 4 == 0,
        [cmd @ (0x0E | 0x12 | 0x1E), hi, lo, 28] => {
            let offset = u16::from_be_bytes([*hi, *lo]);
            let limit = if *cmd == 0x0E { 1810 } else { 300 };
            offset < limit && offset.is_multiple_of(28)
        },
        _ => false,
    };
    ensure!(allowed, "不支持的 ATK 查询 {request:02X?}");
    Ok(output_report(request))
}

fn check_write(frame: &[u8]) -> Result<()> {
    let allowed = match frame {
        [3, 0x96, 0x11, _, _, _, 0..=1, 0..=2]
        | [3, 0x96, 0x1D | 0x25, 0..=1]
        | [3, 0x96, 0x23 | 0x46, 0..=3]
        | [3, 0x96, 0x26, 0 | 1 | 3 | 5 | 10 | 30]
        | [3, 0x96, 0x4D, 0..=7, 1..=6, 1..=MAX_COUNT]
        | [3, 0x96, 0x53, 0..=5, 0..=1, 0..=100, 0..=100, _, _, _, 0..=5 | 0xF0]
        | [3, 0x96, 0x12] => true,
        [3, 0x96, 0x0B, a, b, c, d] => u16::from_be_bytes([*a, *b]) <= 1000 && u16::from_be_bytes([*c, *d]) <= 1000,
        [3, 0x96, cmd @ (0x0D | 0x0E), 0, 0, 0, offset, count, op, data @ ..] => {
            let (step, width) = if *cmd == 0x0D { (11, 2) } else { (4, 5) };
            let last = 74 / step * step;
            let flag = if *offset == 0 {
                1
            } else if *offset == last {
                2
            } else {
                0
            };
            *count == step
                && *op == flag
                && *offset <= last
                && offset.is_multiple_of(step)
                && data.len() == usize::from((75 - offset).min(step) * width)
        },
        [5, 0..=1, row, col, class, id] => {
            crate::keymap::action([*class, *id]).is_some()
                && crate::layout::KEYS
                    .iter()
                    .any(|key| key.row == usize::from(*row) && key.col == usize::from(*col))
        },
        [7, 0x41, mode, 0, _, _, _, _, 0..=100, 0..=1] => crate::lighting::backlight_mode(*mode).is_some(),
        [0x0F, hi, lo, len @ 1..=28, data @ ..] => {
            let offset = u16::from_be_bytes([*hi, *lo]);
            offset.is_multiple_of(28) && offset <= 1810 - u16::from(*len) && data.len() == usize::from(*len)
        },
        [0x20, 0, 0, 0, 72, data @ ..] => data.len() == 72 * 3,
        _ => false,
    };
    ensure!(allowed, "拒绝未核实的 ATK 写入帧");
    Ok(())
}

fn output_report(request: &[u8]) -> [u8; 385] {
    let mut output = [0; 385];
    output[1..=request.len()].copy_from_slice(request);
    output
}

fn matches_reply(request: &[u8], report: &[u8]) -> bool {
    match request {
        [0x02, 0x96, 0x53, zone] => report.starts_with(&request[..3]) && report.get(10) == Some(zone),
        _ => report.starts_with(request),
    }
}

pub(crate) enum Transport {
    Usb(HidDevice),
    #[cfg(test)]
    Replay(Box<Replay>),
}

#[cfg(test)]
type Replay = dyn Fn(&[u8]) -> Result<[u8; 384]>;

impl Transport {
    pub fn open() -> Result<Option<Self>> {
        let devices = inspect()?;
        if devices.is_empty() {
            return Ok(None);
        }
        let mut candidates = devices.iter().filter(|d| d.control());
        let selected = candidates.next().context("未找到匹配的 ATK 控制接口")?;
        ensure!(candidates.next().is_none(), "存在多个相同的 ATK 控制接口");
        ensure!(
            selected.release == 0x0212,
            "尚未验证 ATK 设备版本 {:04X}",
            selected.release
        );
        Ok(Some(Self::Usb(HidApi::new()?.open_path(&selected.path)?)))
    }

    pub fn query(&self, request: &[u8]) -> Result<[u8; 384]> {
        let output = read_report(request)?;
        self.exchange(request, &output)
    }

    fn set(&self, frame: &[u8]) -> Result<()> {
        // 官网只按设置命令及子命令匹配 ACK，写入的具体值由后续完整读回确认。
        let header = match frame[0] {
            3 => 3,
            7 => 2,
            _ => 1,
        };
        self.exchange(&frame[..header], &output_report(frame))?;
        let delay = match frame {
            [3, 0x96, 0x0D | 0x0E, _, _, _, _, _, 1 | 2, ..] => 200,
            [0x20, ..] => 100,
            _ => 0,
        };
        if delay > 0 && matches!(self, Self::Usb(_)) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        Ok(())
    }

    fn exchange(&self, request: &[u8], output: &[u8; 385]) -> Result<[u8; 384]> {
        let device = match self {
            Self::Usb(device) => device,
            #[cfg(test)]
            Self::Replay(handler) => {
                let response = handler(&output[1..])?;
                ensure!(matches_reply(request, &response), "离线响应不匹配");
                return Ok(response);
            },
        };
        // hidapi windows-native 同步完成时返回 0，读取时已去掉编号为 0 的报告头。
        let written = device.write(output)?;
        ensure!(matches!(written, 0 | 385), "ATK 发送不完整 {written}");
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            let timeout = deadline.saturating_duration_since(Instant::now()).as_millis() as i32;
            ensure!(
                timeout > 0,
                io::Error::new(io::ErrorKind::TimedOut, format!("未收到匹配的 ATK 响应 {request:02X?}"))
            );
            let mut report = [0; 385];
            let len = device.read_timeout(&mut report, timeout)?;
            ensure!(
                len > 0,
                io::Error::new(io::ErrorKind::TimedOut, format!("ATK 响应超时 {request:02X?}"))
            );
            ensure!(len == 384, "ATK 输入报告长度异常 {len}");
            if matches_reply(request, &report[..len]) {
                return Ok(report[..384].try_into()?);
            }
        }
    }
}

impl crate::Keyboard {
    pub(crate) fn commit(&self, slot: u8, frames: &[Vec<u8>]) -> Result<()> {
        // 预检整个批次，避免已开始擦写时才发现后续分片不合法。
        for frame in frames {
            check_write(frame)?;
        }
        // 灯色与保存、宏分片、行程和 RT 的擦写序列中间不能插入查询。
        for (index, frame) in frames.iter().enumerate() {
            let continuation = match frame.as_slice() {
                [3, 0x96, 0x0D | 0x0E, 0, 0, 0, offset, ..] => *offset != 0,
                [0x0F, hi, lo, ..] => *hi != 0 || *lo != 0,
                [3, 0x96, 0x12 | 0x4D, ..] => true,
                _ => false,
            };
            if index == 0 || !continuation {
                ensure!(self.active_slot()? == slot, "键盘活动槽已切换，停止写入");
            }
            let restart = matches!(frame.as_slice(), [3, 0x96, 0x23 | 0x46, _]);
            after_write(self.transport.set(frame), restart)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/protocol.rs"]
mod tests;
