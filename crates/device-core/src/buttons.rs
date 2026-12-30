use crate::Dpi;
use crate::macros::{Playback, Shortcut};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Clutch,
    TiltLeft,
    TiltRight,
    WheelUp,
    WheelDown,
    ScrollMode,
    Dpi,
    Profile,
}

impl Button {
    pub const ALL: [Button; 13] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
        Self::Clutch,
        Self::TiltLeft,
        Self::TiltRight,
        Self::WheelUp,
        Self::WheelDown,
        Self::ScrollMode,
        Self::Dpi,
        Self::Profile,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "左键",
            Self::Right => "右键",
            Self::Middle => "中键",
            Self::Back => "后退",
            Self::Forward => "前进",
            Self::Clutch => "拇指扳机",
            Self::TiltLeft => "滚轮左倾",
            Self::TiltRight => "滚轮右倾",
            Self::WheelUp => "滚轮向上",
            Self::WheelDown => "滚轮向下",
            Self::ScrollMode => "滚轮模式键",
            Self::Dpi => "DPI 键",
            Self::Profile => "底部配置键",
        }
    }

    pub fn validate_playback(self, mode: Playback) -> Result<()> {
        ensure!(
            mode != Playback::Hold || !matches!(self, Self::WheelUp | Self::WheelDown),
            "滚轮滚动不能触发按住循环"
        );
        mode.validate()
    }

    pub fn standard(self) -> Action {
        match self {
            Self::Clutch => Action::Clutch(Dpi { x: 400, y: 400 }),
            Self::Dpi => Action::CycleDpi,
            Self::Profile => Action::CycleProfile,
            Self::ScrollMode => Action::ScrollMode,
            Self::TiltLeft | Self::TiltRight => Action::RepeatTilt(self, 142),
            _ => Action::Mouse(self),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Action {
    Disabled,
    Mouse(Button),
    RepeatTilt(Button, u16),
    DoubleClick,
    Keyboard(Shortcut),
    VolumeUp,
    VolumeDown,
    Mute,
    PlayPause,
    Previous,
    Next,
    DpiUp,
    DpiDown,
    CycleDpi,
    CycleDpiBack,
    Clutch(Dpi),
    ScrollMode,
    CycleProfile,
    CycleLocalBack,
    Macro(u32),
    MacroTrigger,
    OnboardMacro(u16, Playback),
    Unknown,
}

impl Action {
    pub fn validate(self, button: Button) -> Result<()> {
        ensure!(button != Button::Left, "保留左键用于主点击");
        match self {
            Self::Mouse(b) => ensure!(
                matches!(
                    b,
                    Button::Left
                        | Button::Right
                        | Button::Middle
                        | Button::Back
                        | Button::Forward
                        | Button::WheelUp
                        | Button::WheelDown
                        | Button::TiltLeft
                        | Button::TiltRight
                ),
                "不支持该鼠标动作"
            ),
            Self::RepeatTilt(b, ms) => ensure!(
                ms > 0 && matches!(b, Button::TiltLeft | Button::TiltRight),
                "不支持重复该动作"
            ),
            Self::Keyboard(k) => k.validate()?,
            Self::CycleLocalBack => ensure!(
                button == Button::ScrollMode,
                "反向循环本地配置需要滚轮模式键"
            ),
            Self::Clutch(dpi) => dpi.validate()?,
            Self::OnboardMacro(id, mode) => {
                ensure!(id != 0, "板载宏编号无效");
                button.validate_playback(mode)?;
            }
            Self::Macro(id) => ensure!(id != 0, "宏编号无效"),
            Self::Unknown => anyhow::bail!("不能写入未识别的按键功能"),
            _ => {}
        }
        Ok(())
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Disabled => "禁用",
            Self::Mouse(b) => b.label(),
            Self::RepeatTilt(b, _) => return write!(f, "{}（连续）", b.label()),
            Self::DoubleClick => "双击",
            Self::Keyboard(k) => return k.fmt(f),
            Self::VolumeUp => "音量加",
            Self::VolumeDown => "音量减",
            Self::Mute => "静音",
            Self::PlayPause => "播放 / 暂停",
            Self::Previous => "上一曲",
            Self::Next => "下一曲",
            Self::DpiUp => "DPI 升档",
            Self::DpiDown => "DPI 降档",
            Self::CycleDpi => "循环 DPI",
            Self::CycleDpiBack => "反向循环 DPI",
            Self::Clutch(dpi) => return write!(f, "按住 {dpi} DPI"),
            Self::ScrollMode => "切换滚轮模式",
            Self::CycleProfile => "循环板载配置",
            Self::CycleLocalBack => "反向循环本地配置",
            Self::Macro(id) => return write!(f, "宏 #{id}"),
            Self::MacroTrigger => "本地宏触发键",
            Self::OnboardMacro(id, mode) => return write!(f, "板载宏 #{id} · {mode}"),
            Self::Unknown => "其他设备功能",
        })
    }
}

pub type Bindings = BTreeMap<Button, Action>;

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Board {
    pub active: Option<u8>,
    pub slots: Vec<u8>,
    pub slot_names: BTreeMap<u8, String>,
    pub managed_slots: Vec<u8>,
    pub bindings: Bindings,
    pub macro_space: Option<u32>,
    pub local_macros: BTreeMap<u16, u32>,
    pub error: Option<String>,
}
