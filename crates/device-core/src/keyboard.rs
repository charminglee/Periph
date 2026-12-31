use std::collections::BTreeMap;

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::Connection;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyboardSnapshot {
    pub generation:     u64,
    pub connection:     Connection,
    pub firmware:       Option<String>,
    pub slave_firmware: [String; 2],
    pub data:           Option<KeyboardState>,
    pub slot_names:     [String; 4],
    pub macro_names:    [String; 8],
    pub display_off:    bool,
    pub lights_hidden:  bool,
    pub error:          Option<String>,
}

impl Default for KeyboardSnapshot {
    fn default() -> Self {
        Self {
            generation:     0,
            connection:     Connection::Missing,
            firmware:       None,
            slave_firmware: Default::default(),
            data:           None,
            slot_names:     std::array::from_fn(|i| format!("板载配置 {}", i + 1)),
            macro_names:    std::array::from_fn(|i| format!("M{}", i + 1)),
            display_off:    false,
            lights_hidden:  false,
            error:          None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyboardState {
    pub active_slot: u8,
    pub params:      Params,
    pub actuation:   Actuation,
    pub lighting:    Lighting,
    pub base:        BTreeMap<String, Binding>,
    pub function:    BTreeMap<String, Binding>,
    pub macros:      Vec<MacroSlot>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum KeyboardCommand {
    Refresh,
    SelectSlot(u8),
    RenameSlot {
        slot: u8,
        name: String,
    },
    SetDisplayOff(bool),
    SetParams(Params),
    SetLight {
        zone:  LightZone,
        light: Light,
    },
    SetCustomKeyColors(BTreeMap<String, [u8; 3]>),
    SetActuation(Actuation),
    ResetActuation,
    SetKeyBinding {
        layer: Layer,
        key:   String,
        raw:   [u8; 2],
    },
    ResetKeyBinding {
        layer: Layer,
        key:   String,
    },
    ResetKeymapLayer(Layer),
    SaveMacro {
        slot:     u8,
        name:     String,
        mode:     MacroMode,
        count:    u8,
        sequence: String,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum LightZone {
    Backlight,
    Logo,
    Ambient(u8),
    AllAmbient,
}

impl MacroSlot {
    pub fn sequence(&self) -> Result<String> {
        ensure!(
            !matches!(self.mode, Some(MacroMode::Unknown(_))),
            "未知播放方式，已保护原宏"
        );
        let mut tokens = Vec::new();
        for step in &self.steps {
            match step {
                MacroStep::Down(key) => tokens.push(format!("+{key}")),
                MacroStep::Up(key) => tokens.push(format!("-{key}")),
                MacroStep::DelayMs(0) => {},
                MacroStep::DelayMs(ms) => tokens.push(format!("{ms}ms")),
                MacroStep::Tap(_) | MacroStep::Raw(_) => bail!("包含暂不支持的动作，已保护原宏"),
            }
        }
        let text = tokens.join(" ");
        if !text.is_empty() {
            crate::macros::parse_sequence(&text)?;
        }
        Ok(text)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Params {
    pub win_lock:      bool,
    pub anti_mistouch: bool,
    pub ai_match:      bool,
    pub nkro:          Rollover,
    pub nkro_active:   bool,
    pub polling_hz:    u16,
    pub sleep_minutes: Option<u8>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Rollover {
    SixKeys,
    Auto,
    AllKeys,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Actuation {
    pub top_deadzone_um: u16,
    pub bottom_deadzone_um: u16,
    pub travel: Limits,
    pub rt: Limits,
    pub keys: BTreeMap<String, KeyActuation>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Limits {
    pub min_um:  u16,
    pub max_um:  u16,
    pub step_um: u16,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyActuation {
    pub travel_um: u16,
    pub rt:        bool,
    pub down_um:   u16,
    pub up_um:     u16,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Layer {
    Base = 0,
    Fn   = 1,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Binding {
    pub raw:    [u8; 2],
    pub action: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lighting {
    pub backlight: Light,
    pub logo:      Light,
    pub ambient:   BTreeMap<String, Light>,
    pub custom:    BTreeMap<String, Vec<[u8; 3]>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Light {
    pub mode: u8,
    pub mode_name: Option<String>,
    pub brightness_percent: u8,
    pub speed_raw: u8,
    pub speed_percent: u8,
    pub colorful: bool,
    pub rgb: [u8; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MacroSlot {
    pub slot:  u8,
    pub mode:  Option<MacroMode>,
    pub count: Option<u8>,
    pub steps: Vec<MacroStep>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum MacroMode {
    StopOnRelease,
    FinishRoundOnRelease,
    StopOnNextPress,
    FinishRoundOnNextPress,
    Retrigger,
    NoStop,
    Unknown(u8),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum MacroStep {
    Tap(String),
    Down(String),
    Up(String),
    DelayMs(u16),
    Raw(Vec<u8>),
}

#[cfg(test)]
#[path = "tests/keyboard.rs"]
mod tests;
