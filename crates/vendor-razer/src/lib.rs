mod buttons;
mod macros;
mod protocol;
mod slots;
use anyhow::{Context, Result, bail, ensure};
use device_core::{
    Dpi, Readings, Setting, Stages,
    lighting::{Effect, Lighting},
    timestamp,
};
use protocol::Transport;
pub use protocol::{Interface, inspect};

pub const MODEL: &str = "Basilisk V3 Pro 35K";
pub struct Mouse(Transport, std::cell::Cell<u8>);

pub fn matches_input(path: &str) -> bool {
    path.to_ascii_uppercase().contains("VID_1532&PID_00D7&")
}

fn percent(value: u8) -> u8 {
    ((value as u16 * 100 + 127) / 255) as u8
}

fn byte(percent: u8) -> u8 {
    ((percent as u16 * 255 + 50) / 100) as u8
}

fn xy(data: &[u8]) -> Result<Dpi> {
    let dpi = Dpi {
        x: u16::from_be_bytes([data[0], data[1]]),
        y: u16::from_be_bytes([data[2], data[3]]),
    };
    dpi.validate()?;
    Ok(dpi)
}

fn parse_stages(data: &[u8]) -> Result<Stages> {
    ensure!(
        data.len() == 38 && (1..=5).contains(&data[2]) && (1..=data[2]).contains(&data[1]),
        "档位表无效"
    );
    let mut values = Vec::new();
    for (index, slot) in data[3..]
        .as_chunks::<7>()
        .0
        .iter()
        .take(data[2] as usize)
        .enumerate()
    {
        ensure!(slot[0] as usize == index + 1, "档位序号异常");
        values.push(xy(&slot[1..])?);
    }
    Ok(Stages {
        active: data[1] as usize - 1,
        values,
    })
}

fn encode_stages(stages: &Stages) -> Result<[u8; 38]> {
    stages.validate()?;
    let mut data = [0; 38];
    data[..3].copy_from_slice(&[1, stages.active as u8 + 1, stages.values.len() as u8]);
    for (i, dpi) in stages.values.iter().enumerate() {
        let start = 3 + i * 7;
        data[start] = i as u8 + 1;
        data[start + 1..start + 3].copy_from_slice(&dpi.x.to_be_bytes());
        data[start + 3..start + 5].copy_from_slice(&dpi.y.to_be_bytes());
    }
    Ok(data)
}

impl Mouse {
    pub fn connect() -> Result<Option<Self>> {
        Ok(Transport::open()?.map(|t| Self(t, std::cell::Cell::new(1))))
    }

    pub fn battery(&self) -> Result<u8> {
        Ok(percent(self.0.read(7, 0x80, &[0; 2])?[1]))
    }
    pub fn charging(&self) -> Result<bool> {
        Ok(self.0.read(7, 0x84, &[0; 2])?[1] != 0)
    }
    pub fn dpi(&self) -> Result<Dpi> {
        self.dpi_at(0)
    }
    fn dpi_at(&self, slot: u8) -> Result<Dpi> {
        let data = self.0.read(4, 0x85, &[slot, 0, 0, 0, 0, 0, 0])?;
        ensure!(data[0] == slot, "DPI 槽位不匹配");
        xy(&data[1..])
    }
    pub fn stages(&self) -> Result<Stages> {
        self.stages_at(self.1.get())
    }
    fn stages_at(&self, slot: u8) -> Result<Stages> {
        let mut data = [0; 38];
        data[0] = slot;
        let data = self.0.read(4, 0x86, &data)?;
        ensure!(data[0] == slot, "DPI 档位槽不匹配");
        parse_stages(&data)
    }
    pub fn polling(&self) -> Result<u16> {
        match self.0.read(0, 0x85, &[0])?[0] {
            1 => Ok(1000),
            2 => Ok(500),
            8 => Ok(125),
            v => bail!("未知轮询率 {v}"),
        }
    }
    fn scroll(&self, id: u8) -> Result<bool> {
        match self.0.read(2, id, &[1, 0])?[1] {
            0 => Ok(false),
            1 => Ok(true),
            v => bail!("未知滚轮状态 {v}"),
        }
    }
    fn level(&self, id: u8) -> Result<u8> {
        let v = self.0.read(2, id, &[1, 0])?[1];
        ensure!(v < 5, "无效滚轮等级");
        Ok(v + 1)
    }
    fn dimming(&self) -> Result<device_core::Dimming> {
        use device_core::Dimming::*;
        let r = self.0.read(7, 0x93, &[1, 0, 0])?;
        match (r[1], r[2]) {
            (0, _) => Ok(Off),
            (1, 0) => Ok(Half),
            (1, 1) => Ok(Quarter),
            (1, 2) => Ok(Dark),
            _ => bail!("未知调光状态"),
        }
    }
    fn light_level(&self, slot: u8, region: u8) -> Result<u8> {
        let r = self.0.read(15, 0x84, &[slot, region, 0])?;
        ensure!(r[0] == slot && r[1] == region, "灯区应答不匹配");
        Ok(r[2])
    }
    pub fn brightness(&self) -> Result<u8> {
        Ok(percent(self.light_level(self.1.get(), 1)?))
    }
    fn sleep_minutes(&self) -> Result<u16> {
        let r = self.0.read(7, 0x83, &[0, 0])?;
        Ok(u16::from_be_bytes([r[0], r[1]]) / 60)
    }
    fn low_power(&self) -> Result<u8> {
        Ok(percent(self.0.read(7, 0x81, &[0])?[0]))
    }

