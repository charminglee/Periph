use super::*;

#[test]
fn reassembles_steps_between_reports_and_queries_only_occupied_slots() {
    let mut bytes = vec![0];
    bytes.extend([1, 1, 4].repeat(8));
    bytes.extend([1, 4, 2, 3, 0]);
    bytes.extend([0; 5]);
    bytes.extend([1, 2, 0xD5, 1, 3, 0xD5, 0]);
    let mut commands = Vec::new();
    let slots = read_slots(|prefix| {
        commands.push(prefix.to_vec());
        let mut reply = [0; 384];
        reply[..prefix.len()].copy_from_slice(prefix);
        match prefix {
            [0x0D] => reply[1..3].copy_from_slice(&1810u16.to_be_bytes()),
            [0x0E, 0, offset, 28] => {
                let chunk = &bytes[usize::from(*offset)..];
                let n = chunk.len().min(28);
                reply[4..4 + n].copy_from_slice(&chunk[..n]);
            },
            [2, 0x96, 0x4D, 1] => reply[4..6].copy_from_slice(&[5, 7]),
            [2, 0x96, 0x4D, 7] => reply[4..6].copy_from_slice(&[0xFF, 0]),
            _ => panic!("不应发送 {prefix:02X?}"),
        }
        Ok(reply)
    })
    .unwrap()
    .slots;

    assert_eq!(
        commands,
        [
            vec![0x0D],
            vec![0x0E, 0, 0, 28],
            vec![0x0E, 0, 28, 28],
            vec![2, 0x96, 0x4D, 1],
            vec![2, 0x96, 0x4D, 7],
        ]
    );
    assert_eq!(slots.len(), 8);
    assert_eq!(slots[0].slot, 1);
    assert_eq!(slots[0].mode, None);
    assert_eq!(slots[0].count, None);
    assert!(slots[0].steps.is_empty());
    assert_eq!(slots[1].mode, Some(MacroMode::Retrigger));
    assert_eq!(slots[1].count, Some(7));
    assert_eq!(slots[1].steps.len(), 9);
    assert_eq!(slots[1].steps[0], MacroStep::Tap("A".into()));
    assert_eq!(slots[1].steps[8], MacroStep::DelayMs(513));
    assert_eq!(slots[7].slot, 8);
    assert_eq!(slots[7].mode, Some(MacroMode::Unknown(0xFF)));
    assert_eq!(slots[7].count, Some(0));
    assert_eq!(
        slots[7].steps,
        [MacroStep::Down("M5".into()), MacroStep::Up("M5".into())]
    );
}

#[test]
fn preserves_extended_unknown_and_truncated_actions() {
    assert_eq!(
        decode_steps(&[1, 6, 4, 2, 1, 4, 1, 1, 1, 7, 4, 2, 1, 1, 0xFF, 1, 9, 1, 1, 4]),
        [
            MacroStep::Down("0x0204".into()),
            MacroStep::DelayMs(0),
            MacroStep::Up("0x0204".into()),
            MacroStep::Tap("0xFF".into()),
            MacroStep::Raw(vec![1, 9, 1, 1, 4]),
        ]
    );
    assert_eq!(decode_steps(&[1, 4, 5]), [MacroStep::Raw(vec![1, 4, 5])]);
}

#[test]
fn rejects_missing_terminators_without_counting_padding_or_reading_indefinitely() {
    for (size, expected_chunks) in [(7u16, 0), (29, 2), (1810, 65), (1811, 0), (u16::MAX, 0)] {
        let mut chunks = 0;
        let result = read_slots(|prefix| {
            let mut reply = [0; 384];
            match prefix {
                [0x0D] => reply[1..3].copy_from_slice(&size.to_be_bytes()),
                [0x0E, hi, lo, 28] => {
                    let offset = u16::from_be_bytes([*hi, *lo]);
                    assert_eq!(usize::from(offset), chunks * 28);
                    chunks += 1;
                    reply[4..4 + usize::from(size - offset).min(28)].fill(1);
                },
                _ => panic!("不应读取不完整的宏配置"),
            }
            Ok(reply)
        });
        assert!(result.is_err());
        assert_eq!(chunks, expected_chunks);
    }
}

#[test]
fn stops_after_eight_empty_slots_and_ignores_old_bytes_beyond_them() {
    let slots = read_slots(|prefix| {
        let mut reply = [0xFF; 384];
        match prefix {
            [0x0D] => reply[1..3].copy_from_slice(&[7, 0x12]),
            [0x0E, 0, 0, 28] => reply[4..12].fill(0),
            _ => panic!("不应继续读取 {prefix:02X?}"),
        }
        Ok(reply)
    })
    .unwrap()
    .slots;

    assert_eq!(slots.len(), 8);
    assert!(
        slots
            .iter()
            .all(|m| m.steps.is_empty() && m.mode.is_none() && m.count.is_none())
    );
}

#[test]
fn actions_have_explicit_delays_and_preserve_mouse_and_modifier_codes() -> Result<()> {
    let bytes = encode("+Ctrl +M5 256ms 1ms -M5 -Ctrl")?;
    assert_eq!(&bytes[..14], &[1, 2, 224, 1, 4, 1, 1, 1, 2, 0xD5, 1, 4, 2, 2]);
    assert_eq!(&bytes[14..], &[1, 3, 0xD5, 1, 4, 1, 1, 1, 3, 224, 1, 4, 1, 1]);
    let steps = parse_sequence("+Ctrl +M5 257ms -M5 -Ctrl")?;
    assert_eq!(steps, decode_steps(&bytes));
    assert_eq!(parse_sequence("A")?[1], MacroStep::DelayMs(20));
    assert!(parse_sequence(" ").unwrap().is_empty());
    Ok(())
}

#[test]
fn rejects_lossy_delays_unbalanced_keys_and_oversized_sequences() {
    assert!(parse_sequence("+A 65278ms -A").is_ok());
    for text in [
        "A 255ms",
        "A 511ms",
        "A 65280ms",
        "A 65535ms 1ms",
        "WheelUp",
        "1ms A",
        "+Shift",
        "-M2",
    ] {
        assert!(parse_sequence(text).is_err(), "{text}");
    }
    assert!(parse_sequence(&"A ".repeat(128)).is_ok());
    assert!(parse_sequence(&"A ".repeat(129)).is_err());
}
