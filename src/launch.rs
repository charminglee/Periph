use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use std::{env, io};

use anyhow::{Context, Result, bail, ensure};
use nyui_win32::instance::InstanceGuard;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    IShellBrowser,
    IShellDispatch2,
    IShellFolderViewDual,
    IShellWindows,
    SID_STopLevelBrowser,
    SVGIO_BACKGROUND,
    SWC_DESKTOP,
    SWFO_NEEDDISPATCH,
    ShellWindows,
};
use windows::core::{BSTR, HSTRING, Interface, PWSTR};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, SE_SID, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess,
    OpenMutexW,
    OpenProcessToken,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows_sys::Win32::UI::Shell::{
    IsUserAnAdmin,
    SEE_MASK_FLAG_NO_UI,
    SEE_MASK_NOASYNC,
    SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_sys::core::w;

use crate::{DEVICE_LOCK, single_instance};

pub(crate) fn user_sid() -> Result<String> {
    #[repr(C)]
    #[derive(Default)]
    struct User {
        info: TOKEN_USER,
        sid:  SE_SID,
    }

    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut user = User::default();
        let mut sid = null_mut();
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            (&raw mut user).cast(),
            size_of::<User>() as u32,
            &mut 0,
        ) == 0
            || ConvertSidToStringSidW(user.info.User.Sid, &mut sid) == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        let value = PWSTR(sid).to_string();
        LocalFree(sid.cast());
        Ok(value?)
    }
}

fn with_shell(action: impl FnOnce() -> Result<()>) -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()? };
    let result = action();
    unsafe { CoUninitialize() };
    result
}

pub fn agent() -> Result<()> {
    let Some(_launch) = single_instance("Local\\PeripheralCenter.Elevation")? else {
        return Ok(());
    };
    let name = HSTRING::from(DEVICE_LOCK);
    let device = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if !device.is_null() {
        unsafe { CloseHandle(device) };
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() != Some(ERROR_FILE_NOT_FOUND as i32) {
        return Err(error.into());
    }

    let path = env::current_exe()?.with_file_name("agent.exe");
    ensure!(path.is_file(), "缺少 agent.exe");
    let program = HSTRING::from(path.as_os_str());
    let args = HSTRING::from(format!("--elevated={}", user_sid()?));
    with_shell(|| {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("runas"),
            lpFile: program.as_ptr(),
            lpParameters: args.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        if unsafe { ShellExecuteExW(&mut info) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_CANCELLED as i32) {
                bail!("已取消后台管理员授权");
            }
            return Err(error).context("无法以管理员权限启动后台");
        }
        Ok(())
    })
}

fn authorize_agent(admin: bool, request: Option<&OsStr>, elevate: impl FnOnce() -> Result<()>) -> Result<bool> {
    if let Some(arg) = request {
        ensure!(admin, "后台未获得管理员权限");
        ensure!(
            arg == format!("--elevated={}", user_sid()?).as_str(),
            "请使用当前登录账户授权"
        );
    } else if !admin {
        // 登录自启和直接运行 agent.exe 都从普通权限进入，授权前不占用设备锁。
        elevate()?;
        return Ok(false);
    }
    Ok(true)
}

pub fn agent_instance() -> Result<Option<InstanceGuard>> {
    let admin = unsafe { IsUserAnAdmin() } != 0;
    if !authorize_agent(admin, env::args_os().nth(1).as_deref(), agent)? {
        return Ok(None);
    }
    single_instance(DEVICE_LOCK)
}

pub fn desktop() -> Result<()> {
    let path = env::current_exe()?.with_file_name("peripheral-center.exe");
    ensure!(path.is_file(), "缺少 peripheral-center.exe");
    let file = BSTR::from_wide(&path.as_os_str().encode_wide().collect::<Vec<_>>());
    // 交给当前桌面的资源管理器启动，避免窗口继承托盘后台的管理员权限。
    with_shell(|| unsafe {
        let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let empty = VARIANT::default();
        let desktop = shell.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let background: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let app: IShellDispatch2 = background.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        app.ShellExecute(&file, &empty, &empty, &empty, &empty)?;
        Ok(())
    })
    .context("无法通过资源管理器打开外设中心")
}

#[cfg(test)]
#[path = "tests/launch.rs"]
mod tests;