    pub fn refresh(&self) -> Result<Readings> {
        let battery = self.battery()?;
        Ok(Readings {
            battery: Some(battery),
            charging: self.charging().ok(),
            updated: Some(timestamp()),
            dpi: self.dpi().ok(),
            stages: self.stages().ok(),
            polling: self.polling().ok(),
            free_spin: self.scroll(0x94).ok(),
            smart: self.scroll(0x97).ok(),
            acceleration: self.scroll(0x96).ok(),
            brightness: self.brightness().ok(),
            sleep_minutes: self.sleep_minutes().ok(),
            low_power: self.low_power().ok(),
            smart_level: self.level(0xa3).ok(),
            acceleration_level: self.level(0xa2).ok(),
            dimming: self.dimming().ok(),
        })
    }

    pub fn motion(&self, values: &mut Readings) {
        values.dpi = self.dpi().ok();
        values.stages = self.stages().ok();
        values.free_spin = self.scroll(0x94).ok();
        values.smart = self.scroll(0x97).ok();
    }

    pub fn effects(&self, profile: u8) -> Result<[[u8; 12]; 2]> {
        let mut saved = [[0; 12]; 2];
        for (slot, region) in saved.iter_mut().zip([1, 10]) {
            let mut data = [0; 12];
            data[0] = profile;
            data[1] = region;
            slot.copy_from_slice(&self.0.read(15, 0x82, &data)?);
            ensure!(slot[1] == region, "灯光区域不匹配");
            slot[0] = 0;
        }
        Ok(saved)
    }

    pub fn read_lighting(&self) -> Result<Lighting> {
        let data = self.effects(0)?;
        let mut lights = Lighting::default();
        for (i, z) in lights.zones.iter_mut().enumerate() {
            let d = data[usize::from(i != 0)];
            match d[2] {
                1 => {
                    z.color = u32::from_be_bytes([0, d[6], d[7], d[8]]);
                }
                3 => z.effect = Effect::Spectrum,
                _ => bail!("无法读回当前预设"),
            }
        }
        Ok(lights)
    }

    pub fn set_effects(&self, effects: &[[u8; 12]; 2]) -> Result<()> {
        for (index, args) in effects.iter().enumerate() {
            let sent = self.0.write(15, 2, args);
            if sent.is_err() && self.effects(0)?[index] != *args {
                sent?;
            }
        }
        ensure!(self.effects(0)? == *effects, "灯效与设备读回不一致");
        Ok(())
    }

    pub fn set_lighting(&self, lights: &Lighting) -> Result<()> {
        lights.validate()?;
        ensure!(lights.native(), "该预设需要后台驱动");
        let zone = lights.zones[0];
        let effects = [1, 10].map(|id| {
            let mut data = [0; 12];
            data[1] = id;
            if zone.effect == Effect::Spectrum {
                data[2] = 3
            } else {
                data[2] = 1;
                data[5] = 1;
                data[6..9].copy_from_slice(&zone.color.to_be_bytes()[1..]);
            }
            data
        });
        let old = self.effects(0)?;
        if let Err(e) = self.set_effects(&effects) {
            let _ = self.set_effects(&old);
            return Err(e);
        }
        Ok(())
    }

    pub fn start_frames(&self) -> Result<()> {
        let mut args = [0; 12];
        args[2] = 8;
        let sent = self.0.write(15, 2, &args);
        if self.effects(0)?.iter().any(|d| d[2] != 8) {
            sent?;
            bail!("未进入分区灯光模式")
        }
        Ok(())
    }

    pub fn frame(&self, pixels: &[[u8; 3]; 12]) -> Result<()> {
        let mut data = [0; 44];
        data[4] = 12;
        // 幻影版从滚轮开始连续排列 12 个灯区，最后一个槽留空。
        data[5..41].copy_from_slice(pixels.as_flattened());
        self.0.write(15, 3, &data)
    }

    pub fn apply(&self, setting: &Setting) -> Result<()> {
        self.apply_at(setting, None)
    }

    pub fn slot_settings(&self, slot: u8) -> Result<Vec<Setting>> {
        Ok(vec![
            Setting::Stages(self.stages_at(slot)?),
            Setting::Dpi(self.dpi_at(slot)?),
            Setting::Brightness(percent(self.light_level(slot, 1)?)),
        ])
    }

