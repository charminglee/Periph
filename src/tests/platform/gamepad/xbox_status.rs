use super::*;

#[test]
fn series_serial_must_encode_the_usb_instance_exactly() {
    assert_eq!(
        usb_identity(b"01A23456789bCD").as_deref(),
        Some("usb-3031413233343536373839624344")
    );
    for value in [
        &b""[..],
        b"00000000000000",
        b"FFFFFFFFFFFFFF",
        b"0123456789012",
        b"012345678901234",
        b"0123456789012\0",
        b"0123456789012\xff",
    ] {
        assert!(usb_identity(value).is_none());
    }
}

#[test]
fn bluetooth_accepts_only_the_battery_percentage_and_firmware_string() {
    for level in [0, 17, 100] {
        let value = ble_battery(&[level]).unwrap();
        assert_eq!(value.level, level);
        assert_eq!(value.status, ChargeStatus::Unknown);
    }
    for data in [&[][..], &[1, 2], &[101], &[255]] {
        assert!(ble_battery(data).is_none());
    }
    assert_eq!(ble_firmware(b"5.17.3202.0\0").as_deref(), Some("5.17.3202.0"));
    for data in [&b"0517"[..], b"0.0.0.0", b"5.17.x", b"5..0", b"\xff", b"5.17.3202.0.9"] {
        assert!(ble_firmware(data).is_none());
    }
}

#[test]
fn wired_report_must_have_a_battery_and_valid_capacities() {
    let value = usb_battery(BatteryStatus::Charging, 700, 1000).unwrap();
    assert_eq!((value.level, value.status), (70, ChargeStatus::Charging));
    assert_eq!(
        usb_battery(BatteryStatus::Idle, 10, 10).unwrap().status,
        ChargeStatus::Full
    );
    assert_eq!(usb_battery(BatteryStatus::Discharging, 2, 3).unwrap().level, 67);
    assert!(usb_battery(BatteryStatus::NotPresent, 0, 1000).is_none());
    for (remaining, capacity) in [(-1, 1), (1, 0), (0, 0), (1001, 1000)] {
        assert!(usb_battery(BatteryStatus::Charging, remaining, capacity).is_none());
    }
}

#[test]
fn ambiguous_sources_and_blank_versions_are_not_used() {
    assert_eq!(unique([1, 2].into_iter()), None);
    assert_eq!(unique([1].into_iter()), Some(1));
    assert_eq!(unique(std::iter::empty::<u16>()), None);
    assert_eq!(version(GameControllerVersionInfo::default()), None);
    let fw = GameControllerVersionInfo {
        Major:    5,
        Minor:    23,
        Build:    6,
        Revision: 0,
    };
    assert_eq!(version(fw).as_deref(), Some("5.23.6.0"));
}
