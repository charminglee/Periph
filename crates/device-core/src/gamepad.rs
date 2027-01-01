use serde::{Deserialize, Serialize};

use crate::{Appearance, Connection, DeviceImage};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Model {
    #[default]
    #[serde(rename = "dualsense")]
    DualSense,
    XboxSeries,
    XboxOneS,
    #[serde(rename = "xbox_elite_2")]
    XboxElite2,
}

impl Model {
    pub fn label(self) -> &'static str {
        match self {
            Self::DualSense => "DualSense",
            Self::XboxSeries => "Xbox Series X|S",
            Self::XboxOneS => "Xbox One S",
            Self::XboxElite2 => "Xbox Elite Series 2",
        }
    }

    pub fn is_sony(self) -> bool {
        self == Self::DualSense
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transport {
    Usb,
    Bluetooth,
    #[default]
    Unknown,
}

impl Transport {
    pub fn label(self) -> &'static str {
        match self {
            Self::Usb => "USB 有线",
            Self::Bluetooth => "蓝牙",
            Self::Unknown => "连接方式未知",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChargeStatus {
    Discharging,
    Charging,
    Full,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    pub level:   u8,
    pub status:  ChargeStatus,
    pub updated: u64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gamepad {
    pub id:           u64,
    pub generation:   u64,
    pub model:        Model,
    pub product_name: Option<String>,
    pub firmware:     Option<String>,
    pub battery:      Option<Battery>,
    pub name:         String,
    pub alias:        Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image:        Option<DeviceImage>,
    pub edition:      Option<String>,
    pub color_code:   Option<String>,
    pub transport:    Transport,
    pub connection:   Connection,
    pub temporary:    bool,
    pub linked:       bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_from:  Option<u64>,
    pub error:        Option<String>,
    pub path:         String,
    pub container:    Option<u128>,
    pub pid:          u16,
    pub hid_pid:      u16,
}

impl Gamepad {
    pub fn battery_display(&self) -> Option<(Battery, String, &'static str)> {
        let battery = self.battery.filter(|_| self.connection == Connection::Online)?;
        let status = match battery.status {
            ChargeStatus::Charging => "充电中",
            ChargeStatus::Discharging => "未充电",
            ChargeStatus::Full => "已充满",
            ChargeStatus::Unknown if battery.level == 100 => "电量已满",
            ChargeStatus::Unknown => "充电状态未知",
        };
        let prefix = if !self.model.is_sony() && self.transport == Transport::Usb {
            "≈"
        } else {
            ""
        };
        Some((battery, format!("{prefix}{}%", battery.level), status))
    }

    pub fn default_name(&self) -> String {
        let product = self
            .product_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.model.label());
        let limited = self
            .color_code
            .as_deref()
            .is_some_and(|code| code == "30" || code.starts_with('Z'));
        let edition = self.edition.as_deref().filter(|_| limited);
        let base = edition
            .and_then(|s| product.strip_suffix(s))
            .unwrap_or(product)
            .trim_end();
        let name = match (self.model, base) {
            (Model::DualSense, "DualSense" | "Wireless Controller" | "DualSense Wireless Controller") => {
                "DualSense 无线控制器"
            },
            (Model::XboxSeries, _) => "Xbox Series X/S 无线控制器",
            _ => base,
        };
        match edition {
            Some(edition) => format!("{name} {edition}"),
            None => name.to_owned(),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamepadSnapshot {
    pub devices: Vec<Gamepad>,
    pub error:   Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GamepadCommand {
    Refresh,
    Rename { id: u64, name: String },
    Customize { id: u64, appearance: Appearance },
    Link { id: u64, target: u64 },
    Unlink { id: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    South,
    East,
    West,
    North,
    Up,
    Down,
    Left,
    Right,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
    Select,
    Start,
    Home,
    Touch,
    Mute,
    Share,
}

impl Button {
    pub const ALL: [Self; 20] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::L1,
        Self::R1,
        Self::L2,
        Self::R2,
        Self::L3,
        Self::R3,
        Self::Select,
        Self::Start,
        Self::Home,
        Self::Touch,
        Self::Mute,
        Self::Share,
    ];

    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    pub fn label(self, model: Model) -> &'static str {
        use Button::*;
        let (xbox, sony) = match self {
            South => ("A", "×"),
            East => ("B", "○"),
            West => ("X", "□"),
            North => ("Y", "△"),
            Up => return "↑",
            Down => return "↓",
            Left => return "←",
            Right => return "→",
            L1 => ("LB", "L1"),
            R1 => ("RB", "R1"),
            L2 => ("LT", "L2"),
            R2 => ("RT", "R2"),
            L3 => ("LS", "L3"),
            R3 => ("RS", "R3"),
            Select => ("View", "Create"),
            Start => ("Menu", "Options"),
            Home => ("Xbox", "PS"),
            Touch => return "触摸板",
            Mute => return "静音",
            Share => return "Share",
        };
        if model.is_sony() { sony } else { xbox }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Input {
    pub buttons:   u32,
    pub supported: u32,
    pub left:      [f32; 2],
    pub right:     [f32; 2],
    pub triggers:  [f32; 2],
}