    pub fn apply_at(&self, setting: &Setting, board: Option<u8>) -> Result<()> {
        use Setting::*;
        let slot = board.unwrap_or_else(|| self.1.get());
        ensure!(
            slot != 0 && (board.is_none() || matches!(setting, Stages(_) | Dpi(_) | Brightness(_))),
            "该设置无法保存到板载槽"
        );
        setting.validate()?;
        let result = match setting {
            Dpi(d) => {
                let [a, b] = d.x.to_be_bytes();
                let [c, e] = d.y.to_be_bytes();
                self.0.write(4, 5, &[board.unwrap_or(0), a, b, c, e, 0, 0])
            }
            Stages(s) => {
                let mut data = encode_stages(s)?;
                data[0] = slot;
                self.0.write(4, 6, &data)
            }
            Polling(rate) => self.0.write(
                0,
                5,
                &[match rate {
                    1000 => 1,
                    500 => 2,
                    125 => 8,
                    _ => bail!("轮询率必须为 125、500 或 1000 Hz"),
                }],
            ),
            FreeSpin(on) => self.0.write(2, 0x14, &[1, *on as u8]),
            Smart(on) => self.0.write(2, 0x17, &[1, *on as u8]),
            Acceleration(on) => self.0.write(2, 0x16, &[1, *on as u8]),
            SmartLevel(v) | AccelerationLevel(v) => self.0.write(
                2,
                if matches!(setting, SmartLevel(_)) {
                    0x23
                } else {
                    0x22
                },
                &[1, *v - 1],
            ),
            Dimming(v) => {
                use device_core::Dimming::*;
                let mode = match v {
                    Half => 0,
                    Quarter | Off => 1,
                    Dark => 2,
                };
                self.0.write(7, 0x13, &[1, (*v != Off) as u8, mode])
            }
            Sleep(m) => self.0.write(7, 3, &(m * 60).to_be_bytes()),
            LowPower(v) => self.0.write(7, 1, &[byte(*v)]),
            Brightness(value) => {
                let before = [self.light_level(slot, 1)?, self.light_level(slot, 10)?];
                for (i, id) in [1, 10].into_iter().enumerate() {
                    let target = byte(*value);
                    if before[i] == target {
                        continue;
                    }
                    let sent = self.0.write(15, 4, &[slot, id, target]);
                    if self.light_level(slot, id).ok() != Some(target) {
                        for j in 0..=i {
                            let _ = self.0.write(15, 4, &[slot, [1, 10][j], before[j]]);
                        }
                        sent?;
                        bail!("亮度读回不一致，已尝试恢复")
                    }
                }
                return Ok(());
            }
        };
        let actual = match setting {
            Dpi(_) => Dpi(self.dpi_at(board.unwrap_or(0))?),
            Stages(_) => Stages(self.stages_at(slot)?),
            Polling(_) => Polling(self.polling()?),
            FreeSpin(_) => FreeSpin(self.scroll(0x94)?),
            Smart(_) => Smart(self.scroll(0x97)?),
            Acceleration(_) => Acceleration(self.scroll(0x96)?),
            SmartLevel(_) => SmartLevel(self.level(0xa3)?),
            AccelerationLevel(_) => AccelerationLevel(self.level(0xa2)?),
            Dimming(_) => Dimming(self.dimming()?),
            Sleep(_) => Sleep(self.sleep_minutes()?),
            LowPower(_) => LowPower(self.low_power()?),
            _ => unreachable!(),
        };
        if &actual != setting {
            result.context("写入未确认")?;
            bail!("实际读回为 {actual:?}，与目标不符")
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stages_round_trip() {
        let mut bytes = [0; 38];
        bytes[..15].copy_from_slice(&[1, 1, 2, 1, 2, 38, 2, 38, 0, 0, 2, 3, 232, 3, 232]);
        let mut s = parse_stages(&bytes).unwrap();
        assert_eq!(s.values[0].x, 550);
        assert_eq!(s.values[1].y, 1000);
        assert_eq!(encode_stages(&s).unwrap(), bytes);
        s.active = 2;
        assert!(encode_stages(&s).is_err());
        bytes[2] = 6;
        assert!(parse_stages(&bytes).is_err());
    }
    #[test]
    fn percentages() {
        for p in 0..=100 {
            assert_eq!(percent(byte(p)), p)
        }
    }

    #[test]
    fn validates_every_stage_number_and_value() {
        for count in 1..=5 {
            let original = Stages {
                active: count - 1,
                values: vec![Dpi { x: 100, y: 35000 }; count],
            };
            let mut data = encode_stages(&original).unwrap();
            assert_eq!(parse_stages(&data).unwrap(), original);
            data[3 + 7 * (count - 1)] = 0;
            assert!(parse_stages(&data).is_err());
            assert!(parse_stages(&data[..37]).is_err());
        }
    }

    #[test]
    fn raw_input_is_restricted_to_the_receiver() {
        assert!(matches_input(r"\\?\HID#vid_1532&pid_00d7&mi_00#mouse"));
        assert!(!matches_input(r"\\?\HID#VID_1532&PID_00CD&MI_00#mouse"));
        assert!(!matches_input("VID_1532&PID_00D70&MI_00"));
    }
}
