use std::cell::RefCell;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use nyui::windows_shell::tray::window_hwnd;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{RI_KEY_BREAK, RI_KEY_E0, RI_KEY_E1, RIM_INPUT, WM_INPUT};

use super::*;

pub(super) const NUMPAD_ENTER: u16 = 0x100 + VK_RETURN;

struct KeyEvent {
    key:  u16,
    down: bool,
    time: Instant,
}

thread_local! {
    static EVENTS: RefCell<Option<async_channel::Sender<KeyEvent>>> = const { RefCell::new(None) };
}

pub(super) struct KeyInput {
    hwnd:    HWND,
    _reader: Task<()>,
    _clock:  Task<()>,
}

impl KeyInput {
    pub(super) fn start(window: &mut Window, cx: &mut Context<Periph>) -> Option<Self> {
        let hwnd = window_hwnd(window)? as HWND;
        let device = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage:     6,
            dwFlags:     0,
            hwndTarget:  hwnd,
        };
        // 仅订阅当前前台窗口的键盘消息，保留系统快捷键和 GPUI 的正常分发。
        unsafe {
            if SetWindowSubclass(hwnd, Some(on_input), 0, 0) == 0
                || RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0
            {
                RemoveWindowSubclass(hwnd, Some(on_input), 0);
                nyui::show_toast(window, cx, || {
                    Toast::new(
                        "key-input-error",
                        ToastKind::Error,
                        "无法接收键盘输入，请重新进入测试页",
                    )
                });
                return None;
            }
        }
        let (tx, rx) = async_channel::unbounded();
        EVENTS.set(Some(tx));
        let reader = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update_in(cx, |ui, window, cx| {
                        if window.is_window_active()
                            && !ui.devices_open
                            && !nyui::has_dialog(window, cx)
                            && ui.key_tester.key(event.key, event.down, event.time)
                        {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let clock = cx.spawn(async move |this, cx| {
            let mut previous = false;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this
                    .update(cx, |ui, cx| {
                        let ticking = ui.key_tester.ticking();
                        if previous || ticking {
                            cx.notify();
                        }
                        previous = ticking;
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Some(Self {
            hwnd,
            _reader: reader,
            _clock: clock,
        })
    }
}

impl Drop for KeyInput {
    fn drop(&mut self) {
        EVENTS.set(None);
        let device = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage:     6,
            dwFlags:     RIDEV_REMOVE,
            hwndTarget:  null_mut(),
        };
        unsafe {
            RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32);
            RemoveWindowSubclass(self.hwnd, Some(on_input), 0);
        }
    }
}

unsafe extern "system" fn on_input(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if msg == WM_INPUT && w == RIM_INPUT as usize {
            let mut input = RAWINPUT::default();
            let mut size = size_of::<RAWINPUT>() as u32;
            if GetRawInputData(
                l as _,
                RID_INPUT,
                (&raw mut input).cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            ) != u32::MAX
                && input.header.dwType == RIM_TYPEKEYBOARD
                && let Some(event) = decode(input.data.keyboard)
            {
                EVENTS.with_borrow(|sender| {
                    if let Some(sender) = sender {
                        let _ = sender.try_send(event);
                    }
                });
            }
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

fn decode(input: RAWKEYBOARD) -> Option<KeyEvent> {
    let flags = u32::from(input.Flags);
    let extended = flags & RI_KEY_E0 != 0;
    let key = match input.VKey {
        0 | 0xFF.. => return None,
        VK_SHIFT if extended => return None,
        VK_SHIFT if input.MakeCode == 0x36 => VK_RSHIFT,
        VK_SHIFT => VK_LSHIFT,
        VK_CONTROL if flags & RI_KEY_E1 != 0 => return None,
        VK_CONTROL if extended => VK_RCONTROL,
        VK_CONTROL => VK_LCONTROL,
        VK_MENU if extended => VK_RMENU,
        VK_MENU => VK_LMENU,
        VK_RETURN if extended => NUMPAD_ENTER,
        VK_INSERT if !extended => VK_NUMPAD0,
        VK_END if !extended => VK_NUMPAD1,
        VK_DOWN if !extended => VK_NUMPAD2,
        VK_NEXT if !extended => VK_NUMPAD3,
        VK_LEFT if !extended => VK_NUMPAD4,
        VK_CLEAR if !extended => VK_NUMPAD5,
        VK_RIGHT if !extended => VK_NUMPAD6,
        VK_HOME if !extended => VK_NUMPAD7,
        VK_UP if !extended => VK_NUMPAD8,
        VK_PRIOR if !extended => VK_NUMPAD9,
        VK_DELETE if !extended => VK_DECIMAL,
        key => key,
    };
    Some(KeyEvent {
        key,
        down: flags & RI_KEY_BREAK == 0,
        time: Instant::now(),
    })
}

#[cfg(test)]
#[path = "../tests/desktop/key_input.rs"]
mod tests;
