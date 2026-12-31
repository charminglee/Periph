use std::collections::BTreeMap;

use anyhow::Result;
use device_core::macros::key_name;
use serde::Serialize;

use super::Keyboard;
use crate::layout::{COLS, KEYS, ROWS};

#[derive(Clone, Copy, Debug)]
pub enum Layer {
    Base = 0,
    Fn   = 1,
}

#[derive(Debug, Serialize)]
pub struct Binding {
    pub raw:    [u8; 2],
    pub action: Option<&'static str>,
}

fn action(raw: [u8; 2]) -> Option<&'static str> {
    Some(match raw {
        [0, 0] => "Disabled",
        [0, 1] => "Transparent",
        [0, 168] => "Mute",
        [0, 169] => "VolumeUp",
        [0, 170] => "VolumeDown",
        [0, 171] => "NextTrack",
        [0, 172] => "PreviousTrack",
        [0, 173] => "Stop",
        [0, 174] => "PlayPause",
        [0, 175] => "MediaPlayer",
        [0, 177] => "Mail",
        [0, 178] => "Calculator",
        [0, 179] => "MyComputer",
        [0, 180] => "Search",
        [0, 181] => "BrowserHome",
        [0, 182] => "BrowserBack",
        [0, 183] => "BrowserForward",
        [0, 184] => "BrowserStop",
        [0, 185] => "BrowserRefresh",
        [0, 186] => "BrowserBookmarks",
        [0, 189] => "ScreenBrightnessUp",
        [0, 190] => "ScreenBrightnessDown",
        [0, 205] => "MouseUp",
        [0, 206] => "MouseDown",
        [0, 207] => "MouseLeft",
        [0, 208] => "MouseRight",
        [0, 209] => "LeftClick",
        [0, 210] => "RightClick",
        [0, 211] => "MiddleClick",
        [0, 212] => "MouseBack",
        [0, 213] => "MouseForward",
        [0, 217] => "WheelUp",
        [0, 218] => "WheelDown",
        [0, 219] => "WheelLeft",
        [0, 220] => "WheelRight",
        [0, code] => return key_name(code),
        [0x52, 33] => "Fn",
        [0x77, slot @ 0..=7] => ["M1", "M2", "M3", "M4", "M5", "M6", "M7", "M8"][slot as usize],
        [0x78, 32] => "ToggleRGB",
        [0x78, 33] => "NextEffect",
        [0x78, 34] => "PreviousEffect",
        [0x78, 35] => "HueUp",
        [0x78, 36] => "HueDown",
        [0x78, 39] => "BrightnessUp",
        [0x78, 40] => "BrightnessDown",
        [0x78, 41] => "SpeedUp",
        [0x78, 42] => "SpeedDown",
        [0x7E, 3] => "WinLock",
        [0x7E, 4] => "Toggle6KRO",
        [0x7E, 64] => "FactoryReset",
        [0x7E, 67] => "WakeDriver",
        [0x7E, slot @ 68..=71] => ["Profile1", "Profile2", "Profile3", "Profile4"][slot as usize - 68],
        [0x7E, 72] => "LightGroupOff",
        _ => return None,
    })
}

fn read_layer(
    layer: Layer,
    mut query: impl FnMut(&[u8]) -> Result<[u8; 384]>,
) -> Result<BTreeMap<&'static str, Binding>> {
    const LAYER_BYTES: usize = ROWS * COLS * 2;
    const CHUNK: usize = 28;

    // 150 字节的基础层与 Fn 层共用偏移 140 的分片，读取 Fn 时跳过前 10 字节。
    let start = layer as usize * LAYER_BYTES;
    let skip = start % CHUNK;
    let mut data = Vec::new();
    for offset in (start - skip..start + LAYER_BYTES).step_by(CHUNK) {
        let [hi, lo] = (offset as u16).to_be_bytes();
        let report = query(&[0x12, hi, lo, CHUNK as u8])?;
        data.extend_from_slice(&report[4..4 + CHUNK]);
    }
    let mut bindings = BTreeMap::new();
    for key in &KEYS {
        let offset = skip + (key.row * COLS + key.col) * 2;
        let raw = [data[offset], data[offset + 1]];
        bindings.insert(
            key.name,
            Binding {
                raw,
                action: action(raw),
            },
        );
    }
    Ok(bindings)
}

impl Keyboard {
    pub fn keymap(&self, layer: Layer) -> Result<BTreeMap<&'static str, Binding>> {
        read_layer(layer, |request| self.transport.query(request))
    }
}

#[cfg(test)]
#[path = "tests/keymap.rs"]
mod tests;
