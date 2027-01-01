use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub mod buttons;
pub mod gamepad;
pub mod keyboard;
pub mod lighting;
pub mod macros;
pub mod profiles;
use lighting::Lighting;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceImage {
    pub file:  String,
    pub cover: bool,
}

impl DeviceImage {
    pub fn valid_file(&self) -> bool {
        self.file.split_once('.').is_some_and(|(hash, ext)| {
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(ext, "png" | "jpg" | "webp")
        })
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearance {
    pub alias: Option<String>,
    pub image: Option<DeviceImage>,
}

impl Appearance {
    pub fn validate(&self) -> Result<()> {
        if let Some(name) = &self.alias {
            ensure!(name.chars().count() <= 32, "名称最多 32 个字符");
            ensure!(!name.chars().any(char::is_control), "名称不能包含控制字符");
            ensure!(!name.is_empty() && name.trim() == name, "设备名称无效");
        }
        ensure!(
            self.image.as_ref().is_none_or(DeviceImage::valid_file),
            "设备图片文件名无效"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Dpi {
    pub x: u16,
    pub y: u16,
}

impl Dpi {
    pub fn validate(self) -> Result<()> {
        ensure!(
            [self.x, self.y].iter().all(|v| (100..=35000).contains(v)),
            "DPI 必须在 100～35000 之间"
        );
        Ok(())
    }
}

impl std::fmt::Display for Dpi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.x == self.y {
            write!(f, "{}", self.x)
        } else {
            write!(f, "{} × {}", self.x, self.y)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stages {
    pub active: usize,
    pub values: Vec<Dpi>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Readings {
    pub firmware: Option<String>,
    pub battery: Option<u8>,
    pub charging: Option<bool>,
    pub updated: Option<u64>,
    pub dpi: Option<Dpi>,
    pub stages: Option<Stages>,
    pub polling: Option<u16>,
    pub free_spin: Option<bool>,
    pub smart: Option<bool>,
    pub acceleration: Option<bool>,
    pub smart_level: Option<u8>,
    pub acceleration_level: Option<u8>,
    pub brightness: Option<u8>,
    pub dimming: Option<Dimming>,
    pub sleep_minutes: Option<u16>,
    pub low_power: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Dimming {
    Off,
    Dark,
    Quarter,
    Half,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Setting {
    Dpi(Dpi),
    Stages(Stages),
    Polling(u16),
    FreeSpin(bool),
    Smart(bool),
    Acceleration(bool),
    SmartLevel(u8),
    AccelerationLevel(u8),
    Brightness(u8),
    Dimming(Dimming),
    Sleep(u16),
    LowPower(u8),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum StageEdit {
    Select(usize),
    Update(usize, Dpi),
    Add(Dpi),
    Disable,
    Enable(usize),
    DisableAt(usize),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisabledStage {
    pub slot: usize,
    pub dpi: Dpi,
}

impl Setting {
    pub fn validate(&self) -> Result<()> {
        use Setting::*;
        match self {
            Dpi(dpi) => dpi.validate()?,
            Stages(stages) => stages.validate()?,
            Polling(rate) => ensure!(
                matches!(rate, 125 | 500 | 1000),
                "轮询率必须为 125、500 或 1000 Hz"
            ),
            SmartLevel(v) | AccelerationLevel(v) => ensure!((1..=5).contains(v), "滚轮等级为 1～5"),
            Sleep(m) => ensure!((1..=15).contains(m), "休眠时长必须在 1～15 分钟之间"),
            LowPower(v) => ensure!(
                (5..=100).contains(v) && v % 5 == 0,
                "低能耗阈值应为 5～100 的 5 的倍数"
            ),
            Brightness(v) => ensure!(*v <= 100, "亮度上限为 100%"),
            FreeSpin(_) | Smart(_) | Acceleration(_) | Dimming(_) => {}
        }
        Ok(())
    }
}

impl Stages {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=5).contains(&self.values.len()) && self.active < self.values.len(),
            "需要 1～5 档有效 DPI，当前档必须启用"
        );
        self.values.iter().try_for_each(|dpi| dpi.validate())
    }

    pub fn edited(&self, edit: StageEdit, paused: &mut Vec<DisabledStage>) -> Result<Self> {
        self.validate()?;
        let mut next = self.clone();
        match edit {
            StageEdit::Select(i) => next.active = i,
            StageEdit::Update(i, dpi) => {
                ensure!(i < next.values.len(), "目标档位不存在");
                next.values[i] = dpi;
            }
            StageEdit::Add(dpi) => {
                ensure!(
                    next.values.len() + paused.len() < 5,
                    "最多保留五档，请先恢复已停用的档位"
                );
                next.values.push(dpi);
            }
            StageEdit::Disable | StageEdit::DisableAt(_) => {
                let index = if let StageEdit::DisableAt(i) = edit {
                    i
                } else {
                    self.active
                };
                ensure!(index < next.values.len(), "目标档位不存在");
                ensure!(next.values.len() > 1, "至少保留一个可用档位");
                let slot = (0..5)
                    .filter(|i| paused.iter().all(|d| d.slot != *i))
                    .nth(index)
                    .context("档位表已变化，请先恢复停用的档位")?;
                let dpi = next.values.remove(index);
                paused.push(DisabledStage { slot, dpi });
                paused.sort_by_key(|d| d.slot);
                next.active -= usize::from(index < next.active);
                next.active = next.active.min(next.values.len() - 1);
            },
            StageEdit::Enable(index) => {
                ensure!(
                    index < paused.len() && next.values.len() < 5,
                    "无法恢复该档位"
                );
                let old = paused.remove(index);
                let pos = old.slot.saturating_sub(index).min(next.values.len());
                next.values.insert(pos, old.dpi);
                next.active += usize::from(next.active >= pos);
            }
        }
        next.validate()?;
        Ok(next)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Preferences {
    pub low_alert: u8,
    pub full_alert: bool,
    pub display_off: bool,
    pub lights_idle: u8,

    pub last_brightness: u8,
    pub disabled_stages: Vec<DisabledStage>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub macro_triggers:  BTreeMap<u8, BTreeMap<buttons::Button, u32>>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            low_alert: 20,
            full_alert: true,
            display_off: false,
            lights_idle: 0,
            last_brightness: 50,
            disabled_stages: Vec::new(),
            macro_triggers:  BTreeMap::new(),
        }
    }
}

impl Preferences {
    pub fn update_macro_triggers(&mut self, slot: u8, bindings: &buttons::Bindings) {
        let triggers = self.macro_triggers.entry(slot).or_default();
        for (&button, &action) in bindings {
            match action {
                buttons::Action::Macro(id) => {
                    triggers.insert(button, id);
                },
                buttons::Action::MacroTrigger => {},
                _ => {
                    triggers.remove(&button);
                },
            }
        }
        if triggers.is_empty() {
            self.macro_triggers.remove(&slot);
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(self.disabled_stages.len() <= 4, "停用档位超出上限");
        ensure!(
            self.disabled_stages
                .windows(2)
                .all(|w| w[0].slot < w[1].slot),
            "停用档位顺序无效"
        );
        for stage in &self.disabled_stages {
            ensure!(stage.slot < 5, "停用档位序号无效");
            stage.dpi.validate()?
        }
        ensure!(
            self.low_alert <= 100
                && self.lights_idle <= 15
                && (1..=100).contains(&self.last_brightness),
            "偏好设置超出范围"
        );
        for (&slot, triggers) in &self.macro_triggers {
            ensure!(
                (1..=6).contains(&slot)
                    && triggers
                        .iter()
                        .all(|(&button, &id)| button != buttons::Button::Left && id != 0),
                "本地宏触发键无效"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub enum Connection {
    #[default]
    Missing,
    Unresponsive,
    Online,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub generation: u64,
    pub stopping: bool,
    pub idle: bool,
    pub lights_hidden: bool,
    pub preview_zone: Option<usize>,
    pub connection: Connection,
    pub model: String,
    pub values: Readings,
    pub preferences: Preferences,
    pub lighting: Option<Lighting>,
    pub autostart: bool,
    pub board: buttons::Board,
    pub library: std::sync::Arc<profiles::Library>,
    pub current_profile: Option<u32>,
    #[serde(default)]
    pub restoring_profile: bool,
    pub library_error: Option<String>,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn profile_label(&self) -> &str {
        if let Some(id) = self.current_profile
            && let Ok(profile) = self.library.profile(id)
        {
            &profile.name
        } else if self.restoring_profile {
            "正在恢复配置…"
        } else {
            "未启用配置"
        }
    }

    pub fn binding(&self, button: buttons::Button) -> Option<buttons::Action> {
        use buttons::Action;

        let action = *self.board.bindings.get(&button)?;
        if action == Action::MacroTrigger
            && let Some(slot) = self.board.active
            && let Some(&id) = self
                .preferences
                .macro_triggers
                .get(&slot)
                .and_then(|keys| keys.get(&button))
            && let Ok(m) = self.library.macro_by_id(id)
            && button.validate_playback(m.playback).is_ok()
        {
            return Some(Action::Macro(id));
        }
        Some(action)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Command {
    Refresh,
    Apply(Setting),
    Lights(Box<Lighting>),
    Preview { index: usize, color: [u8; 3] },
    EditStages { expected: Stages, edit: StageEdit },
    Preferences(Preferences),
    Autostart(bool),
    Edit { revision: u32, edit: profiles::Edit },
    Shutdown,
}

pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
