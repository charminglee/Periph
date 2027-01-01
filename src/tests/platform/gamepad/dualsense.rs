use Button::*;
use Transport::{Bluetooth, Unknown, Usb};

use super::*;

#[test]
fn firmware_gate_and_color_codes() {
    let mut firmware = [0; 64];
    firmware[0] = 0x20;
    firmware[24..28].copy_from_slice(&0x1108u32.to_le_bytes());
    firmware[28..32].copy_from_slice(&0x0110002Au32.to_le_bytes());
    assert_eq!(firmware_version(&firmware), None);
    firmware[44..46].copy_from_slice(&[0x30, 0x06]);
    assert_eq!(firmware_version(&firmware).as_deref(), Some("0630"));
    assert_eq!(firmware_version(&firmware[..45]), None);
    firmware[0] = 0x09;
    assert_eq!(firmware_version(&firmware), None);
    firmware[0] = 0x20;
    assert!(supports_serial(&firmware));
    assert!(!supports_serial(&firmware[..31]));
    firmware[28..32].copy_from_slice(&65654u32.to_le_bytes());
    assert!(!supports_serial(&firmware));
    firmware[28..32].copy_from_slice(&65655u32.to_le_bytes());
    firmware[24..28].copy_from_slice(&776u32.to_le_bytes());
    assert!(!supports_serial(&firmware));
    firmware[24..28].copy_from_slice(&777u32.to_le_bytes());
    assert!(supports_serial(&firmware));
    let mut reply = [0; 64];
    reply[..4].copy_from_slice(&[0x81, 1, 0x13, 2]);
    reply[4..21].copy_from_slice(b"A600ZE00000000000");
    let code = serial_color(&reply).unwrap();
    assert_eq!(code, "ZE");
    assert_eq!(edition(&code), Some("《原神》限定版"));
    assert_eq!(edition("01"), Some("午夜黑"));
    assert_eq!(edition("30"), Some("PlayStation 30 周年纪念版"));
    assert_eq!(edition("Z1"), Some("《战神 诸神黄昏》限定版"));
    assert_eq!(edition("ZZ"), None);
    assert_eq!(serial_color(&reply[..20]), None);
    for index in [0, 1, 2, 3, 4, 8, 20] {
        let mut bad = reply;
        bad[index] = 0;
        assert_eq!(serial_color(&bad), None);
    }
}

#[test]
fn pairing_address_uses_controller_not_host_and_rejects_placeholders() {
    let mut report = [0; 20];
    report[0] = 0x09;
    report[10..16].copy_from_slice(&[10, 11, 12, 13, 14, 15]);
    assert_eq!(pairing_address(&report), None);
    report[1..7].fill(0xFF);
    assert_eq!(pairing_address(&report), None);
    report[1..7].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
    assert_eq!(pairing_address(&report), Some([6, 5, 4, 3, 2, 1]));
    assert_eq!(pairing_address(&report[..19]), None);
    report[0] = 0x20;
    assert_eq!(pairing_address(&report), None);
}

#[test]
fn usb_and_bluetooth_full_reports_agree_and_corrupt_packets_are_dropped() {
    let mut usb = [0; 64];
    usb[..11].copy_from_slice(&[1, 0, 255, 255, 0, 85, 170, 83, 0xA7, 0x9F, 7]);
    let state = parse(Usb, &usb).unwrap();
    assert_eq!(state.left, [-1., -1.]);
    assert_eq!(state.right, [1., 1.]);
    assert_eq!(state.triggers, [1. / 3., 2. / 3.]);
    let pressed = [South, North, Up, Left, L1, R1, L2, R2, Select, R3, Home, Touch, Mute];
    assert_eq!(
        state.buttons,
        pressed.iter().fold(0, |mask, button| mask | button.bit())
    );
    assert_eq!(state.supported.count_ones(), 19);
    let mut bt = [0; 78];
    bt[0..2].copy_from_slice(&[0x31, 0x40]);
    bt[2..12].copy_from_slice(&usb[1..11]);
    bt[74..].copy_from_slice(&0xA2F6E480u32.to_le_bytes());
    assert_eq!(parse(Bluetooth, &bt), Some(state));
    assert_eq!(parse(Unknown, &bt), Some(state));
    assert!(parse(Usb, &bt).is_none());
    assert!(parse(Bluetooth, &usb).is_none());
    assert!(parse(Bluetooth, &bt[..77]).is_none());
    assert!(parse(Usb, &usb[..63]).is_none());
    bt[9] ^= 1;
    assert!(parse(Bluetooth, &bt).is_none());
}

#[test]
fn battery_uses_only_valid_full_reports_and_respects_the_charge_status() {
    use ChargeStatus::*;

    let mut usb = [0; 64];
    usb[0] = 1;
    usb[8] = 8;
    for (byte, battery) in [
        (0x00, Some((5, Discharging))),
        (0x06, Some((65, Discharging))),
        (0x19, Some((95, Charging))),
        (0x1A, Some((100, Charging))),
        (0x28, Some((100, Full))),
        (0x0F, None),
        (0xA0, None),
        (0xB1, None),
        (0xF0, None),
    ] {
        usb[53] = byte;
        assert_eq!(battery_status(Usb, &usb), battery);
        assert!(parse(Usb, &usb).is_some());
    }
    assert_eq!(battery_status(Usb, &usb[..54]), None);
    let mut bt = [0; 78];
    bt[0] = 0x31;
    bt[54] = 0x15;
    let mut crc = crc32fast::Hasher::new();
    crc.update(&[0xA1]);
    crc.update(&bt[..74]);
    bt[74..].copy_from_slice(&crc.finalize().to_le_bytes());
    assert_eq!(battery_status(Bluetooth, &bt), Some((55, Charging)));
    bt[54] ^= 1;
    assert_eq!(battery_status(Bluetooth, &bt), None);
    bt[0] = 1;
    assert_eq!(battery_status(Bluetooth, &bt), None);
    assert_eq!(battery_status(Bluetooth, &bt[..10]), None);
}

#[test]
fn simple_bluetooth_keeps_buttons_and_axes_without_features_or_serial() {
    let packet = [1, 128, 128, 64, 255, 0x51, 0x60, 0xFC, 255, 0];
    let simple = parse(Bluetooth, &packet).unwrap();
    assert_eq!(
        simple.buttons,
        West.bit() | East.bit() | Up.bit() | Right.bit() | Start.bit() | L3.bit()
    );
    assert_eq!(simple.supported & Mute.bit(), 0);
    assert_eq!(simple.supported.count_ones(), 18);
    assert_eq!(simple.left, [0., 0.]);
    assert_eq!(simple.right, [-0.5, -1.]);
    assert_eq!(simple.triggers, [1., 0.]);
    let mut padded = [0; 78];
    padded[..packet.len()].copy_from_slice(&packet);
    assert_eq!(parse(Bluetooth, &padded), Some(simple));
    assert_eq!(parse(Unknown, &padded), Some(simple));
    assert_eq!(parse(Usb, &packet), None);
    padded[5] = 8;
    padded[6] = 0;
    assert_eq!(parse(Bluetooth, &padded).unwrap().buttons, 0);
    padded[0] = 2;
    assert_eq!(parse(Bluetooth, &padded), None);
    assert_eq!(parse(Bluetooth, &packet[..9]), None);
    assert_eq!(parse(Bluetooth, &[]), None);
}
