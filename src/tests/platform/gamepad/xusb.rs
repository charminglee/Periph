use super::*;

#[test]
fn only_known_battery_types_and_levels_produce_an_estimate() {
    for kind in [2, 3] {
        for (index, expected) in [10, 40, 70, 100].into_iter().enumerate() {
            assert_eq!(battery_level([3, 1, kind, index as u8]), Some(expected));
        }
    }
    for bytes in [
        [3, 1, 0, 0],
        [3, 1, 1, 3],
        [3, 1, 255, 0],
        [3, 1, 2, 4],
        [1, 1, 2, 3],
        [2, 2, 3, 0],
    ] {
        assert_eq!(battery_level(bytes), None);
    }
}

#[test]
fn accepts_exactly_one_xusb_interface_for_a_device() {
    for (paths, expected) in [("\0", None), ("pad\0\0", Some("pad")), ("pad1\0pad2\0\0", None)] {
        assert_eq!(
            unique_path(&paths.encode_utf16().collect::<Vec<_>>()).as_deref(),
            expected
        );
    }
}

#[test]
fn gamepad_bits_sticks_and_independent_triggers() {
    use Button::*;
    let mut data = [0u8; 29];
    data[..5].copy_from_slice(&[3, 1, 1, 0, 0xFF]);
    data[11..13].copy_from_slice(&0x52E9u16.to_le_bytes());
    data[13..15].copy_from_slice(&[255, 128]);
    data[15..23].copy_from_slice(&[0, 0x80, 0xFF, 0x7F, 0, 0, 0, 0xC0]);
    let input = parse(&data, 0).unwrap();
    assert_eq!(input.left, [-1., 1.]);
    assert_eq!(input.right, [0., -0.5]);
    assert_eq!(input.triggers, [1., 128. / 255.]);
    assert_eq!(
        input.buttons,
        Up.bit() | Right.bit() | Select.bit() | L3.bit() | R3.bit() | R1.bit() | South.bit() | West.bit()
    );
    assert_eq!(input.supported.count_ones(), 14);
    data[11..13].fill(0);
    assert_eq!(parse(&data, input.supported).unwrap().buttons, 0);
}

#[test]
fn system_buttons_are_confirmed_per_connection() {
    let mut data = [0u8; 29];
    data[..3].copy_from_slice(&[3, 1, 1]);
    let home = Button::Home.bit();
    let share = Button::Share.bit();
    data[12] = 0x04;
    data[28] = 0x02;
    let first = parse(&data, 0).unwrap();
    assert_eq!(first.buttons, home);
    assert_eq!(first.supported & (home | share), home);
    data[12] = 0;
    data[28] = 1;
    let next = parse(&data, first.supported).unwrap();
    assert_eq!(next.buttons, share);
    data[28] = 0;
    let released = parse(&data, next.supported).unwrap();
    assert_eq!(released.buttons, 0);
    assert_eq!(released.supported & (home | share), home | share);
    assert_eq!(parse(&data, 0).unwrap().supported & (home | share), 0);
}

#[test]
fn accepts_active_compatible_replies_only() {
    let mut data = [0u8; 29];
    for (header, active) in [
        ([1, 1, 1], true),
        ([3, 1, 1], true),
        ([3, 1, 0], false),
        ([3, 1, 3], false),
        ([0, 1, 1], false),
        ([1, 2, 1], false),
    ] {
        data[..3].copy_from_slice(&header);
        assert_eq!(parse(&data, 0).is_ok(), active, "{header:?}");
    }
}
