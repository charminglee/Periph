use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Playback {
    #[default]
    Once,
    Repeat(u8),
    Hold,
    Toggle,
}

impl Playback {
    pub fn validate(self) -> Result<()> {
        ensure!(!matches!(self, Self::Repeat(0 | 1)), "重复次数应为 2～255");
        Ok(())
    }
}

impl fmt::Display for Playback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Once => write!(f, "单次"),
            Self::Repeat(n) => write!(f, "重复 {n} 次"),
            Self::Hold => write!(f, "按住循环"),
            Self::Toggle => write!(f, "再次按下停止"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    pub id: u32,
    pub name: String,
    pub playback: Playback,
    pub sequence: String,
}

// USB HID 键盘页从 0x04 起连续编号，修饰键从 0xE0 开始。
#[rustfmt::skip]
const KEYS: &[&str] = &[
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "Enter", "Esc",
    "Backspace", "Tab", "Space", "Minus", "Equal", "[", "]", "\\", "NonUSHash", ";", "'", "Grave", ",",
    ".", "/", "CapsLock", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    "PrintScreen", "ScrollLock", "Pause", "Insert", "Home", "PageUp", "Delete", "End", "PageDown",
    "Right", "Left", "Down", "Up", "NumLock", "NumDivide", "NumMultiply", "NumMinus", "NumPlus",
    "NumEnter", "Num1", "Num2", "Num3", "Num4", "Num5", "Num6", "Num7", "Num8", "Num9", "Num0",
    "NumDecimal", "NonUSBackslash", "Menu", "Power", "NumEqual", "F13", "F14", "F15", "F16", "F17",
    "F18", "F19", "F20", "F21", "F22", "F23", "F24",
];
const MODIFIERS: [&str; 8] = [
    "Ctrl", "Shift", "Alt", "Win", "RCtrl", "RShift", "RAlt", "RWin",
];

pub fn key_name(code: u8) -> Option<&'static str> {
    match code {
        0xe0..=0xe7 => Some(MODIFIERS[(code - 0xe0) as usize]),
        4.. => KEYS.get((code - 4) as usize).copied(),
        _ => None,
    }
}

