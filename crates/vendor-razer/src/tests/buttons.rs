use super::*;
#[test]
fn every_default_mapping_round_trips() {
    for button in Button::ALL {
        let action = button.standard();
        if button == Button::Left {
            assert!(encode(1, button, action).is_err());
        } else {
            assert_eq!(decode(&encode(1, button, action).unwrap()), action);
        }
    }
    assert_eq!(
        encode(2, Button::TiltLeft, Action::Mouse(Button::TiltRight)).unwrap(),
        [2, 52, 0, 1, 1, 105, 0, 0, 0, 0]
    );
    assert_eq!(
        encode(1, Button::Clutch, Button::Clutch.standard()).unwrap(),
        [1, 15, 0, 6, 5, 5, 1, 144, 1, 144]
    );
}

#[test]
fn preserves_modifier_and_tilt_reports_from_the_receiver() {
    for (button, raw) in [
        (Button::Clutch, [1, 15, 0, 2, 2, 0, 227, 0, 0, 0]),
        (Button::TiltLeft, [1, 52, 0, 14, 3, 104, 0, 142, 0, 0]),
        (Button::TiltRight, [1, 53, 0, 14, 3, 105, 0, 20, 0, 0]),
    ] {
        assert_eq!(encode(1, button, decode(&raw)).unwrap(), raw);
    }
}

#[test]
fn local_cycle_uses_consumer_control_and_recognizes_legacy_bindings() {
    let raw = encode(1, Button::ScrollMode, Action::CycleLocalBack).unwrap();
    assert_eq!(raw, [1, 106, 0, 10, 2, 3, 255, 0, 0, 0]);
    assert_eq!(
        decode(&[1, 106, 0, 17, 1, 84, 0, 0, 0, 0]),
        Action::CycleLocalBack
    );
    assert_eq!(decode(&[1, 15, 0, 10, 2, 3, 255, 0, 0, 0]), Action::Unknown);
    assert_eq!(decode(&raw), Action::CycleLocalBack);
    assert_eq!(
        decode(&[1, 106, 0, 18, 1, 1, 0, 0, 0, 0]),
        Action::ScrollMode
    );
    assert_eq!(decode(&[1, 15, 0, 17, 1, 84, 0, 0, 0, 0]), Action::Unknown);
    assert_eq!(decode(&[1, 106, 0, 17, 1, 81, 0, 0, 0, 0]), Action::Unknown);
    assert!(encode(1, Button::Back, Action::CycleLocalBack).is_err());
}

#[test]
fn keyboard_and_macro_reports() {
    let action = Action::Keyboard(Shortcut::parse("Ctrl+Alt+Delete").unwrap());
    let raw = encode(1, Button::Back, action).unwrap();
    assert_eq!(raw, [1, 4, 0, 2, 2, 5, 76, 0, 0, 0]);
    assert_eq!(decode(&raw), action);
    for mode in [
        Playback::Once,
        Playback::Repeat(9),
        Playback::Hold,
        Playback::Toggle,
    ] {
        let action = Action::OnboardMacro(0xabcd, mode);
        let raw = encode(1, Button::Forward, action).unwrap();
        assert_eq!(raw[5..7], [0xab, 0xcd]);
        assert_eq!(decode(&raw), action);
    }
    assert_eq!(decode(&[1, 2, 0, 2, 2, 0, 0, 0, 0, 0]), Action::Unknown);
    assert!(list(&[5, 2, 3]).is_err());
    assert!(list(&[2, 1, 1]).is_err());
}
