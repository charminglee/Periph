use anyhow::{Result, bail, ensure};
use device_core::keyboard::KeyboardState;
pub use device_core::keyboard::{Params, Rollover};

use super::{Keyboard, protocol};

impl Keyboard {
    pub fn active_slot(&self) -> Result<u8> {
        let index = self.transport.query(&[0x02, 0x96, 0x23])?[3];
        ensure!(index < 4, "板载配置索引异常 {index}");
        Ok(index + 1)
    }

    pub fn params(&self) -> Result<Params> {
        self.read_params(&self.transport.query(&[0x02, 0x96, 0x11])?)
    }

    fn read_params(&self, features: &[u8; 384]) -> Result<Params> {
        let read = |field| self.transport.query(&[0x02, 0x96, field]).map(|reply| reply[3]);
        decode(features, read(0x1D)?, read(0x25)?, read(0x46)?, read(0x26)?)
    }

    pub(crate) fn set_params(&self, current: &KeyboardState, desired: Params) -> Result<()> {
        let mut features = self.transport.query(&[2, 0x96, 0x11])?;
        let old = self.read_params(&features)?;
        ensure!(old == current.params, "键盘参数已变化，请刷新后重试");
        ensure!(desired.nkro_active == old.nkro_active, "全键无冲实时状态只读");
        let mut frames = Vec::new();
        if desired.win_lock != old.win_lock || desired.nkro != old.nkro {
            // 前三个字段是其他开关，原样写回。偏移 8 为设备报告的实时状态。
            features[0] = 3;
            features[6] = u8::from(desired.win_lock);
            features[7] = match desired.nkro {
                Rollover::SixKeys => 0,
                Rollover::Auto => 1,
                Rollover::AllKeys => 2,
            };
            frames.push(features[..8].to_vec());
        }
        if desired.anti_mistouch != old.anti_mistouch {
            frames.push(vec![3, 0x96, 0x1D, u8::from(desired.anti_mistouch)]);
        }
        if desired.ai_match != old.ai_match {
            frames.push(vec![3, 0x96, 0x25, u8::from(!desired.ai_match)]);
        }
        if desired.sleep_minutes != old.sleep_minutes {
            ensure!(
                matches!(desired.sleep_minutes, None | Some(1 | 3 | 5 | 10 | 30)),
                "休眠仅支持 1/3/5/10/30 分钟或从不"
            );
            frames.push(vec![3, 0x96, 0x26, desired.sleep_minutes.unwrap_or(0)]);
        }
        let restart = desired.polling_hz != old.polling_hz;
        if restart {
            let index = match desired.polling_hz {
                8000 => 0,
                4000 => 1,
                2000 => 2,
                1000 => 3,
                _ => bail!("轮询率仅支持 1000/2000/4000/8000 Hz"),
            };
            frames.push(vec![3, 0x96, 0x46, index]);
        }
        self.commit(current.active_slot, &frames)?;
        verify(desired, protocol::after_write(self.params(), restart)?)
    }
}

pub(crate) fn verify(mut desired: Params, actual: Params) -> Result<()> {
    desired.nkro_active = actual.nkro_active;
    ensure!(actual == desired, "键盘参数写入后读回不一致");
    Ok(())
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
