use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use serde::Serialize;

use super::Keyboard;
use crate::layout::{COLS, KEYS, ROWS};

const MATRIX_LEN: usize = ROWS * COLS;

#[derive(Debug, Serialize)]
pub struct Actuation {
    pub top_deadzone_um: u16,
    pub bottom_deadzone_um: u16,
    pub travel: Limits,
    pub rt: Limits,
    pub keys: BTreeMap<&'static str, KeyActuation>,
}

#[derive(Debug, Serialize)]
pub struct Limits {
    pub min_um:  u16,
    pub max_um:  u16,
    pub step_um: u16,
}

#[derive(Debug, Serialize)]
pub struct KeyActuation {
    pub travel_um: u16,
    pub rt:        bool,
    pub down_um:   u16,
    pub up_um:     u16,
}

impl Keyboard {
    pub fn actuation(&self) -> Result<Actuation> {
        let limits = self.transport.query(&[0x02, 0x96, 0x24])?;
        let deadzone = self.transport.query(&[0x02, 0x96, 0x0B])?;
        let travel = read_matrix(0x0D, 12, |request| self.transport.query(request))?;
        let rt = read_matrix(0x0E, 4, |request| self.transport.query(request))?;
        decode(&limits, &deadzone, &travel, &rt)
    }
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
            key.name,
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
    Ok(Actuation {
        top_deadzone_um: u16::from_be_bytes([deadzone[3], deadzone[4]]),
        bottom_deadzone_um: u16::from_be_bytes([deadzone[5], deadzone[6]]),
        travel: range(3),
        rt: range(9),
        keys,
    })
}

#[cfg(test)]
#[path = "tests/actuation.rs"]
mod tests;
