use std::collections::BTreeMap;

use anyhow::{Context, Result};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::{HRESULT, w};
use windows_sys::Win32::Foundation::LPARAM;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::process_path;

pub struct RunningProgram {
    pub path:   String,
    pub titles: Vec<String>,
}

pub fn running() -> Result<Vec<RunningProgram>> {
    type Programs = BTreeMap<String, RunningProgram>;
    unsafe extern "system" fn collect(hwnd: windows_sys::Win32::Foundation::HWND, data: LPARAM) -> i32 {
        let mut pid = 0;
        let mut title = [0u16; 1024];
        let len = unsafe {
            let mut cloaked = 0u32;
            if IsWindowVisible(hwnd) == 0 || GetWindowThreadProcessId(hwnd, &mut pid) == 0 {
                return 1;
            }
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                return 1;
            }
            GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32)
        };
        if len > 0
            && let Some(path) = process_path(pid)
        {
            let programs = unsafe { &mut *(data as *mut Programs) };
            let program = programs.entry(path.to_lowercase()).or_insert_with(|| RunningProgram {
                path,
                titles: Vec::new(),
            });
            program.titles.push(String::from_utf16_lossy(&title[..len as usize]));
        }
        1
    }
    let mut programs = Programs::new();
    if unsafe { EnumWindows(Some(collect), (&raw mut programs) as LPARAM) } == 0 {
        return Err(std::io::Error::last_os_error()).context("无法读取运行中的窗口");
    }
    let mut programs: Vec<_> = programs.into_values().collect();
    programs.sort_by_cached_key(|p| p.path.rsplit('\\').next().unwrap_or_default().to_lowercase());
    Ok(programs)
}

pub enum FileKind {
    Programs,
    Image,
}

pub fn pick(owner: isize, kind: FileKind) -> Result<Vec<String>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let mut options = dialog.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM;
            let (title, label, pattern) = match kind {
                FileKind::Programs => {
                    options |= FOS_ALLOWMULTISELECT;
                    (w!("选择要关联的程序"), w!("可执行文件 (*.exe)"), w!("*.exe"))
                },
                FileKind::Image => (
                    w!("选择设备外观图"),
                    w!("图片文件 (PNG、JPEG、WebP)"),
                    w!("*.png;*.jpg;*.jpeg;*.webp"),
                ),
            };
            dialog.SetOptions(options)?;
            dialog.SetTitle(title)?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: label,
                pszSpec: pattern,
            }])?;
            if let Err(error) = dialog.Show(Some(HWND(owner as _))) {
                if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                    return Ok(Vec::new());
                }
                return Err(error.into());
            }
            let files = dialog.GetResults()?;
            let mut paths = Vec::new();
            for index in 0..files.GetCount()? {
                let name = files.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = name.to_string();
                CoTaskMemFree(Some(name.0.cast()));
                paths.push(path?);
            }
            Ok(paths)
        })();
        CoUninitialize();
        result
    }
}
