use super::*;

#[test]
fn product_names_keep_device_spelling_and_reject_invalid_values() {
    assert_eq!(
        product_name("  DualSense Wireless Controller  ").as_deref(),
        Some("DualSense Wireless Controller")
    );
    assert_eq!(product_name("Xbox 控制器").as_deref(), Some("Xbox 控制器"));
    assert_eq!(product_name(" "), None);
    assert_eq!(product_name("Xbox\nController"), None);
}

#[test]
fn same_model_has_separate_transport_rules() {
    let usb = classify(0x054C, 0x0CE6, &[r"USB\VID_054C&PID_0CE6&MI_03\7&X".into()]).unwrap();
    let bt = classify(
        0x054C,
        0x0CE6,
        &[
            r"BTHENUM\{HID}_VID&0002054C_PID&0CE6\1".into(),
            r"BTHENUM\DEV_AABBCCDDEEFF\1".into(),
        ],
    )
    .unwrap();
    assert_eq!(usb.0, bt.0);
    assert_eq!((usb.1, bt.1), (Transport::Usb, Transport::Bluetooth));
    assert_eq!(bt.3.as_deref(), Some("AABBCCDDEEFF"));
    assert!(classify(0x054C, 0x0CE6, &[r"ROOT\VIGEMBUS\0000".into()]).is_none());
    let gip = classify(
        0x045E,
        0x02FF,
        &[
            r"USB\VID_045E&PID_02FF&IG_00\GAMEPAD".into(),
            r"USB\VID_045E&PID_0B12\7&X".into(),
        ],
    )
    .unwrap();
    assert_eq!(gip, (Model::XboxSeries, Transport::Usb, 0x0B12, None));
    let ble = classify(
        0x045E,
        0x02FF,
        &[r"BTHLEDEVICE\{HID}_DEV_VID&02045E_PID&0B13_REV&0001\1".into()],
    )
    .unwrap();
    assert_eq!(ble, (Model::XboxSeries, Transport::Bluetooth, 0x0B13, None));
    assert!(
        classify(
            0x045E,
            0x02FF,
            &[r"USB\VID_045E&PID_0B12\VIRTUAL".into(), r"ROOT\VIGEMBUS\0000".into()]
        )
        .is_none()
    );
    assert_eq!(
        model_for(0x045E, 0x0B22, Transport::Bluetooth),
        model_for(0x045E, 0x0B00, Transport::Usb)
    );
    assert_eq!(model_for(0x054C, 0x0DF2, Transport::Usb), None);
}

#[test]
fn short_press_survives_the_display_interval_and_readers_are_independent() {
    let mut a = Reading::default();
    let mut b = Reading::default();
    let down = Input {
        buttons: Button::South.bit(),
        ..Default::default()
    };
    a.update(Input::default());
    b.update(down);
    a.update(down);
    a.update(Input::default());
    assert_eq!(a.last, Some(Button::South));
    assert_eq!(a.input.unwrap().buttons, 0);
    assert_eq!(b.last, None);
    assert_eq!(b.input, Some(down));
}
