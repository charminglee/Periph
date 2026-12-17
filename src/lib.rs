pub mod ipc;
pub mod platform;
pub mod worker;

use anyhow::{Context, Result};
use std::{
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    System::Threading::CreateMutexW,
};

pub const DEVICE_LOCK: &str = "Local\\PeripheralCenter.Device";

pub fn single_instance(name: &str) -> Result<Option<OwnedHandle>> {
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        let error = GetLastError();
        if handle.is_null() {
            return Err(std::io::Error::from_raw_os_error(error as i32).into());
        }
        let handle = OwnedHandle::from_raw_handle(handle);
        Ok((error != ERROR_ALREADY_EXISTS).then_some(handle))
    }
}

pub fn launch(program: &str) -> Result<()> {
    let path = std::env::current_exe()?.with_file_name(program);
    std::process::Command::new(&path)
        .spawn()
        .with_context(|| format!("无法启动 {}", path.display()))?;
    Ok(())
}
