use anyhow::{Context, Result, bail, ensure};
use hidapi::{HidApi, HidDevice};
use std::{
    ffi::CString,
    fs::OpenOptions,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;

pub struct Interface {
    pub number: i32,
    pub page: u16,
    pub usage: u16,
    pub feature: Option<u16>,
    path: CString,
}

impl Interface {
    pub fn control(&self) -> bool {
        self.number == 0 && self.page == 1 && self.usage == 2 && self.feature == Some(91)
    }
}

fn feature_length(path: &str) -> Result<u16> {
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
    Ok(caps.FeatureReportByteLength)
}

pub fn inspect() -> Result<Vec<Interface>> {
    let api = HidApi::new()?;
    Ok(api
        .device_list()
        .filter(|d| d.vendor_id() == 0x1532 && d.product_id() == 0x00d7)
        .map(|d| Interface {
            number: d.interface_number(),
            page: d.usage_page(),
            usage: d.usage(),
            feature: feature_length(&d.path().to_string_lossy()).ok(),
            path: d.path().to_owned(),
        })
        .collect())
}

pub struct Transport {
    control: HidDevice,
    keys: Option<HidDevice>,
}

type Report = [u8; 91];

fn checksum(buf: &Report) -> u8 {
    buf[3..89].iter().fold(0, |a, b| a ^ b)
}

fn report(class: u8, id: u8, args: &[u8]) -> Report {
    let mut buf = [0; 91];
    buf[2] = 0x1f;
    buf[6] = args.len() as u8;
    buf[7] = class;
    buf[8] = id;
    buf[9..9 + args.len()].copy_from_slice(args);
    buf[89] = checksum(&buf);
    buf
}

fn decode<'a>(request: &Report, response: &'a Report) -> Result<Option<&'a [u8]>> {
    ensure!(
        response[0] == 0 && response[2] == request[2] && response[7..9] == request[7..9],
        "收到其他事务的响应"
    );
    ensure!(checksum(response) == response[89], "校验值错误");
    let len = response[6] as usize;
    ensure!(response[3..6] == [0; 3] && len <= 80, "响应头或长度异常");
    match response[1] {
        0 | 1 => Ok(None),
        2 => {
            ensure!(response[6] == request[6], "参数长度不符");
            Ok(Some(&response[9..9 + len]))
        }
        3 => bail!("设备拒绝操作"),
        4 => bail!("接收器等待鼠标超时"),
        5 => bail!("设备不支持"),
        code => bail!("未知响应 {code:02X}"),
    }
}

impl Transport {
    pub fn open() -> Result<Option<Self>> {
        let devices = inspect()?;
        if devices.is_empty() {
            return Ok(None);
        }
        let mut candidates = devices.iter().filter(|d| d.control());
        let selected = candidates.next().context("接收器已插入，未找到控制接口")?;
        ensure!(candidates.next().is_none(), "存在多个相同的控制接口");
        let api = HidApi::new()?;
        let control = api.open_path(&selected.path)?;
        // 接收器 MI_01 有多个相同用途的集合，只有报告 4 是雷蛇功能键。
        let keys = devices
            .iter()
            .filter(|d| d.number == 1 && d.page == 1 && d.usage == 0)
            .find_map(|d| {
                let device = api.open_path(&d.path).ok()?;
                let mut desc = [0; 128];
                let n = device.get_report_descriptor(&mut desc).ok()?;
                desc[..n]
                    .windows(2)
                    .any(|pair| pair == [0x85, 4])
                    .then_some(device)
            });
        Ok(Some(Self { control, keys }))
    }

    pub fn has_keys(&self) -> bool {
        self.keys.is_some()
    }

    pub fn read_keys(&self) -> Result<Option<[u8; 16]>> {
        let keys = self.keys.as_ref().context("未找到接收器的功能键接口")?;
        let mut report = [0; 16];
        let n = keys.read_timeout(&mut report, 0)?;
        if n == 0 {
            return Ok(None);
        }
        ensure!(n == report.len() && report[0] == 4, "功能键报告无效");
        Ok(Some(report))
    }

    fn exchange(&self, req: &Report) -> Result<Vec<u8>> {
        self.control.send_feature_report(req)?;
        let deadline = Instant::now() + Duration::from_millis(200);
        thread::sleep(Duration::from_millis(16));
        loop {
            let mut resp = [0; 91];
            let n = self.control.get_feature_report(&mut resp)?;
            ensure!(n == resp.len(), "报告长度异常 {n}");
            if resp[2] == req[2]
                && resp[7..9] == req[7..9]
                && let Some(bytes) = decode(req, &resp)?
            {
                return Ok(bytes.to_vec());
            }
            ensure!(Instant::now() < deadline, "正在等待设备，响应超时");
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn read(&self, class: u8, id: u8, args: &[u8]) -> Result<Vec<u8>> {
        let req = report(class, id, args);
        let mut result = self.exchange(&req);
        for _ in 0..4 {
            if result.is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(12));
            result = self.exchange(&req);
        }
        result.with_context(|| format!("读取 {class:02X}/{id:02X}"))
    }

    pub fn write(&self, class: u8, id: u8, args: &[u8]) -> Result<()> {
        self.exchange(&report(class, id, args))
            .with_context(|| format!("写入 {class:02X}/{id:02X}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_response() {
        let req = report(7, 128, &[0, 0]);
        assert_eq!(req[89], 0x85);
        let mut rsp = [0; 91];
        rsp[..11].copy_from_slice(&[0, 2, 31, 0, 0, 0, 2, 7, 128, 0, 255]);
        rsp[89] = 0x7a;
        assert_eq!(decode(&req, &rsp).unwrap(), Some([0, 255].as_slice()));
        for i in [0, 2, 7, 8, 10, 89] {
            let mut bad = rsp;
            bad[i] ^= 1;
            assert!(decode(&req, &bad).is_err())
        }
        for (status, retry) in [(0, true), (1, true), (3, false), (4, false), (5, false)] {
            rsp[1] = status;
            assert_eq!(decode(&req, &rsp).is_ok(), retry);
        }
        rsp[1] = 2;
        rsp[6] = 81;
        rsp[89] = checksum(&rsp);
        assert!(decode(&req, &rsp).is_err());
    }

    #[test]
    fn rejects_short_payload_and_nonfinal_packets() {
        let request = report(4, 0x85, &[0; 7]);
        let mut reply = request;
        reply[1] = 2;
        for (index, value) in [(6, 6), (3, 1), (4, 1), (5, 1)] {
            let mut broken = reply;
            broken[index] = value;
            broken[89] = checksum(&broken);
            assert!(decode(&request, &broken).is_err());
        }
        assert_eq!(decode(&request, &reply).unwrap().unwrap().len(), 7);
    }

    #[test]
    fn only_the_control_collection_is_eligible() {
        let mut interface = Interface {
            number: 0,
            page: 1,
            usage: 2,
            feature: Some(91),
            path: CString::default(),
        };
        assert!(interface.control());
        interface.feature = Some(51);
        assert!(!interface.control());
        interface.feature = Some(91);
        interface.number = 3;
        assert!(!interface.control());
        interface.number = 0;
        interface.usage = 6;
        assert!(!interface.control());
    }
}
