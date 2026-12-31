pub mod ipc;
pub mod launch;
pub mod platform;
pub mod theme;
pub mod worker;

use anyhow::Result;
use nyui_win32::instance::{InstanceAcquire, InstanceGuard, acquire_single_instance};

pub const DEVICE_LOCK: &str = "Local\\Periph.Device";

pub fn single_instance(name: &str) -> Result<Option<InstanceGuard>> {
    Ok(match acquire_single_instance(name)? {
        InstanceAcquire::Primary(guard) => Some(guard),
        _ => None,
    })
}

#[cfg(test)]
#[path = "tests/keyboard.rs"]
mod keyboard_sample;
