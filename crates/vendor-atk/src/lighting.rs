use std::collections::BTreeMap;

use anyhow::Result;
use serde::Serialize;

use super::Keyboard;
use crate::layout::KEYS;

const LED_COUNT: usize = 72;
const AMBIENT: [&str; 6] = ["BR", "BL", "R", "L", "TL", "TR"];

#[derive(Debug, Serialize)]
pub struct Lighting {
    pub backlight: Light,
    pub logo:      Light,
    pub ambient:   BTreeMap<&'static str, Light>,
    pub custom:    BTreeMap<&'static str, Vec<[u8; 3]>>,
}

#[derive(Debug, Serialize)]
pub struct Light {
    pub mode: u8,
    pub mode_name: Option<&'static str>,
    pub brightness_percent: u8,
    pub speed_raw: u8,
    pub speed_percent: u8,
    pub colorful: bool,
    pub rgb: [u8; 3],
}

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
            ambient.insert(name, zone(index as u8)?);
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

fn decode_backlight(packet: &[u8; 384]) -> Light {
    let mode = packet[2];
    let mode_name = match mode {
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
    };
    Light {
        mode,
        mode_name,
        brightness_percent: packet[8],
        speed_raw: packet[4],
        speed_percent: (u16::from(packet[4]) * 100).div_ceil(255) as u8,
        colorful: packet[9] != 0,
        rgb: [packet[5], packet[6], packet[7]],
    }
}

fn decode_zone(packet: &[u8; 384]) -> Light {
    let modes = ["流光", "光谱循环", "单色呼吸", "单色常亮", "关闭", "跟随"];
    Light {
        mode: packet[3],
        mode_name: modes.get(usize::from(packet[3])).copied(),
        brightness_percent: packet[5],
        speed_raw: packet[6],
        speed_percent: packet[6],
        colorful: packet[4] != 0,
        rgb: [packet[7], packet[8], packet[9]],
    }
}

fn decode_colors(packet: &[u8; 384]) -> BTreeMap<&'static str, Vec<[u8; 3]>> {
    // NOTHING 68 灯阵按物理顺序排列，空格占五颗灯，跳过 MCU 矩阵中的空位。
    let (mut colors, _) = packet[5..5 + LED_COUNT * 3].as_chunks::<3>();
    let mut custom = BTreeMap::new();
    for key in &KEYS {
        let count = if key.name == "SPACE" { 5 } else { 1 };
        let (leds, rest) = colors.split_at(count);
        custom.insert(key.name, leds.to_vec());
        colors = rest;
    }
    custom
}

#[cfg(test)]
#[path = "tests/lighting.rs"]
mod tests;
