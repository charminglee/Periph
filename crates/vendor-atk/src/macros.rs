use anyhow::{Context, Result, bail, ensure};
use device_core::keyboard::{KeyboardState, Layer};
pub use device_core::keyboard::{MacroMode, MacroSlot, MacroStep};
use device_core::macros::{Input, Step, key_name};

use super::Keyboard;

pub const MAX_COUNT: u8 = 249;
const SLOT_COUNT: usize = 8;
const CHUNK: u8 = 28;
const MAX_BYTES: u16 = 1810;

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

struct MacroBank {
    slots:    Vec<MacroSlot>,
    data:     Vec<u8>,
    capacity: usize,
}

fn read_slots(mut query: impl FnMut(&[u8]) -> Result<[u8; 384]>) -> Result<MacroBank> {
    let reply = query(&[0x0D])?;
    let size = u16::from_be_bytes([reply[1], reply[2]]);
    ensure!(
        (SLOT_COUNT as u16..=MAX_BYTES).contains(&size),
        "板载宏容量异常，返回 {size} 字节"
    );

    let mut data = Vec::new();
    let mut slots = 0;
    'read: for offset in (0..size).step_by(usize::from(CHUNK)) {
        let [hi, lo] = offset.to_be_bytes();
        let reply = query(&[0x0E, hi, lo, CHUNK])?;
        let len = usize::from(size - offset).min(usize::from(CHUNK));
        let chunk = &reply[4..4 + len];
        for &byte in chunk {
            data.push(byte);
            if byte == 0 {
                slots += 1;
                if slots == SLOT_COUNT {
                    break 'read;
                }
            }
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
    Ok(MacroBank {
        slots: macros,
        data,
        capacity: usize::from(size),
    })
}

fn encode(sequence: &str) -> Result<Vec<u8>> {
    if sequence.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut actions = Vec::new();
    for step in device_core::macros::parse_sequence(sequence)? {
        match step {
            Step::Down(input) | Step::Up(input) => {
                let code = match input {
                    Input::Key(code) => code,
                    Input::Mouse(button) => 0xD0 + button,
                };
                actions.push((if matches!(step, Step::Down(_)) { 2 } else { 3 }, code, 0u16));
            },
            Step::Wait(ms) => {
                let (_, _, delay) = actions.last_mut().context("ATK 板载宏不能以等待开头")?;
                *delay = delay.checked_add(ms).context("连续等待时间过长")?;
            },
            Step::Wheel(_) => bail!("ATK 板载宏尚不支持滚轮动作"),
        }
    }
    ensure!(
        actions.len() * 7 + SLOT_COUNT <= usize::from(MAX_BYTES),
        "宏超过板载容量"
    );
    let mut data = Vec::with_capacity(actions.len() * 7);
    for (action, code, delay) in actions {
        // 两个延时字节各加 1 避开槽分隔符，原字节为 255 时固件无法无损表示。
        let [low, high] = delay.to_le_bytes();
        ensure!(
            low != 255 && high != 255,
            "ATK 无法准确表示 {delay}ms，最大 65278ms 且低字节不能为 255"
        );
        data.extend([1, action, code, 1, 4, low + 1, high + 1]);
    }
    Ok(data)
}

pub fn parse_sequence(sequence: &str) -> Result<Vec<MacroStep>> {
    Ok(decode_steps(&encode(sequence)?))
}

impl Keyboard {
    pub fn macros(&self) -> Result<Vec<MacroSlot>> {
        Ok(read_slots(|prefix| self.transport.query(prefix))?.slots)
    }

    pub(crate) fn save_macro(
        &self,
        current: &KeyboardState,
        slot: u8,
        mode: MacroMode,
        count: u8,
        sequence: &str,
    ) -> Result<()> {
        ensure!((1..=8).contains(&slot), "宏槽应为 M1～M8");
        let mut bank = read_slots(|prefix| self.transport.query(prefix))?;
        ensure!(bank.slots == current.macros, "板载宏已变更，请刷新后重试");
        let index = usize::from(slot - 1);
        let old = &bank.slots[index];
        old.sequence()?;
        let encoded = encode(sequence)?;
        let empty = encoded.is_empty();
        let desired = MacroSlot {
            slot,
            mode: (!empty).then_some(mode),
            count: (!empty).then_some(count),
            steps: decode_steps(&encoded),
        };
        let mut data = Vec::new();
        for (i, bytes) in bank.data.split(|&b| b == 0).take(SLOT_COUNT).enumerate() {
            data.extend_from_slice(if i == index { &encoded } else { bytes });
            data.push(0);
        }
        ensure!(
            data.len() <= bank.capacity,
            "8 个宏需 {} 字节，超过板载容量 {} 字节",
            data.len(),
            bank.capacity
        );
        let mut frames = Vec::new();
        if bank.data != data {
            for (i, chunk) in data.chunks(usize::from(CHUNK)).enumerate() {
                let [hi, lo] = (i as u16 * u16::from(CHUNK)).to_be_bytes();
                let mut frame = vec![0x0F, hi, lo, chunk.len() as u8];
                frame.extend_from_slice(chunk);
                frames.push(frame);
            }
        }
        if !empty {
            ensure!((1..=MAX_COUNT).contains(&count), "宏执行次数应为 1～{MAX_COUNT}");
            let code = match mode {
                MacroMode::StopOnRelease => 1,
                MacroMode::FinishRoundOnRelease => 2,
                MacroMode::StopOnNextPress => 3,
                MacroMode::FinishRoundOnNextPress => 4,
                MacroMode::Retrigger => 5,
                MacroMode::NoStop => 6,
                MacroMode::Unknown(_) => bail!("不支持该宏播放模式"),
            };
            if old.mode != desired.mode || old.count != desired.count {
                frames.push(vec![3, 0x96, 0x4D, slot - 1, code, count]);
            }
        }
        if !frames.is_empty() {
            ensure!(
                self.keymap(Layer::Base)? == current.base && self.keymap(Layer::Fn)? == current.function,
                "宏引用的按键映射可能已变化，请刷新后再保存"
            );
        }
        bank.slots[index] = desired;
        self.commit(current.active_slot, &frames)?;
        let actual = read_slots(|prefix| self.transport.query(prefix))?;
        ensure!(actual.slots == bank.slots && actual.data == data, "宏写入后读回不一致");
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/macros.rs"]
mod tests;
