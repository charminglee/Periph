use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use device_core::keyboard::KeyboardState;
pub use device_core::keyboard::{Actuation, KeyActuation, Limits};

use super::Keyboard;
use crate::layout::{COLS, KEYS, ROWS};

const MATRIX_LEN: usize = ROWS * COLS;

struct Matrices {
    travel: [[u8; 2]; MATRIX_LEN],
    rt:     [[u8; 5]; MATRIX_LEN],
}

impl Keyboard {
    pub fn actuation(&self) -> Result<Actuation> {
        Ok(self.read_actuation()?.0)
    }

    fn read_actuation(&self) -> Result<(Actuation, Matrices)> {
        let limits = self.transport.query(&[0x02, 0x96, 0x24])?;
        let deadzone = self.transport.query(&[0x02, 0x96, 0x0B])?;
        let travel = read_matrix(0x0D, 12, |request| self.transport.query(request))?;
        let rt = read_matrix(0x0E, 4, |request| self.transport.query(request))?;
        let settings = decode(&limits, &deadzone, &travel, &rt)?;
        Ok((settings, Matrices { travel, rt }))
    }

    pub(crate) fn set_actuation(&self, current: &KeyboardState, desired: Option<&Actuation>) -> Result<()> {
        let (old, mut matrices) = self.read_actuation()?;
        ensure!(old == current.actuation, "触发设置已变化，请刷新后重试");
        let reset;
        let desired = match desired {
            Some(data) => data,
            None => {
                reset = Actuation {
                    travel: old.travel,
                    rt: old.rt,
                    top_deadzone_um: 160,
                    bottom_deadzone_um: 160,
                    keys: KEYS
                        .iter()
                        .map(|key| {
                            (
                                key.name.to_owned(),
                                KeyActuation {
                                    travel_um: 1500,
                                    rt:        false,
                                    up_um:     500,
                                    down_um:   500,
                                },
                            )
                        })
                        .collect(),
                };
                &reset
            },
        };
        let frames = matrices.encode(&old, desired)?;
        self.commit(current.active_slot, &frames)?;
        let (actual, readback) = self.read_actuation()?;
        ensure!(
            actual == *desired && readback.travel == matrices.travel && readback.rt == matrices.rt,
            "触发设置写入后读回不一致"
        );
        Ok(())
    }
}

impl Matrices {
    fn encode(&mut self, old: &Actuation, desired: &Actuation) -> Result<Vec<Vec<u8>>> {
        ensure!(
            old.rt == desired.rt && old.travel == desired.travel,
            "设备行程范围不可修改"
        );
        ensure!(desired.keys.len() == KEYS.len(), "请提供完整的 68 键触发设置");
        let top = desired.top_deadzone_um;
        let bottom = desired.bottom_deadzone_um;
        ensure!(
            old.rt.step_um > 0
                && [top, bottom]
                    .iter()
                    .all(|n| *n <= 1000 && n.is_multiple_of(old.rt.step_um)),
            "顶部和底部死区应在 0～1000 微米并符合 RT 步长"
        );
        let end = old.travel.max_um.checked_sub(bottom).context("底部死区超出行程")?;
        let valid = |value: u16, limits: Limits| {
            limits.step_um > 0
                && (limits.min_um..=limits.max_um).contains(&value)
                && (value - limits.min_um).is_multiple_of(limits.step_um)
        };
        let mut write_travel = false;
        let mut write_rt = false;
        // 固件只接受整块矩阵，保留没有物理按键的七条记录及未改动的轴值。
        for key in &KEYS {
            let index = key.row * COLS + key.col;
            let value = desired
                .keys
                .get(key.name)
                .with_context(|| format!("缺少按键 {}", key.name))?;
            ensure!(
                valid(value.travel_um, old.travel) && (top..=end).contains(&value.travel_um),
                "{} 触发点超出范围、位于死区或不符合步长",
                key.name
            );
            ensure!(
                valid(value.up_um, old.rt) && valid(value.down_um, old.rt),
                "{} 的 RT 不符合范围或步长",
                key.name
            );
            let travel = value.travel_um.to_be_bytes();
            let [up_hi, up_lo] = value.up_um.to_be_bytes();
            let [down_hi, down_lo] = value.down_um.to_be_bytes();
            let rt = [u8::from(value.rt), up_hi, up_lo, down_hi, down_lo];
            write_travel |= self.travel[index] != travel;
            write_rt |= self.rt[index] != rt;
            self.travel[index] = travel;
            self.rt[index] = rt;
        }
        let mut frames = Vec::new();
        if write_travel {
            frames.extend(matrix_frames(0x0D, 11, &self.travel));
        }
        if write_rt {
            frames.extend(matrix_frames(0x0E, 4, &self.rt));
        }
        if top != old.top_deadzone_um || bottom != old.bottom_deadzone_um {
            let [a, b] = top.to_be_bytes();
            let [c, d] = bottom.to_be_bytes();
            frames.push(vec![3, 0x96, 0x0B, a, b, c, d]);
        }
        Ok(frames)
    }
}

