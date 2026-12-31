use std::collections::BTreeMap;
use std::fmt::Display;

use anyhow::{Context, Result, ensure};
use device_core::keyboard::{KeyboardState, LightZone};
pub use device_core::keyboard::{Light, Lighting};

use super::Keyboard;
use crate::layout::KEYS;

const LED_COUNT: usize = 72;
pub const AMBIENT: [&str; 6] = ["BR", "BL", "R", "L", "TL", "TR"];

impl Keyboard {
    pub fn lighting(&self) -> Result<Lighting> {
        let backlight = decode_backlight(&self.transport.query(&[0x08, 0x41])?);
        let zone = |id| {
            self.transport
                .query(&[0x02, 0x96, 0x53, id])
                .map(|packet| decode_zone(&packet))
        };
        let logo = zone(0xF0)?;
        let mut ambient = BTreeMap::new();
        for (index, name) in AMBIENT.into_iter().enumerate() {
            ambient.insert(name.to_owned(), zone(index as u8)?);
        }
        let colors = self.transport.query(&[0x21, 0, 0, 0, LED_COUNT as u8])?;
        Ok(Lighting {
            backlight,
            logo,
            ambient,
            custom: decode_colors(&colors),
        })
    }
}

pub fn backlight_mode(mode: u8) -> Option<&'static str> {
    match mode {
        0 => Some("关闭"),
        1 => Some("自定义"),
        2 => Some("单色常亮"),
        3 => Some("专注"),
        4 => Some("上下彩虹（静态）"),
        5 => Some("左右彩虹（静态）"),
        6 => Some("单色呼吸"),
        7 => Some("彩带飘动"),
        8 => Some("激光"),
        9 => Some("旋转风车"),
        11 => Some("漩涡"),
        13 => Some("光谱循环"),
        14 => Some("流光"),
        19 => Some("彩色漩涡"),
        23 => Some("双重漩涡"),
        25 => Some("圣诞"),
        26 => Some("光谱呼吸"),
        28 => Some("光谱飘动"),
        30 => Some("数字雨"),
        31 => Some("单点亮"),
        36 => Some("十字架"),
        39 => Some("指尖涟漪"),
        41 => Some("指尖彩虹"),
        _ => None,
    }
}

pub fn zone_mode(mode: u8) -> Option<&'static str> {
    ["流光", "光谱循环", "单色呼吸", "单色常亮", "关闭", "跟随"]
        .get(usize::from(mode))
        .copied()
}

pub fn backlight_speed_percent(raw: u8) -> u8 {
    (u16::from(raw) * 100).div_ceil(255) as u8
}

fn decode_backlight(packet: &[u8; 384]) -> Light {
    let mode = packet[2];
    Light {
        mode,
        mode_name: backlight_mode(mode).map(str::to_owned),
        brightness_percent: packet[8],
        speed_raw: packet[4],
        speed_percent: backlight_speed_percent(packet[4]),
        colorful: packet[9] != 0,
        rgb: [packet[5], packet[6], packet[7]],
    }
}

fn decode_zone(packet: &[u8; 384]) -> Light {
    Light {
        mode: packet[3],
        mode_name: zone_mode(packet[3]).map(str::to_owned),
        brightness_percent: packet[5],
        speed_raw: packet[6],
        speed_percent: packet[6],
        colorful: packet[4] != 0,
        rgb: [packet[7], packet[8], packet[9]],
    }
}

fn decode_colors(packet: &[u8; 384]) -> BTreeMap<String, Vec<[u8; 3]>> {
    // NOTHING 68 灯阵按物理顺序排列，空格占五颗灯，跳过 MCU 矩阵中的空位。
    let (mut colors, _) = packet[5..5 + LED_COUNT * 3].as_chunks::<3>();
    let mut custom = BTreeMap::new();
    for key in &KEYS {
        let count = if key.name == "SPACE" { 5 } else { 1 };
        let (leds, rest) = colors.split_at(count);
        custom.insert(key.name.to_owned(), leds.to_vec());
        colors = rest;
    }
    custom
}

fn verify_rgb(area: impl Display, expected: [u8; 3], actual: [u8; 3]) -> Result<()> {
    // 固件 2.12 的环绕灯会把 #FF4F00 读回为 #FF4E00。仅写后校验允许每通道相差 1。
    let [dr, dg, db] = std::array::from_fn(|i| i16::from(actual[i]) - i16::from(expected[i]));
    let [r, g, b] = expected;
    let [rr, gg, bb] = actual;
    ensure!(
        [dr, dg, db].iter().all(|d| d.abs() <= 1),
        "{area} 颜色读回不一致，期望 #{r:02X}{g:02X}{b:02X}，实际 #{rr:02X}{gg:02X}{bb:02X}（R{dr:+} G{dg:+} B{db:+}）"
    );
    Ok(())
}

