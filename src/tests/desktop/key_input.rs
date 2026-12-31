use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::RAWKEYBOARD;
use windows_sys::Win32::UI::WindowsAndMessaging::{RI_KEY_BREAK, RI_KEY_E0, RI_KEY_E1};

use super::decode;

fn raw(vk: u16, scan: u16, flags: u32) -> RAWKEYBOARD {
    RAWKEYBOARD {
        VKey: vk,
        MakeCode: scan,
        Flags: flags as u16,
        ..Default::default()
    }
}

#[test]
fn decodes_both_sides_and_ignores_synthetic_prefixes() {
    for (vk, scan, flags, expected) in [
        (VK_SHIFT, 0x2A, 0, VK_LSHIFT),
        (VK_SHIFT, 0x36, 0, VK_RSHIFT),
        (VK_CONTROL, 0x1D, 0, VK_LCONTROL),
        (VK_CONTROL, 0x1D, RI_KEY_E0, VK_RCONTROL),
        (VK_MENU, 0x38, 0, VK_LMENU),
        (VK_MENU, 0x38, RI_KEY_E0, VK_RMENU),
        (VK_SNAPSHOT, 0x37, RI_KEY_E0, VK_SNAPSHOT),
        (VK_PAUSE, 0x45, RI_KEY_E1, VK_PAUSE),
    ] {
        let down = decode(raw(vk, scan, flags)).unwrap();
        let up = decode(raw(vk, scan, flags | RI_KEY_BREAK)).unwrap();
        assert!(down.down && !up.down);
        assert_eq!((down.key, up.key), (expected, expected));
    }
    assert!(decode(raw(VK_SHIFT, 0x2A, RI_KEY_E0)).is_none());
    assert!(decode(raw(VK_CONTROL, 0x1D, RI_KEY_E1)).is_none());
    assert!(decode(raw(0xFF, 0xFF, 0)).is_none());
}

#[test]
fn numpad_identity_survives_num_lock_and_distinguishes_enter() {
    let nav = [
        VK_INSERT, VK_END, VK_DOWN, VK_NEXT, VK_LEFT, VK_CLEAR, VK_RIGHT, VK_HOME, VK_UP, VK_PRIOR,
    ];
    for (i, key) in nav.into_iter().enumerate() {
        assert_eq!(decode(raw(key, 0, RI_KEY_E0)).unwrap().key, key);
        let digit = VK_NUMPAD0 + i as u16;
        assert_eq!(decode(raw(key, 0, 0)).unwrap().key, digit);
        assert_eq!(decode(raw(digit, 0, 0)).unwrap().key, digit);
    }
    assert_eq!(decode(raw(VK_DELETE, 0x53, 0)).unwrap().key, VK_DECIMAL);
    assert_eq!(decode(raw(VK_DELETE, 0x53, RI_KEY_E0)).unwrap().key, VK_DELETE);
    assert_eq!(decode(raw(VK_RETURN, 0x1C, 0)).unwrap().key, VK_RETURN);
    assert_eq!(decode(raw(VK_RETURN, 0x1C, RI_KEY_E0)).unwrap().key, 0x100 + VK_RETURN);
}
