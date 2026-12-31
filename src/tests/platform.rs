use super::*;

static INPUT: Mutex<()> = Mutex::new(());

#[test]
fn macro_steps_map_to_keyboard_mouse_and_signed_wheel_events_without_sending() {
    let right_ctrl = Input::Key(0xE4);
    let press = macro_event(Step::Down(right_ctrl)).unwrap();
    let release = macro_event(Step::Up(right_ctrl)).unwrap();
    assert_eq!(press.r#type, INPUT_KEYBOARD);
    let press = unsafe { press.Anonymous.ki };
    assert_eq!((press.wVk, press.dwFlags), (VK_RCONTROL, KEYEVENTF_EXTENDEDKEY));
    assert_eq!(
        unsafe { release.Anonymous.ki.dwFlags },
        KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
    );
    for (id, down, up, data) in [
        (1, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        (2, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        (3, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        (4, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1),
        (5, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2),
    ] {
        for (step, flags) in [(Step::Down(Input::Mouse(id)), down), (Step::Up(Input::Mouse(id)), up)] {
            let event = macro_event(step).unwrap();
            assert_eq!(event.r#type, INPUT_MOUSE);
            let mouse = unsafe { event.Anonymous.mi };
            assert_eq!((mouse.dwFlags, mouse.mouseData), (flags, u32::from(data)));
        }
    }
    let wheel = macro_event(Step::Wheel(-1)).unwrap();
    assert_eq!(unsafe { wheel.Anonymous.mi.mouseData } as i32, -120);
    assert!(macro_event(Step::Down(Input::Key(102))).is_err());
}

#[test]
fn only_real_input_resets_idle_and_only_presses_trigger_lights() {
    let _guard = INPUT.lock().unwrap();
    LAST_INPUT.store(1, Relaxed);
    LAST_BUTTON.store(0, Relaxed);
    record_mouse_input(1, 0, 0, 0);
    assert_eq!(LAST_INPUT.load(Relaxed), 1);
    record_mouse_input(1, 0, 0, RI_MOUSE_WHEEL);
    assert_ne!(LAST_INPUT.load(Relaxed), 1);
    record_mouse_input(1, 1, 0, 0);

    assert!(!input_blocks_switch(1000, |_| false));
    record_mouse_input(1, 0, 0, RI_MOUSE_LEFT_BUTTON_UP);

    assert_ne!(LAST_BUTTON.load(Relaxed), 0);
    assert!(!CLICKED.load(Relaxed));
    for (button, key) in [
        (RI_MOUSE_LEFT_BUTTON_DOWN, VK_LBUTTON),
        (RI_MOUSE_MIDDLE_BUTTON_DOWN, VK_MBUTTON),
        (RI_MOUSE_RIGHT_BUTTON_DOWN, VK_RBUTTON),
        (RI_MOUSE_BUTTON_4_DOWN, VK_XBUTTON1),
        (RI_MOUSE_BUTTON_5_DOWN, VK_XBUTTON2),
    ] {
        LAST_BUTTON.store(0, Relaxed);
        record_mouse_input(1, 0, 0, button);
        assert_ne!(LAST_BUTTON.load(Relaxed), 0);
        assert!(CLICKED.swap(false, Relaxed));
        let later = LAST_BUTTON.load(Relaxed) + 5000;
        assert!(input_blocks_switch(later, |_| false), "长按不能因超过静默期被当成松开");
        assert!(receiver_key_down(key));
        record_mouse_input(1, 0, 0, button << 1);
        assert!(!receiver_key_down(key));
        assert!(!CLICKED.load(Relaxed));
        let released = LAST_BUTTON.load(Relaxed);
        assert!(input_blocks_switch(released + 79, |_| false));
        assert!(!input_blocks_switch(released + 80, |_| false));
    }
    LAST_BUTTON.store(0, Relaxed);
    LAST_INPUT.store(0, Relaxed);
}

#[test]
fn receiver_repeats_and_overlapping_outputs_wait_for_their_own_release() {
    let _guard = INPUT.lock().unwrap();
    let esc = RAWKEYBOARD {
        VKey: VK_ESCAPE,
        ..Default::default()
    };
    for _ in 0..5 {
        record_keyboard_input(2, esc);
    }
    assert!(receiver_key_down(VK_ESCAPE));
    assert!(!CLICKED.load(Relaxed));

    record_mouse_input(1, 0, 0, RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_BUTTON_5_DOWN);
    assert!(CLICKED.swap(false, Relaxed));
    record_keyboard_input(
        2,
        RAWKEYBOARD {
            Flags: RI_KEY_BREAK as u16,
            ..esc
        },
    );
    assert!(!receiver_key_down(VK_ESCAPE));
    record_mouse_input(1, 0, 0, RI_MOUSE_BUTTON_5_UP);
    LAST_BUTTON.store(1, Relaxed);
    assert!(receiver_key_down(VK_RBUTTON));
    assert!(!receiver_key_down(VK_XBUTTON2));
    assert!(input_blocks_switch(1000, |_| false));
    record_mouse_input(1, 0, 0, RI_MOUSE_RIGHT_BUTTON_UP);
    assert_ne!(LAST_BUTTON.load(Relaxed), 1);
    LAST_BUTTON.store(0, Relaxed);
    assert!(!input_blocks_switch(1000, |_| false));
    assert!(!CLICKED.load(Relaxed));
    LAST_INPUT.store(0, Relaxed);
}

#[test]
fn removing_a_receiver_interface_only_clears_its_own_held_keys() {
    let _guard = INPUT.lock().unwrap();
    RECEIVER_INPUTS.with_borrow_mut(|devices| devices.extend([1, 2]));
    record_keyboard_input(
        2,
        RAWKEYBOARD {
            VKey: VK_CONTROL,
            Flags: RI_KEY_E0 as u16,
            ..Default::default()
        },
    );
    record_mouse_input(1, 0, 0, RI_MOUSE_RIGHT_BUTTON_DOWN);
    assert!(CLICKED.swap(false, Relaxed));
    assert!(std::ptr::eq(track_device(1 as HANDLE, false).unwrap(), &MOUSE_TOPOLOGY));
    assert!(!receiver_key_down(VK_RBUTTON));
    assert!(receiver_key_down(VK_RCONTROL));
    assert!(std::ptr::eq(track_device(2 as HANDLE, false).unwrap(), &MOUSE_TOPOLOGY));
    assert!(!receiver_key_down(VK_RCONTROL));
    LAST_BUTTON.store(0, Relaxed);
    assert!(!input_blocks_switch(1000, |_| false));
    LAST_INPUT.store(0, Relaxed);
}

#[test]
fn unplugging_keyboard_only_updates_keyboard_topology() {
    let _guard = INPUT.lock().unwrap();
    KEYBOARD_INPUTS.with_borrow_mut(|devices| devices.push(42));
    assert!(track_device(42 as HANDLE, true).is_none());
    assert!(std::ptr::eq(
        track_device(42 as HANDLE, false).unwrap(),
        &KEYBOARD_TOPOLOGY
    ));
    assert!(track_device(42 as HANDLE, false).is_none());
    assert!(RECEIVER_INPUTS.with_borrow(|m| !m.contains(&42)));
}

#[test]
fn wireless_disconnect_clears_held_keys_even_when_the_receiver_stays_connected() {
    let _guard = INPUT.lock().unwrap();
    record_button_input(1, VK_XBUTTON1, false, true);
    record_button_input(2, VK_ESCAPE, false, true);
    let later = LAST_BUTTON.load(Relaxed) + 1000;
    assert!(input_blocks_switch(later, |_| false));
    clear_receiver_keys();
    assert!(!input_blocks_switch(later, |_| false));
    LAST_BUTTON.store(0, Relaxed);
}

#[test]
fn windows_and_task_switcher_keys_defer_remapping_even_without_a_mouse_click() {
    let _guard = INPUT.lock().unwrap();
    for key in [VK_LWIN, VK_RWIN, VK_MENU, VK_TAB] {
        assert!(input_blocks_switch(1000, |vk| vk == key));
    }
    assert!(!input_blocks_switch(1000, |vk| vk == VK_A));
}

#[test]
fn switch_sends_only_mouse_ups_including_left_drag_and_both_side_buttons() {
    let _guard = INPUT.lock().unwrap();
    let flags = RI_MOUSE_LEFT_BUTTON_DOWN
        | RI_MOUSE_RIGHT_BUTTON_DOWN
        | RI_MOUSE_MIDDLE_BUTTON_DOWN
        | RI_MOUSE_BUTTON_4_DOWN
        | RI_MOUSE_BUTTON_5_DOWN;
    record_mouse_input(1, 0, 0, flags);
    assert!(CLICKED.swap(false, Relaxed));
    let mut reports = Vec::new();
    release_pressed(|events| {
        reports.extend_from_slice(events);
        events.len()
    })
    .unwrap();
    let mouse: Vec<_> = reports
        .iter()
        .map(|event| {
            assert_eq!(event.r#type, INPUT_MOUSE);
            let data = unsafe { event.Anonymous.mi };
            assert_eq!((data.dx, data.dy), (0, 0));
            (data.dwFlags, data.mouseData)
        })
        .collect();
    assert_eq!(
        mouse,
        [
            (MOUSEEVENTF_LEFTUP, 0),
            (MOUSEEVENTF_RIGHTUP, 0),
            (MOUSEEVENTF_MIDDLEUP, 0),
            (MOUSEEVENTF_XUP, u32::from(XBUTTON1)),
            (MOUSEEVENTF_XUP, u32::from(XBUTTON2)),
        ]
    );
    release_pressed(|_| unreachable!()).unwrap();
    record_mouse_input(1, 0, 0, RI_MOUSE_LEFT_BUTTON_UP);
    release_pressed(|_| unreachable!()).unwrap();
    assert!(!CLICKED.load(Relaxed));
    LAST_BUTTON.store(0, Relaxed);
    LAST_INPUT.store(0, Relaxed);
}

#[test]
fn switch_releases_repeated_mapped_key_once_before_its_extended_modifier() {
    let _guard = INPUT.lock().unwrap();
    for (key, flags) in [
        (VK_CONTROL, RI_KEY_E0),
        (VK_ESCAPE, 0),
        (VK_ESCAPE, 0),
        (VK_M, 0),
        (VK_M, RI_KEY_BREAK),
    ] {
        record_keyboard_input(
            2,
            RAWKEYBOARD {
                VKey: key,
                Flags: flags as u16,
                ..Default::default()
            },
        );
    }
    let mut reports = Vec::new();
    release_pressed(|events| {
        reports.extend_from_slice(events);
        events.len()
    })
    .unwrap();
    let keys: Vec<_> = reports
        .iter()
        .map(|event| {
            assert_eq!(event.r#type, INPUT_KEYBOARD);
            let data = unsafe { event.Anonymous.ki };
            (data.wVk, data.dwFlags)
        })
        .collect();
    assert_eq!(
        keys,
        [
            (VK_ESCAPE, KEYEVENTF_KEYUP),
            (VK_RCONTROL, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)
        ]
    );
    assert!(!receiver_key_down(VK_ESCAPE));
    assert!(!receiver_key_down(VK_RCONTROL));
    LAST_BUTTON.store(0, Relaxed);
    LAST_INPUT.store(0, Relaxed);
}

#[test]
fn failed_release_keeps_unsent_keys_blocking_the_write() {
    let _guard = INPUT.lock().unwrap();
    record_button_input(1, VK_RBUTTON, false, true);
    record_button_input(2, VK_LWIN, true, true);
    assert!(release_pressed(|_| 0).is_err());
    assert!(receiver_key_down(VK_RBUTTON));
    assert!(receiver_key_down(VK_LWIN));
    assert!(release_pressed(|_| 1).is_err());
    assert!(!receiver_key_down(VK_RBUTTON));
    assert!(receiver_key_down(VK_LWIN));
    assert!(input_blocks_switch(LAST_BUTTON.load(Relaxed) + 1000, |_| false));
    record_button_input(2, VK_LWIN, true, false);
    release_pressed(|_| unreachable!()).unwrap();
    LAST_BUTTON.store(0, Relaxed);
}
