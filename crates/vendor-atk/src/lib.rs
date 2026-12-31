pub mod actuation;
pub mod keymap;
pub mod layout;
pub mod lighting;
pub mod macros;
mod params;
mod protocol;

use anyhow::{Result, ensure};
pub use params::{Params, Rollover};
use protocol::Transport;
pub use protocol::{Interface, inspect};

pub const MODEL: &str = "VELOTA NOTHING 68";

pub struct Keyboard {
    transport:          Transport,
    pub firmware:       String,
    pub slave_firmware: [String; 2],
}

impl Keyboard {
    pub fn open() -> Result<Self> {
        let transport = Transport::open()?;
        let response = transport.query(&[0x02, 0x96, 0])?;
        let version = |offset: usize| format!("{:X}.{:02X}", response[offset], response[offset + 1]);
        let firmware = version(5);
        ensure!(response[5..7] == [2, 0x12], "尚未验证 ATK 键盘固件 {firmware}");
        Ok(Self {
            transport,
            firmware,
            slave_firmware: [version(7), version(9)],
        })
    }
}