fn matrix_frames<const WIDTH: usize>(command: u8, count: usize, matrix: &[[u8; WIDTH]; MATRIX_LEN]) -> Vec<Vec<u8>> {
    // 写入与读取的分片容量不同，尾包也声明满额，余下字节由 HID 层补零。
    matrix
        .chunks(count)
        .enumerate()
        .map(|(index, chunk)| {
            let offset = index * count;
            let flag = if offset == 0 {
                1
            } else if offset + count >= MATRIX_LEN {
                2
            } else {
                0
            };
            let mut frame = vec![3, 0x96, command, 0, 0, 0, offset as u8, count as u8, flag];
            frame.extend_from_slice(chunk.as_flattened());
            frame
        })
        .collect()
}

fn read_matrix<const WIDTH: usize>(
    command: u8,
    count: usize,
    mut query: impl FnMut(&[u8]) -> Result<[u8; 384]>,
) -> Result<[[u8; WIDTH]; MATRIX_LEN]> {
    let mut matrix = [[0; WIDTH]; MATRIX_LEN];
    // 偏移和长度均以键为单位。尾包仍请求完整一组，只保留矩阵内的记录。
    for (index, chunk) in matrix.chunks_mut(count).enumerate() {
        let request = [0x02, 0x96, command, 0, 0, 0, (index * count) as u8, count as u8];
        let packet = query(&request)?;
        let data = chunk.as_flattened_mut();
        data.copy_from_slice(&packet[8..8 + data.len()]);
    }
    Ok(matrix)
}

fn decode(
    limits: &[u8; 384],
    deadzone: &[u8; 384],
    travel: &[[u8; 2]; MATRIX_LEN],
    rt: &[[u8; 5]; MATRIX_LEN],
) -> Result<Actuation> {
    let mut keys = BTreeMap::new();
    for key in &KEYS {
        let index = key.row * COLS + key.col;
        let [enabled, up_hi, up_lo, down_hi, down_lo] = rt[index];
        ensure!(enabled <= 1, "{} 的 RT 开关值无效 ({enabled})", key.name);
        keys.insert(
            key.name.to_owned(),
            KeyActuation {
                travel_um: u16::from_be_bytes(travel[index]),
                rt:        enabled == 1,
                down_um:   u16::from_be_bytes([down_hi, down_lo]),
                up_um:     u16::from_be_bytes([up_hi, up_lo]),
            },
        );
    }
    let range = |offset: usize| Limits {
        max_um:  u16::from_be_bytes([limits[offset], limits[offset + 1]]),
        min_um:  u16::from_be_bytes([limits[offset + 2], limits[offset + 3]]),
        step_um: u16::from_be_bytes([limits[offset + 4], limits[offset + 5]]),
    };
    let travel = range(3);
    let rt = range(9);
    for limits in [travel, rt] {
        ensure!(
            limits.max_um > limits.min_um && limits.step_um > 0 && limits.step_um <= limits.max_um - limits.min_um,
            "设备报告的行程范围或步长无效"
        );
    }
    let top_deadzone_um = u16::from_be_bytes([deadzone[3], deadzone[4]]);
    let bottom_deadzone_um = u16::from_be_bytes([deadzone[5], deadzone[6]]);
    ensure!(
        top_deadzone_um <= 1000
            && bottom_deadzone_um <= 1000
            && travel
                .max_um
                .checked_sub(bottom_deadzone_um)
                .is_some_and(|end| top_deadzone_um.max(travel.min_um) <= end),
        "设备报告的死区范围无效"
    );
    Ok(Actuation {
        top_deadzone_um,
        bottom_deadzone_um,
        travel,
        rt,
        keys,
    })
}

#[cfg(test)]
#[path = "tests/actuation.rs"]
mod tests;
