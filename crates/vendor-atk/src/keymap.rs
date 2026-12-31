use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use device_core::keyboard::KeyboardState;
pub use device_core::keyboard::{Binding, Layer};
use device_core::macros::{key_code, key_name};

use super::Keyboard;
use crate::layout::{COLS, KEYS, ROWS};

pub fn action(raw: [u8; 2]) -> Option<&'static str> {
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

pub fn parse_action(text: &str) -> Result<[u8; 2]> {
    let text = text.trim();
    if let Some(code) = key_code(text) {
        return Ok([0, code]);
    }
    ensure!(
        !text.contains('+'),
        "此键盘的组合键编码尚未核实，请将组合键录入宏后绑定宏槽"
    );
    [0, 0x52, 0x77, 0x78, 0x7E]
        .into_iter()
        .flat_map(|class| (0..=u8::MAX).map(move |id| [class, id]))
        .find(|&raw| raw != [0x7E, 64] && action(raw).is_some_and(|name| name.eq_ignore_ascii_case(text)))
        .with_context(|| format!("不支持的键盘动作 {text}"))
}

fn read_layer(
    layer: Layer,
    command: u8,
    mut query: impl FnMut(&[u8]) -> Result<[u8; 384]>,
) -> Result<BTreeMap<String, Binding>> {
    const LAYER_BYTES: usize = ROWS * COLS * 2;
    const CHUNK: usize = 28;

    // 150 字节的基础层与 Fn 层共用偏移 140 的分片，读取 Fn 时跳过前 10 字节。
    let start = layer as usize * LAYER_BYTES;
    let skip = start % CHUNK;
    let mut data = Vec::new();
    for offset in (start - skip..start + LAYER_BYTES).step_by(CHUNK) {
        let [hi, lo] = (offset as u16).to_be_bytes();
        let report = query(&[command, hi, lo, CHUNK as u8])?;
        data.extend_from_slice(&report[4..4 + CHUNK]);
    }
    let mut bindings = BTreeMap::new();
    for key in &KEYS {
        let offset = skip + (key.row * COLS + key.col) * 2;
        let raw = [data[offset], data[offset + 1]];
        bindings.insert(
            key.name.to_owned(),
            Binding {
                raw,
                action: action(raw).map(str::to_owned),
            },
        );
    }
    Ok(bindings)
}

impl Keyboard {
    pub fn keymap(&self, layer: Layer) -> Result<BTreeMap<String, Binding>> {
        read_layer(layer, 0x12, |request| self.transport.query(request))
    }

    pub(crate) fn set_keymap(
        &self,
        current: &KeyboardState,
        layer: Layer,
        key: Option<&str>,
        raw: Option<[u8; 2]>,
    ) -> Result<()> {
        let original = match layer {
            Layer::Base => &current.base,
            Layer::Fn => &current.function,
        };
        let mut expected = self.keymap(layer)?;
        ensure!(expected == *original, "当前层按键已变更，请刷新后重试");
        if let Some(key) = key {
            ensure!(expected.contains_key(key), "未知按键 {key}");
        }
        if let Some(raw) = raw {
            ensure!(raw != [0x7E, 64], "不支持绑定恢复出厂设置");
            let name = action(raw).context("尚未核实该按键编码")?;
            if let [0x77, index] = raw {
                let slots = self.macros()?;
                ensure!(slots == current.macros, "板载宏已变更，请刷新后重试");
                ensure!(!slots[usize::from(index)].steps.is_empty(), "请先保存宏 {name}");
            }
            let binding = expected.get_mut(key.context("请指定按键")?).context("按键不存在")?;
            *binding = Binding {
                raw,
                action: Some(name.to_owned()),
            };
        } else {
            let defaults = read_layer(layer, 0x1E, |request| self.transport.query(request))?;
            ensure!(
                defaults.values().any(|value| value.raw != [0, 0]),
                "未读取到有效的默认层"
            );
            for (name, binding) in defaults {
                if key.is_none_or(|k| k == name) {
                    expected.insert(name, binding);
                }
            }
        }
        if layer == Layer::Base && original.values().any(|v| v.raw == [0x52, 33]) {
            ensure!(
                expected.values().any(|v| v.raw == [0x52, 33]),
                "基础层须保留至少一个 Fn 键"
            );
        }
        let mut frames = Vec::new();
        for key in &KEYS {
            let [class, id] = expected[key.name].raw;
            if original[key.name].raw != [class, id] {
                ensure!(
                    action([class, id]).is_some(),
                    "未核实 {} 的默认键码，请保留当前设置",
                    key.name
                );
                frames.push(vec![5, layer as u8, key.row as u8, key.col as u8, class, id]);
            }
        }
        // 多键重置若被中断，也应先装好目标 Fn 再移除原来的 Fn。
        frames.sort_by_key(|frame| frame[4..] != [0x52, 33]);
        self.commit(current.active_slot, &frames)?;
        ensure!(self.keymap(layer)? == expected, "改键后读回不一致");
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/keymap.rs"]
mod tests;
