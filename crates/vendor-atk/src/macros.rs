use anyhow::{Result, ensure};
use device_core::macros::key_name;
use serde::Serialize;

use super::Keyboard;

const SLOT_COUNT: usize = 8;
const CHUNK: u8 = 28;
const MAX_BYTES: u16 = 1810;

#[derive(Debug, Serialize)]
pub struct MacroSlot {
    pub slot:  u8,
    pub mode:  Option<MacroMode>,
    pub count: Option<u8>,
    pub steps: Vec<MacroStep>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub enum MacroMode {
    StopOnRelease,
    FinishRoundOnRelease,
    StopOnNextPress,
    FinishRoundOnNextPress,
    Retrigger,
    NoStop,
    Unknown(u8),
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub enum MacroStep {
    Tap(String),
    Down(String),
    Up(String),
    DelayMs(u16),
    Raw(Vec<u8>),
}

fn decode_steps(mut data: &[u8]) -> Vec<MacroStep> {
    let mut steps = Vec::new();
    while !data.is_empty() {
        let (action, key, rest) = match data {
            [1, action @ 1..=3, code, rest @ ..] => {
                let key = match *code {
                    0xD1..=0xD5 => format!("M{}", code - 0xD0),
                    _ => key_name(*code).map_or_else(|| format!("0x{code:02X}"), str::to_owned),
                };
                (*action, key, rest)
            },
            [1, 4, low @ 1..=255, high @ 1..=255, rest @ ..] => {
                let ms = u16::from_le_bytes([low - 1, high - 1]);
                steps.push(MacroStep::DelayMs(ms));
                data = rest;
                continue;
            },
            [1, action @ 5..=7, code, class, rest @ ..] => (*action, format!("0x{class:02X}{code:02X}"), rest),
            _ => {
                // 未知指令没有可靠的长度标记，保留本槽余下字节。
                steps.push(MacroStep::Raw(data.to_vec()));
                break;
            },
        };
        steps.push(match action {
            1 | 5 => MacroStep::Tap(key),
            2 | 6 => MacroStep::Down(key),
            _ => MacroStep::Up(key),
        });
        data = rest;
    }
    steps
}

fn read_slots(mut query: impl FnMut(&[u8]) -> Result<[u8; 384]>) -> Result<Vec<MacroSlot>> {
    let reply = query(&[0x0D])?;
    let size = u16::from_be_bytes([reply[1], reply[2]]);
    ensure!(
        (SLOT_COUNT as u16..=MAX_BYTES).contains(&size),
        "板载宏容量异常，返回 {size} 字节"
    );

    let mut data = Vec::new();
    let mut slots = 0;
    for offset in (0..size).step_by(usize::from(CHUNK)) {
        let [hi, lo] = offset.to_be_bytes();
        let reply = query(&[0x0E, hi, lo, CHUNK])?;
        let len = usize::from(size - offset).min(usize::from(CHUNK));
        let chunk = &reply[4..4 + len];
        data.extend_from_slice(chunk);
        slots += chunk.iter().filter(|&&b| b == 0).count();
        if slots >= SLOT_COUNT {
            break;
        }
    }
    ensure!(slots >= SLOT_COUNT, "读取 {} 字节后仍缺少板载宏槽结束标记", data.len());

    let mut macros = Vec::with_capacity(SLOT_COUNT);
    for (index, bytes) in data.split(|&b| b == 0).take(SLOT_COUNT).enumerate() {
        let (mode, count) = if bytes.is_empty() {
            (None, None)
        } else {
            let reply = query(&[0x02, 0x96, 0x4D, index as u8])?;
            let mode = match reply[4] {
                1 => MacroMode::StopOnRelease,
                2 => MacroMode::FinishRoundOnRelease,
                3 => MacroMode::StopOnNextPress,
                4 => MacroMode::FinishRoundOnNextPress,
                5 => MacroMode::Retrigger,
                6 => MacroMode::NoStop,
                value => MacroMode::Unknown(value),
            };
            (Some(mode), Some(reply[5]))
        };
        macros.push(MacroSlot {
            slot: index as u8 + 1,
            mode,
            count,
            steps: decode_steps(bytes),
        });
    }
    Ok(macros)
}

impl Keyboard {
    pub fn macros(&self) -> Result<Vec<MacroSlot>> {
        read_slots(|prefix| self.transport.query(prefix))
    }
}

#[cfg(test)]
#[path = "tests/macros.rs"]
mod tests;