pub fn key_code(name: &str) -> Option<u8> {
    let name = match name.to_ascii_lowercase().as_str() {
        "control" => "Ctrl",
        "escape" => "Esc",
        "return" => "Enter",
        "super" | "meta" => "Win",
        "pageup" | "page-up" => "PageUp",
        "pagedown" | "page-down" => "PageDown",
        "-" => "Minus",
        "=" => "Equal",
        "`" => "Grave",
        " " => "Space",
        _ => name,
    };
    [(&MODIFIERS[..], 0xe0), (KEYS, 4)]
        .into_iter()
        .find_map(|(names, base)| {
            names
                .iter()
                .position(|k| k.eq_ignore_ascii_case(name))
                .map(|i| base + i as u8)
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub modifiers: u8,
    pub key: u8,
}

impl Shortcut {
    pub fn parse(text: &str) -> Result<Self> {
        let mut result = Self {
            modifiers: 0,
            key: 0,
        };
        for part in text.split('+') {
            let code = key_code(part.trim()).with_context(|| format!("无法识别按键「{part}」"))?;
            if code >= 0xe0 {
                result.modifiers |= 1 << (code - 0xe0);
            } else {
                ensure!(result.key == 0, "组合键只能有一个普通键");
                result.key = code;
            }
        }
        result.validate()?;
        Ok(result)
    }

    pub fn validate(self) -> Result<()> {
        ensure!(
            (self.key == 0 && self.modifiers != 0)
                || (self.key < 0xe0 && key_name(self.key).is_some()),
            "键盘映射无效"
        );
        Ok(())
    }

    fn codes(self) -> impl DoubleEndedIterator<Item = u8> {
        (0..8)
            .filter(move |i| self.modifiers & (1 << i) != 0)
            .map(|i| i + 0xe0)
            .chain((self.key != 0).then_some(self.key))
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            self.codes()
                .filter_map(key_name)
                .collect::<Vec<_>>()
                .join("+")
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Key(u8),
    Mouse(u8),
}

impl Input {
    fn parse(s: &str) -> Result<Self> {
        if let Some(button) = s.strip_prefix("M").or_else(|| s.strip_prefix('m'))
            && let Ok(id @ 1..=5) = button.parse::<u8>()
        {
            return Ok(Self::Mouse(id));
        }
        Ok(Self::Key(
            key_code(s).with_context(|| format!("无法识别按键「{s}」"))?,
        ))
    }
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Key(code) => write!(f, "{}", key_name(code).unwrap_or("?")),
            Self::Mouse(button) => write!(f, "M{button}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Down(Input),
    Up(Input),
    Wait(u16),
    Wheel(i8),
}

pub const MAX_STEPS: usize = 1024;

pub fn parse_sequence(text: &str) -> Result<Vec<Step>> {
    ensure!(text.len() <= 16384, "宏文本过长");
    let mut steps = Vec::new();
    let mut held = Vec::new();
    let mut has_input = false;
    for token in text.split_whitespace() {
        let first = steps.len();
        if let Some(key) = token.strip_prefix('+') {
            steps.push(Step::Down(Input::parse(key)?));
        } else if let Some(key) = token.strip_prefix('-') {
            steps.push(Step::Up(Input::parse(key)?));
        } else if let Some(delay) = token.strip_suffix("ms") {
            let ms = delay
                .parse::<u16>()
                .ok()
                .filter(|v| *v > 0)
                .context("等待时间为 1～65535ms")?;
            steps.push(Step::Wait(ms));
        } else if token.eq_ignore_ascii_case("WheelUp") {
            steps.push(Step::Wheel(1));
        } else if token.eq_ignore_ascii_case("WheelDown") {
            steps.push(Step::Wheel(-1));
        } else {
            let keys = if token.contains('+') {
                Shortcut::parse(token)?.codes().map(Input::Key).collect()
            } else {
                vec![Input::parse(token)?]
            };
            steps.extend(keys.iter().copied().map(Step::Down));
            steps.push(Step::Wait(20));
            steps.extend(keys.into_iter().rev().map(Step::Up));
        }
        ensure!(steps.len() <= MAX_STEPS, "宏展开后最多 {MAX_STEPS} 步");
        for step in &steps[first..] {
            match *step {
                Step::Down(key) => {
                    ensure!(!held.contains(&key), "{key} 已经按下");
                    held.push(key);
                    has_input = true;
                }
                Step::Up(key) => {
                    let pos = held
                        .iter()
                        .position(|k| *k == key)
                        .with_context(|| format!("{key} 尚未按下"))?;
                    held.remove(pos);
                }
                Step::Wheel(_) => has_input = true,
                Step::Wait(_) => {}
            }
        }
    }
    if let Some(key) = held.first() {
        bail!("请补上 -{key} 以松开按键");
    }
    ensure!(has_input, "宏中至少需要一次键盘或鼠标操作");
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_names_and_shortcuts() {
        for (name, hid) in [
            ("C", 6),
            ("1", 30),
            ("Esc", 41),
            ("F12", 69),
            ("Down", 81),
            ("Num0", 98),
            ("F24", 115),
            ("RWin", 231),
        ] {
            assert_eq!(key_code(name), Some(hid));
            assert_eq!(key_name(hid), Some(name));
        }
        let chord = Shortcut::parse("shift+ctrl+c").unwrap();
        assert_eq!(
            chord,
            Shortcut {
                modifiers: 3,
                key: 6
            }
        );
        assert_eq!(chord.to_string(), "Ctrl+Shift+C");
        assert_eq!(Shortcut::parse("Alt").unwrap().key, 0);
        for invalid in ["", "Ctrl+", "X+Y", "M2", "F25"] {
            assert!(Shortcut::parse(invalid).is_err());
        }
    }

    #[test]
    fn manual_and_recorded_actions_share_validation() {
        let steps = parse_sequence("Ctrl+C 150ms M4 WheelDown").unwrap();
        assert_eq!(
            steps,
            parse_sequence("+Ctrl +C 20ms -C -Ctrl 150ms\n+M4 20ms -M4 WheelDown").unwrap()
        );
        assert_eq!(steps.last(), Some(&Step::Wheel(-1)));
        for invalid in [
            "",
            "30ms",
            "+Ctrl C",
            "+M4 +M4",
            "A -A",
            "-M1",
            "A 0ms",
            "A 65536ms",
            "M6",
            "+B B -B",
        ] {
            assert!(parse_sequence(invalid).is_err(), "{invalid}");
        }
        assert!(parse_sequence(&"A ".repeat(342)).is_err());
        assert!(Playback::Repeat(1).validate().is_err());
    }
}