fn verify_light(area: impl Display, expected: &Light, actual: &Light) -> Result<()> {
    for (field, want, got) in [
        ("模式", expected.mode, actual.mode),
        ("亮度百分比", expected.brightness_percent, actual.brightness_percent),
        ("速度原值", expected.speed_raw, actual.speed_raw),
        ("速度百分比", expected.speed_percent, actual.speed_percent),
        ("全彩开关", u8::from(expected.colorful), u8::from(actual.colorful)),
    ] {
        ensure!(
            want == got,
            "{area} {field}读回不一致，期望 {want}，实际 {got}（差 {:+}）",
            i16::from(got) - i16::from(want)
        );
    }
    ensure!(
        expected.mode_name == actual.mode_name,
        "{area} 模式名称读回不一致，期望 {}，实际 {}",
        expected.mode_name.as_deref().unwrap_or("未知"),
        actual.mode_name.as_deref().unwrap_or("未知")
    );
    verify_rgb(area, expected.rgb, actual.rgb)
}

fn verify_lighting(expected: &Lighting, actual: &Lighting) -> Result<()> {
    verify_light("背光灯", &expected.backlight, &actual.backlight)?;
    verify_light("LOGO 灯", &expected.logo, &actual.logo)?;
    ensure!(
        expected.ambient.keys().eq(actual.ambient.keys()),
        "环绕灯分区读回不一致"
    );
    for (name, light) in &expected.ambient {
        verify_light(format_args!("环绕灯 {name}"), light, &actual.ambient[name])?;
    }
    ensure!(
        expected.custom.keys().eq(actual.custom.keys()),
        "逐键灯色按键列表读回不一致"
    );
    for (key, colors) in &expected.custom {
        let leds = &actual.custom[key];
        ensure!(
            colors.len() == leds.len(),
            "{key} 灯珠数量读回不一致，期望 {}，实际 {}（差 {:+}）",
            colors.len(),
            leds.len(),
            leds.len() as isize - colors.len() as isize
        );
        for (i, (&want, &got)) in colors.iter().zip(leds).enumerate() {
            verify_rgb(format_args!("{key} 第 {} 颗灯", i + 1), want, got)?;
        }
    }
    Ok(())
}

impl Keyboard {
    pub(crate) fn set_light(&self, current: &KeyboardState, zone: LightZone, light: &Light) -> Result<()> {
        ensure!(
            light.speed_percent <= 100 && light.brightness_percent <= 100,
            "灯效速度和亮度应为 0～100%"
        );
        let mut expected = self.lighting()?;
        ensure!(expected == current.lighting, "灯光配置已变更，请刷新后重试");
        let mut frames = Vec::new();
        let mut update = |target: &mut Light, id: Option<u8>| -> Result<()> {
            let mode = light.mode;
            let brightness = light.brightness_percent;
            let colorful = u8::from(light.colorful);
            let [r, g, b] = light.rgb;
            let mut desired = light.clone();
            let frame = if let Some(id) = id {
                desired.mode_name = Some(zone_mode(mode).context("不支持的灯区模式")?.to_owned());
                desired.speed_raw = light.speed_percent;
                vec![
                    3,
                    0x96,
                    0x53,
                    mode,
                    colorful,
                    brightness,
                    desired.speed_raw,
                    r,
                    g,
                    b,
                    id,
                ]
            } else {
                desired.mode_name = Some(backlight_mode(mode).context("不支持的背光模式")?.to_owned());
                // 桌面端按原始档位调速，CLI 只改百分比时才需要换算。
                if backlight_speed_percent(light.speed_raw) != light.speed_percent {
                    desired.speed_raw = (u16::from(light.speed_percent) * 255 / 100) as u8;
                }
                vec![7, 0x41, mode, 0, desired.speed_raw, r, g, b, brightness, colorful]
            };
            if *target != desired {
                *target = desired;
                frames.push(frame);
            }
            Ok(())
        };
        match zone {
            LightZone::Backlight => update(&mut expected.backlight, None)?,
            LightZone::Logo => update(&mut expected.logo, Some(0xF0))?,
            LightZone::Ambient(id) => {
                let key = AMBIENT.get(usize::from(id)).context("无效的环绕灯区")?;
                update(expected.ambient.get_mut(*key).context("缺少环绕灯区")?, Some(id))?;
            },
            LightZone::AllAmbient => {
                for (id, key) in AMBIENT.iter().enumerate() {
                    update(expected.ambient.get_mut(*key).context("缺少环绕灯区")?, Some(id as u8))?;
                }
            },
        }
        self.commit(current.active_slot, &frames)?;
        verify_lighting(&expected, &self.lighting()?)
    }

    pub(crate) fn set_colors(&self, current: &KeyboardState, colors: &BTreeMap<String, [u8; 3]>) -> Result<()> {
        ensure!(!colors.is_empty(), "请至少选择一个键");
        let mut expected = self.lighting()?;
        ensure!(expected == current.lighting, "灯光配置已变更，请刷新后重试");
        for (key, color) in colors {
            expected
                .custom
                .get_mut(key)
                .with_context(|| format!("无效按键 {key}"))?
                .fill(*color);
        }
        if expected != current.lighting {
            let mut data = vec![0x20, 0, 0, 0, LED_COUNT as u8];
            for key in &KEYS {
                data.extend_from_slice(expected.custom[key.name].as_flattened());
            }
            self.commit(current.active_slot, &[data, vec![3, 0x96, 0x12]])?;
            verify_lighting(&expected, &self.lighting()?)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/lighting.rs"]
mod tests;
