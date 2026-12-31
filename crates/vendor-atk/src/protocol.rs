use std::ffi::CString;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use hidapi::{HidApi, HidDevice};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS,
    HIDP_STATUS_SUCCESS,
    HidD_FreePreparsedData,
    HidD_GetPreparsedData,
    HidP_GetCaps,
};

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
        [cmd @ (0x0E | 0x12), hi, lo, 28] => {
            let offset = u16::from_be_bytes([*hi, *lo]);
            let limit = if *cmd == 0x0E { 1810 } else { 300 };
            offset < limit && offset.is_multiple_of(28)
        },
        _ => false,
    };
    ensure!(allowed, "不支持的 ATK 查询 {request:02X?}");
    let mut output = [0; 385];
    output[1..=request.len()].copy_from_slice(request);
    Ok(output)
}

fn matches_reply(request: &[u8], report: &[u8]) -> bool {
    match request {
        [0x02, 0x96, 0x53, zone] => report.starts_with(&request[..3]) && report.get(10) == Some(zone),
        _ => report.starts_with(request),
    }
}

pub(crate) struct Transport(HidDevice);

impl Transport {
    pub fn open() -> Result<Self> {
        let devices = inspect()?;
        ensure!(!devices.is_empty(), "未检测到 VELOTA NOTHING 68");
        let mut candidates = devices.iter().filter(|d| d.control());
        let selected = candidates.next().context("未找到匹配的 ATK 控制接口")?;
        ensure!(candidates.next().is_none(), "存在多个相同的 ATK 控制接口");
        ensure!(
            selected.release == 0x0212,
            "尚未验证 ATK 设备版本 {:04X}",
            selected.release
        );
        Ok(Self(HidApi::new()?.open_path(&selected.path)?))
    }

    pub fn query(&self, request: &[u8]) -> Result<[u8; 384]> {
        let output = read_report(request)?;
        // hidapi windows-native 同步完成时返回 0，读取时已去掉编号为 0 的报告头。
        let written = self.0.write(&output)?;
        ensure!(matches!(written, 0 | 385), "ATK 查询发送不完整 {written}");
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            let timeout = deadline.saturating_duration_since(Instant::now()).as_millis() as i32;
            ensure!(timeout > 0, "未收到匹配的 ATK 响应 {request:02X?}");
            let mut report = [0; 385];
            let len = self.0.read_timeout(&mut report, timeout)?;
            ensure!(len > 0, "ATK 查询超时 {request:02X?}");
            ensure!(len == 384, "ATK 输入报告长度异常 {len}");
            if matches_reply(request, &report[..len]) {
                return Ok(report[..384].try_into()?);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/protocol.rs"]
mod tests;
