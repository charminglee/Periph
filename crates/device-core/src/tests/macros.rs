use super::*;

#[test]
fn keyboard_names_and_shortcuts() {
    for (name, hid) in [
        ("C", 6),
        ("1", 30),
        ("Esc", 41),
        ("F12", 69),
        ("Down", 81),
        ("Num0", 98),
        ("F24", 115),
        ("RWin", 231),
    ] {
        assert_eq!(key_code(name), Some(hid));
        assert_eq!(key_name(hid), Some(name));
    }
    let chord = Shortcut::parse("shift+ctrl+c").unwrap();
    assert_eq!(
        chord,
        Shortcut {
            modifiers: 3,
            key: 6
        }
    );
    assert_eq!(chord.to_string(), "Ctrl+Shift+C");
    assert_eq!(Shortcut::parse("Alt").unwrap().key, 0);
    for invalid in ["", "Ctrl+", "X+Y", "M2", "F25"] {
        assert!(Shortcut::parse(invalid).is_err());
    }
}

#[test]
fn manual_and_recorded_actions_share_validation() {
    let steps = parse_sequence("Ctrl+C 150ms M4 WheelDown").unwrap();
    assert_eq!(
        steps,
        parse_sequence("+Ctrl +C 20ms -C -Ctrl 150ms\n+M4 20ms -M4 WheelDown").unwrap()
    );
    assert_eq!(steps.last(), Some(&Step::Wheel(-1)));
    for invalid in [
        "",
        "30ms",
        "+Ctrl C",
        "+M4 +M4",
        "A -A",
        "-M1",
        "A 0ms",
        "A 65536ms",
        "M6",
        "+B B -B",
    ] {
        assert!(parse_sequence(invalid).is_err(), "{invalid}");
    }
    assert!(parse_sequence(&"A ".repeat(342)).is_err());
    assert!(Playback::Repeat(1).validate().is_err());
}
