use super::*;

#[test]
fn only_real_input_resets_idle_and_only_presses_trigger_lights() {
    LAST_INPUT.store(1, Relaxed);
    record_mouse_input(0, 0, 0);
    assert_eq!(LAST_INPUT.load(Relaxed), 1);
    record_mouse_input(0, 0, RI_MOUSE_WHEEL);
    assert_ne!(LAST_INPUT.load(Relaxed), 1);
    record_mouse_input(1, 0, 0);
    record_mouse_input(0, 0, RI_MOUSE_LEFT_BUTTON_UP);
    assert!(!CLICKED.load(Relaxed));
    for button in [
        RI_MOUSE_LEFT_BUTTON_DOWN,
        RI_MOUSE_MIDDLE_BUTTON_DOWN,
        RI_MOUSE_RIGHT_BUTTON_DOWN,
        RI_MOUSE_BUTTON_4_DOWN,
        RI_MOUSE_BUTTON_5_DOWN,
    ] {
        record_mouse_input(0, 0, button);
        assert!(CLICKED.swap(false, Relaxed));
    }
    LAST_INPUT.store(0, Relaxed);
}
