use anyhow::{Result, bail, ensure};
use serde::Serialize;

use super::Keyboard;

#[derive(Debug, Serialize)]
pub struct Params {
    pub win_lock:      bool,
    pub anti_mistouch: bool,
    pub ai_match:      bool,
    pub nkro:          Rollover,
    pub nkro_active:   bool,
    pub polling_hz:    u16,
    pub sleep_minutes: Option<u8>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum Rollover {
    SixKeys,
    Auto,
    AllKeys,
}

impl Keyboard {
    pub fn active_slot(&self) -> Result<u8> {
        let index = self.transport.query(&[0x02, 0x96, 0x23])?[3];
        ensure!(index < 4, "板载配置索引异常 {index}");
        Ok(index + 1)
    }

    pub fn params(&self) -> Result<Params> {
        let features = self.transport.query(&[0x02, 0x96, 0x11])?;
        let read = |field| self.transport.query(&[0x02, 0x96, field]).map(|reply| reply[3]);
        decode(&features, read(0x1D)?, read(0x25)?, read(0x46)?, read(0x26)?)
    }
}

fn decode(features: &[u8; 384], anti_mistouch: u8, ai_match: u8, rate: u8, sleep: u8) -> Result<Params> {
    let nkro = match features[7] {
        0 => Rollover::SixKeys,
        1 => Rollover::Auto,
        2 => Rollover::AllKeys,
        value => bail!("无冲模式异常 {value}"),
    };
    let flag = |value, name| -> Result<bool> {
        ensure!(value <= 1, "{name} 状态异常 {value}");
        Ok(value == 1)
    };
    ensure!(rate < 4, "轮询率档位异常 {rate}");
    Ok(Params {
        win_lock: flag(features[6], "Win 键锁定")?,
        anti_mistouch: flag(anti_mistouch, "防误触")?,
        ai_match: !flag(ai_match, "AI Match")?,
        nkro,
        nkro_active: flag(features[8], "全键无冲")?,
        polling_hz: 8000 >> rate,
        sleep_minutes: (sleep != 0).then_some(sleep),
    })
}

#[cfg(test)]
#[path = "tests/params.rs"]
mod tests;
