use super::*;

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
    let input = parse(&data).unwrap();
    assert_eq!(input.left, [-1., 1.]);
    assert_eq!(input.right, [0., -0.5]);
    assert_eq!(input.triggers, [1., 128. / 255.]);
    assert_eq!(
        input.buttons,
        Up.bit() | Right.bit() | Select.bit() | L3.bit() | R3.bit() | R1.bit() | South.bit() | West.bit()
    );
    assert_eq!(input.supported.count_ones(), 14);
    data[11..13].fill(0);
    assert_eq!(parse(&data).unwrap().buttons, 0);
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
        assert_eq!(parse(&data).is_ok(), active, "{header:?}");
    }
}
