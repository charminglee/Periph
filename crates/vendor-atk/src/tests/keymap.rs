use super::*;

#[test]
fn layers_share_a_chunk_without_shifting_keys_or_exposing_holes() -> Result<()> {
    let mut bytes = [0; 308];
    bytes[28..30].copy_from_slice(&[0x77, 0]);
    bytes[84..86].copy_from_slice(&[0, 52]);
    bytes[130..132].copy_from_slice(&[0, 44]);
    bytes[140..142].copy_from_slice(&[0x52, 0x21]);
    bytes[148..150].copy_from_slice(&[0, 79]);
    bytes[150..152].copy_from_slice(&[0x7E, 0x40]);
    bytes[210..212].copy_from_slice(&[0x7E, 0x48]);
    bytes[272..274].copy_from_slice(&[0x7E, 3]);
    bytes[298..300].copy_from_slice(&[0xFF, 0xF1]);
    let mut requests = Vec::new();
    let mut query = |request: &[u8]| {
        let [0x12, hi, lo, 28] = *request else {
            panic!("unexpected request {request:02X?}");
        };
        let offset = usize::from(u16::from_be_bytes([hi, lo]));
        requests.push(offset);
        let mut packet = [0; 384];
        packet[..4].copy_from_slice(request);
        packet[4..32].copy_from_slice(&bytes[offset..offset + 28]);
        Ok(packet)
    };
    let base = read_layer(Layer::Base, 0x12, &mut query)?;
    let function = read_layer(Layer::Fn, 0x12, query)?;
    assert_eq!(requests, [0, 28, 56, 84, 112, 140, 140, 168, 196, 224, 252, 280]);
    assert_eq!(base.len(), 68);
    assert_eq!(base["DEL"].action.as_deref(), Some("M1"));
    assert_eq!(base["'"].action.as_deref(), Some("'"));
    assert_eq!(base["SPACE"].action.as_deref(), Some("Space"));
    assert_eq!(base["FN"].action.as_deref(), Some("Fn"));
    assert_eq!(base["RIGHT"].action.as_deref(), Some("Right"));
    assert_eq!(function["ESC"].action.as_deref(), Some("FactoryReset"));
    assert_eq!(function["CAPS"].action.as_deref(), Some("LightGroupOff"));
    assert_eq!(function["LWIN"].action.as_deref(), Some("WinLock"));
    assert_eq!(function["RIGHT"].raw, [0xFF, 0xF1]);
    assert!(function["RIGHT"].action.is_none());
    Ok(())
}

#[test]
fn preserves_distinct_actions_and_unknown_slots() {
    assert_eq!(action([0, 0]), Some("Disabled"));
    assert_eq!(action([0, 1]), Some("Transparent"));
    assert_eq!(action([0x77, 7]), Some("M8"));
    assert_eq!(action([0x77, 8]), None);
    assert_eq!(action([0x7E, 71]), Some("Profile4"));
    assert_eq!(action([0, 209]), Some("LeftClick"));
    assert_eq!(action([0x78, 39]), Some("BrightnessUp"));
    assert_eq!(action([0, 39]), Some("0"));
}

#[test]
fn bindable_actions_round_trip_while_reset_and_unverified_chords_are_protected() {
    for raw in [
        [0, 4],
        [0, 209],
        [0, 224],
        [0x52, 33],
        [0x77, 0],
        [0x77, 7],
        [0x78, 39],
        [0x7E, 68],
    ] {
        assert_eq!(parse_action(action(raw).unwrap()).unwrap(), raw);
    }
    assert_eq!(parse_action("volumeup").unwrap(), [0, 169]);
    for name in ["FactoryReset", "M9", "0x7E40", "Ctrl+A", "bad"] {
        assert!(parse_action(name).is_err());
    }
}
