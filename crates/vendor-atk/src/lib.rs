pub mod actuation;
pub mod keymap;
pub mod layout;
pub mod lighting;
pub mod macros;
mod params;
mod protocol;

use anyhow::{Context, Result, bail, ensure};
use device_core::keyboard::{KeyboardCommand, KeyboardState};
pub use params::{Params, Rollover};
use protocol::Transport;
pub use protocol::{Interface, WriteInterrupted, inspect};

pub const MODEL: &str = "VELOTA NOTHING 68";

pub struct RestartTarget {
    slot:   u8,
    params: Option<Params>,
}

impl RestartTarget {
    pub fn for_command(current: &KeyboardState, command: &KeyboardCommand) -> Option<Self> {
        match command {
            KeyboardCommand::SelectSlot(slot) if *slot != current.active_slot => Some(Self {
                slot:   *slot,
                params: None,
            }),
            KeyboardCommand::SetParams(params) if params.polling_hz != current.params.polling_hz => Some(Self {
                slot:   current.active_slot,
                params: Some(*params),
            }),
            _ => None,
        }
    }

    pub fn verify(&self, actual: &KeyboardState) -> Result<()> {
        ensure!(
            actual.active_slot == self.slot,
            "键盘重连后板载配置不一致，请确认当前配置"
        );
        if let Some(expected) = self.params {
            params::verify(expected, actual.params)?;
        }
        Ok(())
    }
}

pub struct Keyboard {
    transport:          Transport,
    pub firmware:       String,
    pub slave_firmware: [String; 2],
}

impl Keyboard {
    pub fn open() -> Result<Self> {
        Self::connect()?.context("未检测到 VELOTA NOTHING 68")
    }

    pub fn connect() -> Result<Option<Self>> {
        let Some(transport) = Transport::open()? else {
            return Ok(None);
        };
        let response = transport.query(&[0x02, 0x96, 0])?;
        let version = |offset: usize| format!("{:X}.{:02X}", response[offset], response[offset + 1]);
        let firmware = version(5);
        ensure!(response[5..7] == [2, 0x12], "尚未验证 ATK 键盘固件 {firmware}");
        Ok(Some(Self {
            transport,
            firmware,
            slave_firmware: [version(7), version(9)],
        }))
    }
}

pub fn matches_input(path: &str) -> bool {
    path.split(['#', '\\']).any(|part| {
        let mut fields = part.split('&');
        fields
            .next()
            .is_some_and(|field| field.eq_ignore_ascii_case("VID_373B"))
            && fields
                .next()
                .is_some_and(|field| field.eq_ignore_ascii_case("PID_12AE"))
    })
}

impl Keyboard {
    pub fn apply(&self, current: &KeyboardState, command: &KeyboardCommand) -> Result<()> {
        use KeyboardCommand::*;

        ensure!(
            self.active_slot()? == current.active_slot,
            "键盘活动槽已切换，请刷新后重试"
        );
        let mut slot = current.active_slot;
        match command {
            SelectSlot(target) => {
                ensure!((1..=4).contains(target), "板载槽应为 1～4");
                if slot != *target {
                    self.commit(slot, &[vec![3, 0x96, 0x23, *target - 1]])?;
                    slot = *target;
                }
            },
            SetParams(params) => self.set_params(current, *params)?,
            SetLight { zone, light } => self.set_light(current, *zone, light)?,
            SetCustomKeyColors(colors) => self.set_colors(current, colors)?,
            SetActuation(data) => self.set_actuation(current, Some(data))?,
            ResetActuation => self.set_actuation(current, None)?,
            SetKeyBinding { layer, key, raw } => self.set_keymap(current, *layer, Some(key), Some(*raw))?,
            ResetKeyBinding { layer, key } => self.set_keymap(current, *layer, Some(key), None)?,
            ResetKeymapLayer(layer) => self.set_keymap(current, *layer, None, None)?,
            SaveMacro {
                slot,
                mode,
                count,
                sequence,
                ..
            } => self.save_macro(current, *slot, *mode, *count, sequence)?,
            _ => bail!("此命令不属于已验证的 ATK 写入操作"),
        }
        let restart = RestartTarget::for_command(current, command).is_some();
        ensure!(
            protocol::after_write(self.active_slot(), restart)? == slot,
            "写入后键盘活动槽不一致，请刷新"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests;
