use super::*;

#[test]
fn gameinput_v4_method_offsets_match_sdk() {
    use std::mem::offset_of;

    let slot = size_of::<Raw>();
    assert_eq!(offset_of!(GameInputTable, current), 4 * slot);
    assert_eq!(offset_of!(GameInputTable, next), 5 * slot);
    assert_eq!(offset_of!(GameInputTable, register_device), 8 * slot);
    assert_eq!(offset_of!(GameInputTable, unregister), 9 * slot);
    assert_eq!(offset_of!(GameInputTable, find), 11 * slot);
    assert_eq!(offset_of!(GameInputTable, background), 13 * slot);
    assert_eq!(offset_of!(DeviceTable, vendor), 3 * slot);
    assert_eq!(offset_of!(DeviceTable, product), 4 * slot);
    assert_eq!(offset_of!(DeviceTable, id), 9 * slot);
    assert_eq!(offset_of!(DeviceTable, system_buttons), 14 * slot);
    assert_eq!(offset_of!(DeviceTable, container), 17 * slot);
    assert_eq!(offset_of!(DeviceTable, path), 19 * slot);
    assert_eq!(offset_of!(DeviceTable, gamepad_info), 32 * slot);
    assert_eq!(offset_of!(DeviceTable, connected), 43 * slot);
    assert_eq!(offset_of!(ReadingTable, gamepad), 18 * slot);
    assert_eq!(offset_of!(ReadingTable, system), 21 * slot);
}

#[test]
fn filter_keeps_microsoft_software_ids_and_rejects_other_models() {
    let model = Model::XboxSeries;
    assert!(!compatible(model, 0x054C, 0x0CE6));
    assert!(!compatible(model, 0x1234, 0x02FF));
    assert!(!compatible(model, 0x045E, 0x02EA));
    assert!(!compatible(model, 0x045E, 0x0B22));
    assert!(compatible(model, 0x045E, 0x0B12));
    assert!(compatible(model, 0x045E, 0x0B13));
    assert!(compatible(model, 0x045E, 0x02FF));
    assert!(compatible(model, 0x045E, 0xF00D));
}

#[test]
fn gamepad_and_system_buttons_have_independent_bits() {
    use Button::*;
    assert_eq!(buttons(1 | 2, 0), Start.bit() | Select.bit());
    assert_eq!(buttons(0, 1 | 2), Home.bit() | Share.bit());
    assert_eq!(
        buttons(0x04 | 0x10 | 0x40 | 0x200, 0),
        South.bit() | West.bit() | Up.bit() | Right.bit()
    );
    assert_eq!(buttons(0x1000 | 0x2000, 0), L3.bit() | R3.bit());
    assert_eq!(buttons(0x10000 | 0x20000, 0), L2.bit() | R2.bit());
    assert_eq!(buttons(0x40000 | 0x400000, 0), 0);
}

#[test]
fn both_triggers_and_sticks_survive_system_button_changes() {
    use Button::*;
    let state = State {
        buttons:  0x30004,
        triggers: [0.75, 0.5],
        left:     [-1., 0.25],
        right:    [0.5, -0.75],
    };
    let keys = South.bit() | L2.bit() | R2.bit();
    let input = state.input(keys | Home.bit(), 3);
    assert_eq!(input.buttons, keys | Home.bit());
    assert_eq!(input.triggers, [0.75, 0.5]);
    assert_eq!(input.left, [-1., 0.25]);
    assert_eq!(input.right, [0.5, -0.75]);
    let without_system = state.input(keys, 3);
    assert_eq!(
        without_system,
        Input {
            buttons: keys,
            supported: keys,
            ..input
        }
    );
}

#[test]
fn disconnect_and_reconnect_do_not_reassign_the_other_gamepad() {
    let pad = Gamepad {
        container: Some(1),
        ..Default::default()
    };
    let (tx, rx) = mpsc::channel();
    let mut sources = HashMap::new();
    for id in [1, 2] {
        tx.send((
            [id; 32],
            Some(Endpoint {
                container: id.into(),
                path:      String::new(),
            }),
        ))
        .unwrap();
    }
    assert!(update(&mut sources, &rx));
    assert_eq!(select(&pad, &sources).unwrap(), Some([1; 32]));
    tx.send(([1; 32], None)).unwrap();
    assert!(update(&mut sources, &rx));
    assert_eq!(select(&pad, &sources).unwrap(), None);
    tx.send((
        [3; 32],
        Some(Endpoint {
            container: 1,
            path:      String::new(),
        }),
    ))
    .unwrap();
    assert!(update(&mut sources, &rx));
    assert_eq!(select(&pad, &sources).unwrap(), Some([3; 32]));
    assert!(!update(&mut sources, &rx));
}

#[test]
fn same_model_prefers_exact_path_then_unique_container() {
    let mut pad = Gamepad {
        path: "hid#usb".into(),
        container: Some(200),
        ..Default::default()
    };
    let mut sources = HashMap::from([
        (
            [1; 32],
            Endpoint {
                path:      "hid#bt".into(),
                container: 100,
            },
        ),
        (
            [2; 32],
            Endpoint {
                path:      "HID#USB".into(),
                container: 200,
            },
        ),
    ]);
    assert_eq!(select(&pad, &sources).unwrap(), Some([2; 32]));
    pad.path = "xboxgip#usb".into();
    assert_eq!(select(&pad, &sources).unwrap(), Some([2; 32]));
    sources.insert(
        [3; 32],
        Endpoint {
            path:      "hid#third".into(),
            container: 200,
        },
    );
    assert!(select(&pad, &sources).is_err());
    pad.path = "hid#USB".into();
    assert_eq!(select(&pad, &sources).unwrap(), Some([2; 32]));
    sources.insert(
        [4; 32],
        Endpoint {
            path:      "hid#usb".into(),
            container: 202,
        },
    );
    assert!(select(&pad, &sources).is_err());
}

#[test]
fn missing_source_never_uses_another_controller() {
    let mut pad = Gamepad::default();
    let mut sources = HashMap::from([(
        [1; 32],
        Endpoint {
            path:      String::new(),
            container: 0,
        },
    )]);
    assert_eq!(select(&pad, &sources).unwrap(), None);
    pad.container = Some(0);
    assert_eq!(select(&pad, &sources).unwrap(), None);
    pad.container = Some(123);
    assert_eq!(select(&pad, &sources).unwrap(), None);
    sources.clear();
    assert_eq!(select(&pad, &sources).unwrap(), None);
}
